mod credentials;

use std::collections::{HashMap, HashSet};

use self::credentials::{practice_credential, PatientCredential, PRACTICE_ID};
use openmls::prelude::tls_codec::Deserialize as TlsDeserialize;
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use sha2::{Digest, Sha256};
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
    portal_id: [u8; 16],
    #[allow(dead_code)]
    practice_id: String,
    inbox: InboxKeys,
    seen: HashSet<Vec<u8>>,
    groups: HashMap<Vec<u8>, MlsGroup>,
}

impl PracticeSession {
    pub fn open(practice_id: String, inbox: InboxKeys, signer: SignatureKeyPair) -> Result<Self, SessionError> {
        let provider = OpenMlsRustCrypto::default();
        signer.store(provider.storage()).map_err(fail)?;
        let portal_id = hash16(signer.public());
        let credential = practice_credential(signer.public(), &practice_id)?;
        Ok(Self {
            provider,
            signer,
            credential,
            portal_id,
            practice_id,
            inbox,
            seen: HashSet::new(),
            groups: HashMap::new(),
        })
    }

    pub fn portal_id(&self) -> [u8; 16] {
        self.portal_id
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
        device: [u8; 16],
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
        let member: PatientCredential =
            serde_json::from_slice(kp.leaf_node().credential().serialized_content()).map_err(fail)?;
        if member.role != "patient" || member.member.len() != 16 {
            return Err(SessionError::new(
                "key package credential must be a patient member",
            ));
        }
        let _device = device;
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .use_ratchet_tree_extension(true)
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
            credential: BasicCredential::new(self.credential.clone()).into(),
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

fn hash16(bytes: &[u8]) -> [u8; 16] {
    let digest = Sha256::digest(bytes);
    let mut id = [0u8; 16];
    id.copy_from_slice(&digest[..16]);
    id
}

fn fail<E: std::fmt::Debug>(err: E) -> SessionError {
    SessionError::new(format!("{err:?}"))
}
