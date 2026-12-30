use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use inbox_server::InboxEncryptedMessage;
use rand::RngCore;
use sha2::Sha256;
use x25519_dalek::{EphemeralSecret, PublicKey, StaticSecret};

const KEM_ID: u16 = 0x0020;
const KDF_ID: u16 = 0x0001;
const AEAD_ID: u16 = 0x0002;
const HASH_LENGTH: usize = 32;

pub const ALGORITHM: &str = "HPKE-X25519-HKDF-SHA256-AES256GCM";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PairIdentification {
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub birth_date: Option<String>,
    pub patient_code: Option<String>,
}

impl PairIdentification {
    pub fn has_personal_information(&self) -> bool {
        nonempty(&self.first_name) && nonempty(&self.last_name) && nonempty(&self.birth_date)
    }

    pub fn has_patient_code(&self) -> bool {
        nonempty(&self.patient_code)
    }

    pub fn is_valid(&self) -> bool {
        self.has_personal_information() || self.has_patient_code()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairRequest {
    pub t: String,
    pub id: Vec<u8>,
    pub ts: u64,
    pub user_id: Vec<u8>,
    pub device: Vec<u8>,
    pub kp: Vec<u8>,
    pub text: String,
    pub identification: PairIdentification,
}

pub struct InboxSecret {
    secret: [u8; 32],
    public: [u8; 32],
}

impl InboxSecret {
    pub fn generate() -> Self {
        let secret = StaticSecret::random_from_rng(rand::rngs::OsRng);
        Self::from_secret(secret.to_bytes())
    }

    pub fn from_secret(secret: [u8; 32]) -> Self {
        let public = PublicKey::from(&StaticSecret::from(secret)).to_bytes();
        Self { secret, public }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    pub fn secret_key(&self) -> [u8; 32] {
        self.secret
    }
}

pub fn open_pair_request(secret: &[u8; 32], public_key: &[u8; 32], message: &InboxEncryptedMessage) -> Result<PairRequest, String> {
    if message.version != 1 || message.encryption.algorithm != ALGORITHM {
        return Err("inbox message is invalid".to_string());
    }
    let encapsulated = decode_key(&message.encryption.encapsulated_key)?;
    let cipher_text = STANDARD
        .decode(message.cipher_text.trim())
        .map_err(|_| "inbox message ciphertext is invalid".to_string())?;
    let plain = open(secret, public_key, &encapsulated, &cipher_text)?;
    let body: PairBody = serde_json::from_slice(&plain).map_err(|_| "sealed request is invalid".to_string())?;
    let request = PairRequest {
        t: body.t,
        id: STANDARD.decode(body.id.trim()).map_err(|_| "sealed request is invalid".to_string())?,
        ts: body.ts,
        user_id: STANDARD.decode(body.user_id.trim()).map_err(|_| "sealed request is invalid".to_string())?,
        device: STANDARD.decode(body.device.trim()).map_err(|_| "sealed request is invalid".to_string())?,
        kp: STANDARD.decode(body.kp.trim()).map_err(|_| "sealed request is invalid".to_string())?,
        text: body.text,
        identification: identification_from_body(body.identification),
    };
    if request.t != "pair" || request.id.len() != 16 || request.user_id.len() != 16 || request.device.len() != 16 {
        return Err("sealed request is invalid".to_string());
    }
    if request.kp.is_empty() || request.kp.len() > 262_144 {
        return Err("key package is invalid".to_string());
    }
    let chars = request.text.chars().count();
    if chars == 0 || chars > 4_100 {
        return Err("message must be 1 to 4100 characters".to_string());
    }
    Ok(request)
}

#[derive(serde::Deserialize)]
struct PairBody {
    t: String,
    id: String,
    ts: u64,
    #[serde(rename = "userId")]
    user_id: String,
    device: String,
    kp: String,
    text: String,
    identification: Option<PairIdentificationBody>,
}

#[derive(serde::Deserialize)]
struct PairIdentificationBody {
    #[serde(rename = "personalInformation")]
    personal_information: Option<PairPersonalInformationBody>,
    #[serde(rename = "patientCode")]
    patient_code: Option<String>,
}

#[derive(serde::Deserialize)]
struct PairPersonalInformationBody {
    #[serde(rename = "firstName")]
    first_name: Option<String>,
    #[serde(rename = "lastName")]
    last_name: Option<String>,
    #[serde(rename = "birthDate")]
    birth_date: Option<BirthDateValue>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum BirthDateValue {
    Text(String),
    Tagged { #[serde(rename = "$date")] date: String },
    Number(i64),
}

fn identification_from_body(body: Option<PairIdentificationBody>) -> PairIdentification {
    let Some(body) = body else {
        return PairIdentification::default();
    };
    let personal = body.personal_information.unwrap_or(PairPersonalInformationBody {
        first_name: None,
        last_name: None,
        birth_date: None,
    });
    PairIdentification {
        first_name: personal.first_name,
        last_name: personal.last_name,
        birth_date: personal.birth_date.and_then(birth_date_text),
        patient_code: body.patient_code,
    }
}

fn birth_date_text(value: BirthDateValue) -> Option<String> {
    match value {
        BirthDateValue::Text(text) => Some(text),
        BirthDateValue::Tagged { date } => Some(date),
        BirthDateValue::Number(millis) => chrono::DateTime::from_timestamp_millis(millis)
            .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
    }
}

fn nonempty(value: &Option<String>) -> bool {
    value.as_ref().is_some_and(|text| !text.trim().is_empty())
}

#[allow(dead_code)]
pub fn seal(public_key: &[u8; 32], plaintext: &[u8]) -> Result<([u8; 32], Vec<u8>), String> {
    let ephemeral = EphemeralSecret::random_from_rng(rand::rngs::OsRng);
    let encapsulated = PublicKey::from(&ephemeral).to_bytes();
    let recipient = PublicKey::from(*public_key);
    let dh = ephemeral.diffie_hellman(&recipient);
    let shared = extract_and_expand(dh.as_bytes(), &concat(&[&encapsulated, public_key]));
    let (key, nonce) = key_schedule(&shared, &[], AEAD_ID, 32);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|err| err.to_string())?;
    let cipher_text = cipher
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plaintext, aad: &[] })
        .map_err(|_| "inbox encryption failed".to_string())?;
    Ok((encapsulated, cipher_text))
}

fn open(secret: &[u8; 32], public_key: &[u8; 32], encapsulated: &[u8; 32], cipher_text: &[u8]) -> Result<Vec<u8>, String> {
    let private = StaticSecret::from(*secret);
    let ephemeral = PublicKey::from(*encapsulated);
    let dh = private.diffie_hellman(&ephemeral);
    let shared = extract_and_expand(dh.as_bytes(), &concat(&[encapsulated, public_key]));
    let (key, nonce) = key_schedule(&shared, &[], AEAD_ID, 32);
    let cipher = Aes256Gcm::new_from_slice(&key).map_err(|err| err.to_string())?;
    cipher
        .decrypt(Nonce::from_slice(&nonce), Payload { msg: cipher_text, aad: &[] })
        .map_err(|_| "inbox message could not be opened".to_string())
}

fn extract_and_expand(dh: &[u8], kem_context: &[u8]) -> [u8; 32] {
    let suite = suite_id(b"KEM", &[KEM_ID]);
    let extracted = labeled_extract(&suite, &[], "eae_prk", dh);
    let expanded = labeled_expand(&suite, &extracted, "shared_secret", kem_context, HASH_LENGTH);
    expanded.try_into().expect("shared secret")
}

fn key_schedule(shared: &[u8], info: &[u8], aead_id: u16, key_length: usize) -> (Vec<u8>, Vec<u8>) {
    let suite = suite_id(b"HPKE", &[KEM_ID, KDF_ID, aead_id]);
    let psk_id_hash = labeled_extract(&suite, &[], "psk_id_hash", &[]);
    let info_hash = labeled_extract(&suite, &[], "info_hash", info);
    let mut context = vec![0u8];
    context.extend_from_slice(&psk_id_hash);
    context.extend_from_slice(&info_hash);
    let secret = labeled_extract(&suite, shared, "secret", &[]);
    let key = labeled_expand(&suite, &secret, "key", &context, key_length);
    let nonce = labeled_expand(&suite, &secret, "base_nonce", &context, 12);
    (key, nonce)
}

fn labeled_extract(suite: &[u8], salt: &[u8], label: &str, ikm: &[u8]) -> [u8; 32] {
    let used = if salt.is_empty() { vec![0u8; HASH_LENGTH] } else { salt.to_vec() };
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&used).expect("hmac key");
    mac.update(b"HPKE-v1");
    mac.update(suite);
    mac.update(label.as_bytes());
    mac.update(ikm);
    mac.finalize().into_bytes().into()
}

fn labeled_expand(suite: &[u8], prk: &[u8], label: &str, info: &[u8], length: usize) -> Vec<u8> {
    let mut labeled = Vec::new();
    labeled.extend_from_slice(&(length as u16).to_be_bytes());
    labeled.extend_from_slice(b"HPKE-v1");
    labeled.extend_from_slice(suite);
    labeled.extend_from_slice(label.as_bytes());
    labeled.extend_from_slice(info);
    let hkdf = Hkdf::<Sha256>::from_prk(prk).expect("prk");
    let mut out = vec![0u8; length];
    hkdf.expand(&labeled, &mut out).expect("expand");
    out
}

fn suite_id(label: &[u8], ids: &[u16]) -> Vec<u8> {
    let mut suite = label.to_vec();
    for id in ids {
        suite.extend_from_slice(&id.to_be_bytes());
    }
    suite
}

fn concat(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

fn decode_key(value: &str) -> Result<[u8; 32], String> {
    let bytes = STANDARD.decode(value.trim()).map_err(|_| "inbox message key is invalid".to_string())?;
    bytes.try_into().map_err(|_| "inbox message key is invalid".to_string())
}

pub fn random_key_id() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex(&bytes)
}

pub fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes_gcm::Aes128Gcm;

