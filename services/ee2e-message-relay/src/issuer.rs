use std::fs;
use std::path::Path;

use rcgen::{
    CertificateParams, DnType, IsCa, KeyPair, KeyUsagePurpose, SanType, SubjectPublicKeyInfo,
};
use time::{Duration, OffsetDateTime};

use crate::credentials::{hex_id, pem_to_der};

pub struct CredentialIssuer {
    ca_cert_der: Vec<u8>,
    ca_key: KeyPair,
}

impl CredentialIssuer {
    pub fn load(cert_path: &Path, key_path: &Path) -> Result<Self, String> {
        let cert_pem = fs::read_to_string(cert_path).map_err(|err| format!("relay ca certificate: {err}"))?;
        let key_pem = fs::read_to_string(key_path).map_err(|err| format!("relay ca key: {err}"))?;
        let ca_cert_der = pem_to_der(&cert_pem)?;
        let ca_key = KeyPair::from_pem(&key_pem).map_err(|err| format!("relay ca key: {err}"))?;
        Ok(Self { ca_cert_der, ca_key })
    }

    pub fn ca_cert_der(&self) -> &[u8] {
        &self.ca_cert_der
    }

    pub fn issue(&self, role: &str, user_id: &[u8], mls_public_key: &[u8]) -> Result<Vec<u8>, String> {
        if user_id.len() != 16 || mls_public_key.len() != 32 {
            return Err("malformed".to_string());
        }
        let ca_params = CertificateParams::from_ca_cert_der(&self.ca_cert_der.clone().into())
            .map_err(|err| format!("relay ca certificate: {err}"))?;
        let issuer = ca_params
            .self_signed(&self.ca_key)
            .map_err(|err| format!("relay ca certificate: {err}"))?;
        let mut params = CertificateParams::default();
        let now = OffsetDateTime::now_utc();
        params.not_before = now;
        params.not_after = now + Duration::days(90);
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.distinguished_name.push(DnType::CommonName, hex_id(user_id));
        let uri = format!("azd:{role}:{}", hex_id(user_id));
        params
            .subject_alt_names
            .push(SanType::URI(uri.try_into().map_err(|err| format!("credential identity: {err}"))?));
        let mut spki = vec![
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        spki.extend_from_slice(mls_public_key);
        let public_key = SubjectPublicKeyInfo::from_der(&spki).map_err(|err| format!("mls public key: {err}"))?;
        let leaf = params
            .signed_by(&public_key, &issuer, &self.ca_key)
            .map_err(|err| format!("credential issue: {err}"))?;
        Ok(leaf.der().to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::{encode_x509_credential, verify_credential, ROLE_PATIENT, ROLE_PRACTICE};

    #[test]
    fn issued_credentials_verify_for_the_stored_role() {
        let issuer = CredentialIssuer::load(
            Path::new("../../examples/certificates/relay-ca/ca.crt"),
            Path::new("../../examples/certificates/relay-ca/ca.key"),
        )
        .unwrap();
        let root = pem_to_der(include_str!("../../../examples/certificates/root.crt")).unwrap();
        let user_id = [9u8; 16];
        let mls_public = [7u8; 32];
        let patient_leaf = issuer.issue(ROLE_PATIENT, &user_id, &mls_public).unwrap();
        let practice_leaf = issuer.issue(ROLE_PRACTICE, &user_id, &mls_public).unwrap();
        let patient = encode_x509_credential(&patient_leaf, issuer.ca_cert_der());
        let practice = encode_x509_credential(&practice_leaf, issuer.ca_cert_der());
        verify_credential(&root, &patient, ROLE_PATIENT, Some(&user_id), &mls_public).unwrap();
        verify_credential(&root, &practice, ROLE_PRACTICE, Some(&user_id), &mls_public).unwrap();
        assert!(verify_credential(&root, &patient, ROLE_PRACTICE, Some(&user_id), &mls_public).is_err());
    }
}
