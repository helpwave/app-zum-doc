mod credentials;

use std::collections::{HashMap, HashSet};

use self::credentials::{verify_patient_credential, verify_practice_credential, PRACTICE_ID};
use openmls::prelude::tls_codec::Deserialize as TlsDeserialize;
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use ee2e_message_relay::{decode_application, encode_acknowledgement, encode_note, encode_request, ApplicationMessage};
use inbox_server::InboxEncryptedMessage;

use crate::inbox_crypto::PairRequest;
use crate::inbox_key::InboxKeys;

pub const ECHO_PREFIX: &str = "Doctors Echo: ";
pub const PRACTICE: &str = PRACTICE_ID;

const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_CHACHA20POLY1305_SHA256_Ed25519;

#[derive(Debug)]
pub struct SessionError {
    message: String,
}

impl SessionError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SessionError {}

pub struct Admitted {
    pub group: Vec<u8>,
    pub epoch: u64,
    pub welcome: Vec<u8>,
}

pub struct Outgoing {
    pub group: Vec<u8>,
    pub epoch: u64,
    pub message: Vec<u8>,
}

pub struct Handled {
    pub text: String,
    pub reply: Outgoing,
}

pub struct PracticeSession {
    provider: OpenMlsRustCrypto,
    signer: SignatureKeyPair,
    credential: Vec<u8>,
    #[allow(dead_code)]
    practice_id: String,
    inbox: InboxKeys,
    seen: HashSet<Vec<u8>>,
    groups: HashMap<Vec<u8>, MlsGroup>,
}

impl PracticeSession {
    pub fn open(
        practice_id: String,
        inbox: InboxKeys,
        signer: SignatureKeyPair,
        credential: Vec<u8>,
    ) -> Result<Self, SessionError> {
        let provider = OpenMlsRustCrypto::default();
        signer.store(provider.storage()).map_err(fail)?;
        verify_practice_credential(&credential, signer.public())?;
        Ok(Self {
            provider,
            signer,
            credential,
            practice_id,
            inbox,
            seen: HashSet::new(),
            groups: HashMap::new(),
        })
    }

    pub fn inbox_public(&self) -> [u8; 32] {
        self.inbox.current_public()
    }

    pub fn open_request(&mut self, message: &InboxEncryptedMessage) -> Result<PairRequest, SessionError> {
        let request = self.inbox.open(message).map_err(SessionError::new)?;
        if !self.seen.insert(request.id.clone()) {
            return Err(SessionError::new("duplicate request"));
        }
        Ok(request)
    }

    pub fn admit(
        &mut self,
        user_id: [u8; 16],
        key_package: &[u8],
        group_id: [u8; 16],
    ) -> Result<Admitted, SessionError> {
        let kp = KeyPackageIn::tls_deserialize_exact(key_package)
            .map_err(fail)?
            .validate(self.provider.crypto(), ProtocolVersion::Mls10)
            .map_err(fail)?;
        if kp.ciphersuite() != CIPHERSUITE {
            return Err(SessionError::new("key package ciphersuite must be 0x0003"));
        }
        if kp.leaf_node().credential().credential_type() != CredentialType::X509 {
            return Err(SessionError::new("key package credential must be an x509 patient credential"));
        }
        verify_patient_credential(
            kp.leaf_node().credential().serialized_content(),
            &user_id,
            kp.leaf_node().signature_key().as_slice(),
        )?;
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .use_ratchet_tree_extension(true)
            .capabilities(mls_capabilities())
            .build();
        let mut group = MlsGroup::new_with_group_id(
            &self.provider,
            &self.signer,
            &config,
            GroupId::from_slice(&group_id),
            self.leaf_credential(),
        )
        .map_err(fail)?;
        let (_commit, welcome, _info) = group
            .add_members(&self.provider, &self.signer, std::slice::from_ref(&kp))
            .map_err(fail)?;
        let welcome_bytes = welcome.to_bytes().map_err(fail)?;
        group.merge_pending_commit(&self.provider).map_err(fail)?;
        let epoch = group.epoch().as_u64();
        let group_id = group.group_id().as_slice().to_vec();
        self.groups.insert(group_id.clone(), group);
        Ok(Admitted {
            group: group_id,
            epoch,
            welcome: welcome_bytes,
        })
    }

