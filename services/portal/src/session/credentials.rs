use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::pkcs8::DecodePrivateKey;
use ed25519_dalek::{Signer, SigningKey};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, KeyPair, KeyUsagePurpose, SanType,
    PKCS_ED25519,
};
use serde::Serialize;
use serde_bytes::ByteBuf;
use time::{Duration, OffsetDateTime};

use super::SessionError;

pub const PRACTICE_ID: &str = "doctors-office";

const DELEGATION_LABEL: &[u8] = b"AZD/1 delegation";

#[derive(Serialize)]
struct DelegationTbs {
    practice: String,
    #[serde(with = "serde_bytes")]
    op_pk: Vec<u8>,
    not_before: u64,
    not_after: u64,
}

#[derive(Serialize)]
struct Delegation {
    #[serde(with = "serde_bytes")]
    tbs: Vec<u8>,
    #[serde(with = "serde_bytes")]
    sig: Vec<u8>,
}

#[derive(Serialize)]
struct PracticeCredential {
    role: String,
    practice: String,
    chain: Vec<ByteBuf>,
    delegation: Delegation,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct PatientCredential {
    pub role: String,
    #[serde(with = "serde_bytes")]
    pub member: Vec<u8>,
}

pub fn practice_credential(op_pk: &[u8], practice_id: &str) -> Result<Vec<u8>, SessionError> {
    if op_pk.len() != 32 {
        return Err(SessionError::new("operational key must be 32 bytes"));
    }
    if practice_id.trim().is_empty() {
        return Err(SessionError::new("practice id is required"));
    }
    let (identity_der, issuing_der, identity_key) = certificate_chain(practice_id)?;
    let now = unix_now()?;
    let tbs = encode(&DelegationTbs {
        practice: practice_id.to_string(),
        op_pk: op_pk.to_vec(),
        not_before: now,
        not_after: now + 13 * 24 * 60 * 60,
    })?;
    let mut signed = Vec::with_capacity(DELEGATION_LABEL.len() + 1 + tbs.len());
    signed.extend_from_slice(DELEGATION_LABEL);
    signed.push(0);
    signed.extend_from_slice(&tbs);
    let signature = identity_key.sign(&signed);
    encode(&PracticeCredential {
        role: "practice".to_string(),
        practice: practice_id.to_string(),
        chain: vec![ByteBuf::from(identity_der), ByteBuf::from(issuing_der)],
        delegation: Delegation {
            tbs,
            sig: signature.to_bytes().to_vec(),
        },
    })
}

fn certificate_chain(practice_id: &str) -> Result<(Vec<u8>, Vec<u8>, SigningKey), SessionError> {
    let not_before = OffsetDateTime::now_utc();
    let not_after = not_before + Duration::days(90);

    let root_key = KeyPair::generate_for(&PKCS_ED25519).map_err(fail)?;
    let root_params = ca_params("AZD Demo Root", not_before, not_after)?;
    let root = root_params.self_signed(&root_key).map_err(fail)?;

    let issuing_key = KeyPair::generate_for(&PKCS_ED25519).map_err(fail)?;
    let issuing_params = ca_params("AZD Demo Issuing CA", not_before, not_after)?;
    let issuing = issuing_params
        .signed_by(&issuing_key, &root, &root_key)
        .map_err(fail)?;

    let identity_key = KeyPair::generate_for(&PKCS_ED25519).map_err(fail)?;
    let mut identity_params = CertificateParams::default();
    identity_params.not_before = not_before;
    identity_params.not_after = not_after;
    identity_params.is_ca = IsCa::ExplicitNoCa;
    identity_params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    identity_params
        .distinguished_name
        .push(DnType::OrganizationName, "Doctors Office");
    identity_params
        .distinguished_name
        .push(DnType::LocalityName, "Berlin");
    identity_params
        .distinguished_name
        .push(DnType::CommonName, practice_id);
    let uri = SanType::URI(format!("azd:practice:{practice_id}").try_into().map_err(fail)?);
    identity_params.subject_alt_names = vec![uri];
    let identity = identity_params
        .signed_by(&identity_key, &issuing, &issuing_key)
        .map_err(fail)?;

    let signing = SigningKey::from_pkcs8_der(&identity_key.serialize_der()).map_err(fail)?;
    Ok((identity.der().to_vec(), issuing.der().to_vec(), signing))
}

fn ca_params(
    name: &str,
    not_before: OffsetDateTime,
    not_after: OffsetDateTime,
) -> Result<CertificateParams, SessionError> {
    let mut params = CertificateParams::default();
    params.not_before = not_before;
    params.not_after = not_after;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.distinguished_name.push(DnType::CommonName, name);
    Ok(params)
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, SessionError> {
    serde_json::to_vec(value).map_err(fail)
}

fn unix_now() -> Result<u64, SessionError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(fail)
}

fn fail<E: std::fmt::Display>(err: E) -> SessionError {
    SessionError::new(err.to_string())
}
