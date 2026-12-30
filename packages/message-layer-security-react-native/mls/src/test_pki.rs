use openmls::prelude::tls_codec::Deserialize as TlsDeserialize;
use openmls::prelude::*;
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use rcgen::{
    CertificateParams, DnType, IsCa, KeyPair, KeyUsagePurpose, SanType, SubjectPublicKeyInfo,
};
use time::{Duration, OffsetDateTime};

use super::{Engine, CIPHERSUITE};

const CA_CERT: &str = include_str!("../../../../examples/certificates/relay-ca/ca.crt");
const CA_KEY: &str = include_str!("../../../../examples/certificates/relay-ca/ca.key");
pub fn issue_chain(role: &str, user_id: &[u8], mls_public_key: &[u8]) -> Vec<u8> {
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

pub fn patient_engine(device: [u8; 16], user_id: [u8; 16]) -> Engine {
    let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
    let credential = issue_chain(ee2e_message_relay::ROLE_PATIENT, &user_id, signer.public());
    Engine::create_with_signer(device.to_vec(), user_id.to_vec(), signer, credential).unwrap()
}

pub struct PracticeChat {
    pub group: Vec<u8>,
    pub welcome: Vec<u8>,
    provider: OpenMlsRustCrypto,
    signer: SignatureKeyPair,
}

impl PracticeChat {
    pub fn encrypt_note(&self, text: &str) -> Vec<u8> {
        let mut group = MlsGroup::load(self.provider.storage(), &GroupId::from_slice(&self.group))
            .unwrap()
            .unwrap();
        let plain = ee2e_message_relay::encode_note(text).unwrap();
        group.create_message(&self.provider, &self.signer, &plain).unwrap().to_bytes().unwrap()
    }

    pub fn decrypt(&self, message: &[u8]) {
        let mut group = MlsGroup::load(self.provider.storage(), &GroupId::from_slice(&self.group))
            .unwrap()
            .unwrap();
        let incoming = MlsMessageIn::tls_deserialize_exact(message).unwrap();
        let protocol = incoming.try_into_protocol_message().unwrap();
        group.process_message(&self.provider, protocol).unwrap();
    }
}

pub fn practice_welcome(key_package: &[u8], group_id: [u8; 16]) -> PracticeChat {
    practice_welcome_with_credential(key_package, group_id, true)
}

pub fn practice_welcome_with_basic_credential(key_package: &[u8], group_id: [u8; 16]) -> PracticeChat {
    practice_welcome_with_credential(key_package, group_id, false)
}

fn practice_welcome_with_credential(key_package: &[u8], group_id: [u8; 16], issued: bool) -> PracticeChat {
    let practice = OpenMlsRustCrypto::default();
    let signer = SignatureKeyPair::new(CIPHERSUITE.signature_algorithm()).unwrap();
    signer.store(practice.storage()).unwrap();
    let credential = if issued {
        let chain = issue_chain(ee2e_message_relay::ROLE_PRACTICE, &[4u8; 16], signer.public());
        CredentialWithKey {
            credential: Credential::new(CredentialType::X509, chain),
            signature_key: signer.public().into(),
        }
    } else {
        CredentialWithKey {
            credential: BasicCredential::new(b"practice".to_vec()).into(),
            signature_key: signer.public().into(),
        }
    };
    let config = MlsGroupCreateConfig::builder()
        .ciphersuite(CIPHERSUITE)
        .use_ratchet_tree_extension(true)
        .capabilities(crate::mls_capabilities())
        .build();
    let mut practice_group = MlsGroup::new_with_group_id(
        &practice,
        &signer,
        &config,
        GroupId::from_slice(&group_id),
        credential,
    )
    .unwrap();
    let incoming = KeyPackageIn::tls_deserialize_exact(key_package).unwrap();
    let package = incoming.validate(practice.crypto(), ProtocolVersion::Mls10).unwrap();
    let (_commit, welcome, _info) = practice_group.add_members(&practice, &signer, &[package]).unwrap();
    practice_group.merge_pending_commit(&practice).unwrap();
    PracticeChat {
        group: group_id.to_vec(),
        welcome: welcome.to_bytes().unwrap(),
        provider: practice,
        signer,
    }
}

fn hex_id(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