    pub fn handle_application(&mut self, group_id: &[u8], message: &[u8]) -> Result<Option<Handled>, SessionError> {
        let text = self.read_text(group_id, message)?;
        if text.starts_with(ECHO_PREFIX) {
            return Ok(None);
        }
        let reply_text = format!("{ECHO_PREFIX}{text}");
        let reply = self.seal_text(group_id, &reply_text)?;
        Ok(Some(Handled { text, reply }))
    }

    pub fn read_text(&mut self, group_id: &[u8], message: &[u8]) -> Result<String, SessionError> {
        match self.read_application(group_id, message)? {
            ApplicationMessage::Text { text, .. } => Ok(text),
            ApplicationMessage::Acknowledgement { .. } | ApplicationMessage::Request { .. } => {
                Err(SessionError::new("expected a text message"))
            }
        }
    }

    pub fn read_application(&mut self, group_id: &[u8], message: &[u8]) -> Result<ApplicationMessage, SessionError> {
        let Self {
            provider, groups, ..
        } = self;
        let group = groups
            .get_mut(group_id)
            .ok_or_else(|| SessionError::new("unknown group"))?;
        let plain = decrypt_application(provider, group, message)?;
        decode_application(&plain).map_err(SessionError::new)
    }

    pub fn seal_text(&mut self, group_id: &[u8], text: &str) -> Result<Outgoing, SessionError> {
        let plain = encode_note(text).map_err(SessionError::new)?;
        self.seal_plain(group_id, &plain)
    }

    pub fn seal_request(
        &mut self,
        group_id: &[u8],
        request_type: &str,
        request_id: &str,
        request_sequence_number: i64,
        command: &serde_json::Value,
    ) -> Result<Outgoing, SessionError> {
        let plain = encode_request(request_type, request_id, request_sequence_number, command).map_err(SessionError::new)?;
        self.seal_plain(group_id, &plain)
    }

    pub fn seal_acknowledgement(
        &mut self,
        group_id: &[u8],
        acknowledged_from: i64,
        acknowledged_until: i64,
        status: &str,
    ) -> Result<Outgoing, SessionError> {
        let plain = encode_acknowledgement(acknowledged_from, acknowledged_until, status).map_err(SessionError::new)?;
        self.seal_plain(group_id, &plain)
    }

    fn seal_plain(&mut self, group_id: &[u8], plain: &[u8]) -> Result<Outgoing, SessionError> {
        let Self {
            provider,
            signer,
            groups,
            ..
        } = self;
        let group = groups
            .get_mut(group_id)
            .ok_or_else(|| SessionError::new("unknown group"))?;
        let epoch = group.epoch().as_u64();
        let message = encrypt_application(provider, signer, group, plain)?;
        Ok(Outgoing {
            group: group_id.to_vec(),
            epoch,
            message,
        })
    }

    fn leaf_credential(&self) -> CredentialWithKey {
        CredentialWithKey {
            credential: Credential::new(CredentialType::X509, self.credential.clone()),
            signature_key: self.signer.public().into(),
        }
    }
}

fn encrypt_application(
    provider: &OpenMlsRustCrypto,
    signer: &SignatureKeyPair,
    group: &mut MlsGroup,
    plain: &[u8],
) -> Result<Vec<u8>, SessionError> {
    group
        .create_message(provider, signer, plain)
        .map_err(fail)?
        .to_bytes()
        .map_err(fail)
}

fn decrypt_application(
    provider: &OpenMlsRustCrypto,
    group: &mut MlsGroup,
    message: &[u8],
) -> Result<Vec<u8>, SessionError> {
    let incoming = MlsMessageIn::tls_deserialize_exact(message).map_err(fail)?;
    let protocol = incoming.try_into_protocol_message().map_err(fail)?;
    let processed = group.process_message(provider, protocol).map_err(fail)?;
    match processed.into_content() {
        ProcessedMessageContent::ApplicationMessage(application) => Ok(application.into_bytes()),
        _ => Err(SessionError::new("expected an application message")),
    }
}

