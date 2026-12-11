use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use x25519_dalek::{EphemeralSecret, PublicKey, StaticSecret};

const KEM_SUITE: &[u8] = b"KEM\x00\x20";
const HPKE_SUITE: &[u8] = b"HPKE\x00\x20\x00\x01\x00\x03";
const INBOX_KID: u64 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairRequest {
    pub t: String,
    #[serde(with = "serde_bytes")]
    pub id: Vec<u8>,
    pub ts: u64,
    #[serde(with = "serde_bytes")]
    pub device: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub kp: Vec<u8>,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
struct SealedInbox {
    kid: u64,
    #[serde(with = "serde_bytes")]
    enc: Vec<u8>,
    #[serde(with = "serde_bytes")]
    ct: Vec<u8>,
}

pub struct InboxKey {
    public_key: [u8; 32],
    secret_key: [u8; 32],
}

impl InboxKey {
    pub fn generate() -> Self {
        let secret = StaticSecret::random_from_rng(rand::rngs::OsRng);
        Self::from_secret(secret.to_bytes())
    }

    pub fn from_secret(secret_key: [u8; 32]) -> Self {
        let secret = StaticSecret::from(secret_key);
        let public_key = PublicKey::from(&secret);
        Self {
            public_key: public_key.to_bytes(),
            secret_key,
        }
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public_key
    }

    pub fn secret_key(&self) -> [u8; 32] {
        self.secret_key
    }

    pub fn open(&self, practice: &str, sealed: &[u8]) -> Result<PairRequest, String> {
        open_pair_request(practice, &self.secret_key, sealed)
    }
}

pub fn seal_pair_request(
    practice: &str,
    inbox_pk: &[u8],
    device: &[u8; 16],
    key_package: &[u8],
    text: &str,
) -> Result<Vec<u8>, String> {
    if !valid_practice_id(practice) {
        return Err("practice id is invalid".to_string());
    }
    if inbox_pk.len() != 32 {
        return Err("inbox key must be 32 bytes".to_string());
    }
    let chars = text.chars().count();
    if chars == 0 || chars > 4_100 {
        return Err("message must be 1 to 4100 characters".to_string());
    }
    if key_package.is_empty() || key_package.len() > 262_144 {
        return Err("key package is invalid".to_string());
    }
    let mut id = vec![0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut id);
    let request = PairRequest {
        t: "pair".to_string(),
        id,
        ts: unix_now()?,
        device: device.to_vec(),
        kp: key_package.to_vec(),
        text: text.to_string(),
    };
    let mut plain = Vec::new();
    ciborium::into_writer(&request, &mut plain).map_err(|err| err.to_string())?;
    seal_inbox(practice, INBOX_KID, inbox_pk, &plain)
}

pub fn open_pair_request(practice: &str, secret: &[u8], sealed: &[u8]) -> Result<PairRequest, String> {
    let plain = open_inbox(practice, secret, sealed)?;
    let request: PairRequest = ciborium::from_reader(plain.as_slice()).map_err(|err| err.to_string())?;
    if request.t != "pair" || request.id.len() != 16 || request.device.len() != 16 {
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

fn seal_inbox(practice: &str, kid: u64, inbox_pk: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let recipient = public_key(inbox_pk)?;
    let ephemeral = EphemeralSecret::random_from_rng(rand::rngs::OsRng);
    let enc = PublicKey::from(&ephemeral);
    let shared = ephemeral.diffie_hellman(&recipient);
    let shared_secret = extract_and_expand(shared.as_bytes(), &enc.to_bytes(), inbox_pk)?;
    let ct = seal_aead(&shared_secret, &inbox_info(practice, kid), plaintext)?;
    encode_sealed(kid, enc.to_bytes().to_vec(), ct)
}

fn open_inbox(practice: &str, secret: &[u8], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if secret.len() != 32 {
        return Err("inbox key must be 32 bytes".to_string());
    }
    let sealed: SealedInbox = ciborium::from_reader(sealed).map_err(|err| err.to_string())?;
    if sealed.kid != INBOX_KID || sealed.enc.len() != 32 {
        return Err("sealed request is invalid".to_string());
    }
    let secret = StaticSecret::from(array32(secret)?);
    let enc = public_key(&sealed.enc)?;
    let shared = secret.diffie_hellman(&enc);
    let public_key = PublicKey::from(&secret).to_bytes();
    let shared_secret = extract_and_expand(shared.as_bytes(), &sealed.enc, &public_key)?;
    open_aead(&shared_secret, &inbox_info(practice, sealed.kid), &sealed.ct)
}

fn encode_sealed(kid: u64, enc: Vec<u8>, ct: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    ciborium::into_writer(&SealedInbox { kid, enc, ct }, &mut bytes).map_err(|err| err.to_string())?;
    Ok(bytes)
}

fn inbox_info(practice: &str, kid: u64) -> Vec<u8> {
    let mut info = b"AZD/1 inbox".to_vec();
    info.push(0);
    info.extend_from_slice(practice.as_bytes());
    info.push(0);
    info.extend_from_slice(kid.to_string().as_bytes());
    info
}

fn extract_and_expand(dh: &[u8], enc: &[u8], recipient: &[u8]) -> Result<[u8; 32], String> {
    let mut kem_context = Vec::with_capacity(enc.len() + recipient.len());
    kem_context.extend_from_slice(enc);
    kem_context.extend_from_slice(recipient);
    let eae = labeled_extract(KEM_SUITE, b"", "eae_prk", dh)?;
    let mut shared = [0u8; 32];
    labeled_expand(KEM_SUITE, &eae, "shared_secret", &kem_context, &mut shared)?;
    Ok(shared)
}

fn seal_aead(shared_secret: &[u8; 32], info: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let (key, nonce) = key_schedule(shared_secret, info)?;
    ChaCha20Poly1305::new(Key::from_slice(&key))
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: b"",
            },
        )
        .map_err(|_| "could not seal the inbox message".to_string())
}

fn open_aead(shared_secret: &[u8; 32], info: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    let (key, nonce) = key_schedule(shared_secret, info)?;
    ChaCha20Poly1305::new(Key::from_slice(&key))
        .decrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: ciphertext,
                aad: b"",
            },
        )
        .map_err(|_| "could not open the inbox message".to_string())
}

