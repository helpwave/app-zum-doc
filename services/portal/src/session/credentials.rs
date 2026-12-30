use super::SessionError;
use ee2e_message_relay::{pem_to_der, verify_credential, ROLE_PATIENT, ROLE_PRACTICE};

pub const PRACTICE_ID: &str = "doctors-office";

const ROOT_CERTIFICATE: &str = include_str!("../../root.crt");

pub fn root_certificate() -> Result<Vec<u8>, SessionError> {
    pem_to_der(ROOT_CERTIFICATE).map_err(SessionError::new)
}

pub fn verify_patient_credential(
    chain: &[u8],
    user_id: &[u8],
    mls_public_key: &[u8],
) -> Result<(), SessionError> {
    let root = root_certificate()?;
    verify_credential(&root, chain, ROLE_PATIENT, Some(user_id), mls_public_key).map_err(SessionError::new)?;
    Ok(())
}

pub fn verify_practice_credential(chain: &[u8], mls_public_key: &[u8]) -> Result<(), SessionError> {
    let root = root_certificate()?;
    verify_credential(&root, chain, ROLE_PRACTICE, None, mls_public_key).map_err(SessionError::new)?;
    Ok(())
}