    fn parse_hex(value: &str) -> Vec<u8> {
        (0..value.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&value[index..index + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn base_mode_matches_the_x25519_aes128_vector() {
        let secret = parse_hex("52c4a758a802cd8b936eceea314432798d5baf2d7e9235dc084ab1b9cfa2f736");
        let public = parse_hex("37fda3567bdbd628e88668c3c8d7e97d1d1253b6d4ea6d44c150f741f1bf4431");
        let recipient = parse_hex("3948cfe0ad1ddb695d780e59077195da6c56506b027329794ab02bca80815c4d");
        let info = parse_hex("4f6465206f6e2061204772656369616e2055726e");
        let aad = parse_hex("436f756e742d30");
        let plaintext = parse_hex("4265617574792069732074727574682c20747275746820626561757479");
        let private = StaticSecret::from(<[u8; 32]>::try_from(secret.as_slice()).unwrap());
        assert_eq!(PublicKey::from(&private).to_bytes().to_vec(), public);
        let recipient_key = PublicKey::from(<[u8; 32]>::try_from(recipient.as_slice()).unwrap());
        let dh = private.diffie_hellman(&recipient_key);
        let encapsulated = <[u8; 32]>::try_from(public.as_slice()).unwrap();
        let recipient_bytes = <[u8; 32]>::try_from(recipient.as_slice()).unwrap();
        let shared = extract_and_expand(dh.as_bytes(), &concat(&[&encapsulated, &recipient_bytes]));
        assert_eq!(hex(&shared), "fe0e18c9f024ce43799ae393c7e8fe8fce9d218875e8227b0187c04e7d2ea1fc");
        let (key, nonce) = key_schedule(&shared, &info, 1, 16);
        assert_eq!(hex(&key), "4531685d41d65f03dc48f6b8302c05b0");
        assert_eq!(hex(&nonce), "56d890e5accaaf011cff4b7d");
        let cipher = Aes128Gcm::new_from_slice(&key).unwrap();
        let cipher_text = cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: &plaintext, aad: &aad })
            .unwrap();
        assert_eq!(
            hex(&cipher_text),
            "f938558b5d72f1a23810b4be2ab4f84331acc02fc97babc53a52ae8218a355a96d8770ac83d07bea87e13c512a"
        );
    }

    #[test]
    fn aes256_round_trip_opens_the_same_plaintext() {
        let recipient = InboxSecret::generate();
        let (encapsulated, cipher_text) = seal(&recipient.public_key(), b"hello").unwrap();
        let message = InboxEncryptedMessage {
            version: 1,
            encryption: inbox_server::InboxEncryption {
                algorithm: ALGORITHM.to_string(),
                key_id: "abc123".to_string(),
                encapsulated_key: STANDARD.encode(encapsulated),
            },
            cipher_text: STANDARD.encode(cipher_text),
        };
        let plain = open(&recipient.secret_key(), &recipient.public_key(), &encapsulated, &STANDARD.decode(message.cipher_text.clone()).unwrap()).unwrap();
        assert_eq!(plain, b"hello");
    }
}