fn key_schedule(shared_secret: &[u8; 32], info: &[u8]) -> Result<([u8; 32], [u8; 12]), String> {
    let psk_id_hash = labeled_extract(HPKE_SUITE, b"", "psk_id_hash", b"")?;
    let info_hash = labeled_extract(HPKE_SUITE, b"", "info_hash", info)?;
    let mut context = Vec::with_capacity(1 + 32 + 32);
    context.push(0);
    context.extend_from_slice(&psk_id_hash);
    context.extend_from_slice(&info_hash);
    let secret = labeled_extract(HPKE_SUITE, shared_secret, "secret", b"")?;
    let mut key = [0u8; 32];
    let mut nonce = [0u8; 12];
    labeled_expand(HPKE_SUITE, &secret, "key", &context, &mut key)?;
    labeled_expand(HPKE_SUITE, &secret, "base_nonce", &context, &mut nonce)?;
    Ok((key, nonce))
}

fn labeled_extract(suite: &[u8], salt: &[u8], label: &str, ikm: &[u8]) -> Result<[u8; 32], String> {
    let mut labeled = Vec::new();
    labeled.extend_from_slice(b"HPKE-v1");
    labeled.extend_from_slice(suite);
    labeled.extend_from_slice(label.as_bytes());
    labeled.extend_from_slice(ikm);
    let zero_salt = [0u8; 32];
    let salt = if salt.is_empty() { zero_salt.as_slice() } else { salt };
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(salt).map_err(|err| err.to_string())?;
    mac.update(&labeled);
    let digest = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    Ok(out)
}

fn labeled_expand(suite: &[u8], prk: &[u8], label: &str, info: &[u8], out: &mut [u8]) -> Result<(), String> {
    let mut labeled = Vec::new();
    let len = u16::try_from(out.len()).map_err(|_| "expand length is too large".to_string())?;
    labeled.extend_from_slice(&len.to_be_bytes());
    labeled.extend_from_slice(b"HPKE-v1");
    labeled.extend_from_slice(suite);
    labeled.extend_from_slice(label.as_bytes());
    labeled.extend_from_slice(info);
    Hkdf::<Sha256>::from_prk(prk)
        .map_err(|err| err.to_string())?
        .expand(&labeled, out)
        .map_err(|err| err.to_string())
}

fn public_key(bytes: &[u8]) -> Result<PublicKey, String> {
    Ok(PublicKey::from(array32(bytes)?))
}

fn array32(bytes: &[u8]) -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    if bytes.len() != 32 {
        return Err("inbox key must be 32 bytes".to_string());
    }
    key.copy_from_slice(bytes);
    Ok(key)
}

fn valid_practice_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 3 || bytes.len() > 40 {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && bytes[0] != b'-'
        && bytes[bytes.len() - 1] != b'-'
}

fn unix_now() -> Result<u64, String> {
    #[cfg(not(target_arch = "wasm32"))]
    use std::time::{SystemTime, UNIX_EPOCH};
    #[cfg(target_arch = "wasm32")]
    use web_time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_pair_request_opens() {
        let key = InboxKey::generate();
        let device = [7u8; 16];
        let sealed = seal_pair_request("doctors-office", &key.public_key(), &device, b"key-package", "hello").unwrap();
        let opened = key.open("doctors-office", &sealed).unwrap();
        assert_eq!(opened.device, device);
        assert_eq!(opened.text, "hello");
        assert!(key.open("other-office", &sealed).is_err());
    }
}