fn mls_capabilities() -> Capabilities {
    Capabilities::builder()
        .credentials(vec![CredentialType::Basic, CredentialType::X509])
        .build()
}

fn fail<E: std::fmt::Debug>(err: E) -> SessionError {
    SessionError::new(format!("{err:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openmls::prelude::tls_codec::Serialize as TlsSerialize;
    use rcgen::{
        CertificateParams, DnType, IsCa, KeyPair, KeyUsagePurpose, SanType, SubjectPublicKeyInfo,
    };
    use time::{Duration, OffsetDateTime};

    const CA_CERT: &str = include_str!("../../../../examples/certificates/relay-ca/ca.crt");
    const CA_KEY: &str = include_str!("../../../../examples/certificates/relay-ca/ca.key");

    fn issue_chain(role: &str, user_id: &[u8], mls_public_key: &[u8]) -> Vec<u8> {
        let ca_der = ee2e_message_relay::pem_to_der(CA_CERT).unwrap();
        let ca_key = KeyPair::from_pem(CA_KEY).unwrap();
        let ca_params = CertificateParams::from_ca_cert_der(&ca_der.clone().into()).unwrap();
        let issuer = ca_params.self_signed(&ca_key).unwrap();
        let mut params = CertificateParams::default();
        let now = OffsetDateTime::now_utc();
        params.not_before = now;
        params.not_after = now + Duration::days(90);
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.distinguished_name.push(DnType::CommonName, hex_id(user_id));
        let uri = format!("azd:{role}:{}", hex_id(user_id));
        params.subject_alt_names.push(SanType::URI(uri.try_into().unwrap()));
        let mut spki = vec![
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        spki.extend_from_slice(mls_public_key);
        let public_key = SubjectPublicKeyInfo::from_der(&spki).unwrap();
        let leaf = params.signed_by(&public_key, &issuer, &ca_key).unwrap();
        ee2e_message_relay::encode_x509_credential(leaf.der(), &ca_der)
    }

    fn hex_id(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn practice_session() -> PracticeSession {
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
        let credential = issue_chain(ee2e_message_relay::ROLE_PRACTICE, &[4u8; 16], signer.public());
        PracticeSession::open(
            "doctors-office".to_string(),
            crate::inbox_key::InboxKeys::for_tests(),
            signer,
            credential,
        )
        .unwrap()
    }

    fn patient_package(user_id: [u8; 16]) -> Vec<u8> {
        let provider = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
        signer.store(provider.storage()).unwrap();
        let chain = issue_chain(ee2e_message_relay::ROLE_PATIENT, &user_id, signer.public());
        let credential = CredentialWithKey {
            credential: Credential::new(CredentialType::X509, chain),
            signature_key: signer.public().into(),
        };
        KeyPackage::builder()
            .leaf_node_capabilities(mls_capabilities())
            .build(CIPHERSUITE, &provider, &signer, credential)
            .unwrap()
            .key_package()
            .tls_serialize_detached()
            .unwrap()
    }

    #[test]
    fn admit_accepts_a_matching_patient_credential() {
        let mut session = practice_session();
        let user_id = [9u8; 16];
        let admitted = session.admit(user_id, &patient_package(user_id), [3u8; 16]).unwrap();
        assert_eq!(admitted.group, vec![3u8; 16]);
    }

    #[test]
    fn admit_rejects_a_mismatched_user_id() {
        let mut session = practice_session();
        let package = patient_package([9u8; 16]);
        let rejected = session.admit([8u8; 16], &package, [3u8; 16]);
        assert!(rejected.is_err());
    }

    #[test]
    fn admit_rejects_a_basic_credential() {
        let mut session = practice_session();
        let provider = OpenMlsRustCrypto::default();
        let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
        signer.store(provider.storage()).unwrap();
        let credential = CredentialWithKey {
            credential: BasicCredential::new(b"patient".to_vec()).into(),
            signature_key: signer.public().into(),
        };
        let package = KeyPackage::builder()
            .build(CIPHERSUITE, &provider, &signer, credential)
            .unwrap()
            .key_package()
            .tls_serialize_detached()
            .unwrap();
        let rejected = session.admit([9u8; 16], &package, [3u8; 16]);
        assert!(rejected.is_err());
    }
}
