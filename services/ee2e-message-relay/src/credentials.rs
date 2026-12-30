use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use x509_parser::prelude::*;

pub const GRANT_PREFIX: &[u8] = b"relay-grant-v1";
pub const CREDENTIAL_PREFIX: &[u8] = b"relay-credential-v1";
pub const ROLE_PATIENT: &str = "patient";
pub const ROLE_PRACTICE: &str = "practice";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuedCredential {
    pub role: String,
    pub user_id: [u8; 16],
    pub public_key: [u8; 32],
    pub leaf: Vec<u8>,
    pub ca: Vec<u8>,
}

pub fn grant_bytes(id: &[u8], expires_at: u64) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(GRANT_PREFIX.len() + id.len() + 8);
    bytes.extend_from_slice(GRANT_PREFIX);
    bytes.extend_from_slice(id);
    bytes.extend_from_slice(&expires_at.to_be_bytes());
    bytes
}

pub fn credential_request_bytes(user_id: &[u8], mls_public_key: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(CREDENTIAL_PREFIX.len() + user_id.len() + mls_public_key.len());
    bytes.extend_from_slice(CREDENTIAL_PREFIX);
    bytes.extend_from_slice(user_id);
    bytes.extend_from_slice(mls_public_key);
    bytes
}

pub fn verify_ed25519(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let Ok(key_bytes) = <[u8; 32]>::try_from(public_key) else {
        return false;
    };
    let Ok(signature_bytes) = <[u8; 64]>::try_from(signature) else {
        return false;
    };
    let Ok(key) = VerifyingKey::from_bytes(&key_bytes) else {
        return false;
    };
    key.verify(message, &Signature::from_bytes(&signature_bytes)).is_ok()
}

pub fn pem_to_der(pem: &str) -> Result<Vec<u8>, String> {
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    decode_base64(body.trim()).ok_or_else(|| "certificate pem is invalid".to_string())
}

pub fn ca_public_key(ca_der: &[u8]) -> Result<[u8; 32], String> {
    let (_, cert) = X509Certificate::from_der(ca_der).map_err(|_| "ca certificate is invalid".to_string())?;
    public_key_of(&cert)
}

pub fn encode_x509_credential(leaf: &[u8], ca: &[u8]) -> Vec<u8> {
    let mut certs = Vec::new();
    write_vlbytes(&mut certs, leaf);
    write_vlbytes(&mut certs, ca);
    let mut out = Vec::new();
    write_vlbytes(&mut out, &certs);
    out
}

pub fn decode_x509_credential(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (certs, rest) = read_vlbytes(bytes)?;
    if !rest.is_empty() {
        return Err("credential chain is invalid".to_string());
    }
    let (leaf, rest) = read_vlbytes(certs)?;
    let (ca, rest) = read_vlbytes(rest)?;
    if !rest.is_empty() || leaf.is_empty() || ca.is_empty() {
        return Err("credential chain is invalid".to_string());
    }
    Ok((leaf.to_vec(), ca.to_vec()))
}

pub fn verify_credential(
    root_der: &[u8],
    chain: &[u8],
    expected_role: &str,
    expected_user_id: Option<&[u8]>,
    mls_public_key: &[u8],
) -> Result<IssuedCredential, String> {
    let (leaf, ca) = decode_x509_credential(chain)?;
    let (_, root) = X509Certificate::from_der(root_der).map_err(|_| "root certificate is invalid".to_string())?;
    let (_, ca_cert) = X509Certificate::from_der(&ca).map_err(|_| "ca certificate is invalid".to_string())?;
    let (_, leaf_cert) = X509Certificate::from_der(&leaf).map_err(|_| "leaf certificate is invalid".to_string())?;
    verify_certificate_signature(&ca, &ca_cert, &public_key_of(&root)?)
        .map_err(|_| "ca certificate is not signed by the root".to_string())?;
    verify_certificate_signature(&leaf, &leaf_cert, &public_key_of(&ca_cert)?)
        .map_err(|_| "leaf certificate is not signed by the relay ca".to_string())?;
    if !ca_cert.is_ca() {
        return Err("relay ca certificate is invalid".to_string());
    }
    let public_key = public_key_of(&leaf_cert)?;
    if public_key.as_slice() != mls_public_key {
        return Err("credential key does not match the mls key".to_string());
    }
    let (role, user_id) = identity_of(&leaf_cert)?;
    if role != expected_role {
        return Err("credential role is invalid".to_string());
    }
    if let Some(expected) = expected_user_id {
        if user_id.as_slice() != expected {
            return Err("credential user id is invalid".to_string());
        }
    }
    Ok(IssuedCredential {
        role,
        user_id,
        public_key,
        leaf,
        ca,
    })
}

fn identity_of(cert: &X509Certificate<'_>) -> Result<(String, [u8; 16]), String> {
    let names = cert
        .subject_alternative_name()
        .map_err(|_| "credential identity is invalid".to_string())?
        .ok_or_else(|| "credential identity is invalid".to_string())?;
    for name in &names.value.general_names {
        let GeneralName::URI(uri) = name else {
            continue;
        };
        let Some(rest) = uri.strip_prefix("azd:") else {
            continue;
        };
        let Some((role, user_hex)) = rest.split_once(':') else {
            continue;
        };
        if role != ROLE_PATIENT && role != ROLE_PRACTICE {
            continue;
        }
        let user_id = decode_hex(user_hex).ok_or_else(|| "credential user id is invalid".to_string())?;
        let user_id: [u8; 16] = user_id.try_into().map_err(|_| "credential user id is invalid".to_string())?;
        return Ok((role.to_string(), user_id));
    }
    Err("credential identity is invalid".to_string())
}

fn verify_certificate_signature(
    der: &[u8],
    cert: &X509Certificate<'_>,
    issuer_public_key: &[u8; 32],
) -> Result<(), String> {
    let tbs = tbs_certificate_der(der)?;
    if !verify_ed25519(issuer_public_key, tbs, cert.signature_value.data.as_ref()) {
        return Err("certificate signature is invalid".to_string());
    }
    Ok(())
}

fn tbs_certificate_der(der: &[u8]) -> Result<&[u8], String> {
    let content = der_sequence_content(der)?;
    let (tbs, _) = read_der_element(content)?;
    Ok(tbs)
}

fn der_sequence_content(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.first() != Some(&0x30) {
        return Err("certificate der is invalid".to_string());
    }
    let (element, _) = read_der_element(bytes)?;
    let header = element.len() - der_content_len(element)?;
    Ok(&element[header..])
}

fn der_content_len(element: &[u8]) -> Result<usize, String> {
    if element.len() < 2 {
        return Err("certificate der is invalid".to_string());
    }
    if element[1] & 0x80 == 0 {
        Ok(element[1] as usize)
    } else {
        let count = (element[1] & 0x7f) as usize;
        if count == 0 || count > 3 || element.len() < 2 + count {
            return Err("certificate der is invalid".to_string());
        }
        let mut len = 0usize;
        for byte in &element[2..2 + count] {
            len = (len << 8) | *byte as usize;
        }
        Ok(len)
    }
}

fn read_der_element(bytes: &[u8]) -> Result<(&[u8], &[u8]), String> {
    if bytes.len() < 2 {
        return Err("certificate der is invalid".to_string());
    }
    let (len, header) = if bytes[1] & 0x80 == 0 {
        (bytes[1] as usize, 2)
    } else {
        let count = (bytes[1] & 0x7f) as usize;
        if count == 0 || count > 3 || bytes.len() < 2 + count {
            return Err("certificate der is invalid".to_string());
        }
        let mut len = 0usize;
        for byte in &bytes[2..2 + count] {
            len = (len << 8) | *byte as usize;
        }
        (len, 2 + count)
    };
    if bytes.len() < header + len {
        return Err("certificate der is invalid".to_string());
    }
    Ok((&bytes[..header + len], &bytes[header + len..]))
}

fn public_key_of(cert: &X509Certificate<'_>) -> Result<[u8; 32], String> {
    cert.public_key()
        .subject_public_key
        .data
        .as_ref()
        .try_into()
        .map_err(|_| "certificate public key is invalid".to_string())
}

fn write_vlbytes(out: &mut Vec<u8>, data: &[u8]) {
    let len = data.len();
    if len < 64 {
        out.push(len as u8);
    } else if len < 16_384 {
        out.extend_from_slice(&((len as u16) | 0x4000).to_be_bytes());
    } else {
        out.extend_from_slice(&((len as u32) | 0x8000_0000).to_be_bytes());
    }
    out.extend_from_slice(data);
}

fn read_vlbytes(bytes: &[u8]) -> Result<(&[u8], &[u8]), String> {
    if bytes.is_empty() {
        return Err("credential chain is invalid".to_string());
    }
    let (len, header) = if bytes[0] & 0xc0 == 0 {
        (bytes[0] as usize, 1)
    } else if bytes[0] & 0xc0 == 0x40 {
        if bytes.len() < 2 {
            return Err("credential chain is invalid".to_string());
        }
        ((((bytes[0] as usize) & 0x3f) << 8) | bytes[1] as usize, 2)
    } else if bytes[0] & 0xc0 == 0x80 {
        if bytes.len() < 4 {
            return Err("credential chain is invalid".to_string());
        }
        (
            ((((bytes[0] as usize) & 0x3f) << 24)
                | ((bytes[1] as usize) << 16)
                | ((bytes[2] as usize) << 8)
                | bytes[3] as usize),
            4,
        )
    } else {
        return Err("credential chain is invalid".to_string());
    };
    if bytes.len() < header + len {
        return Err("credential chain is invalid".to_string());
    }
    Ok((&bytes[header..header + len], &bytes[header + len..]))
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() != 32 {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok())
        .collect()
}

fn decode_base64(value: &str) -> Option<Vec<u8>> {
    fn decode_char(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = value.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect();
    if clean.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let pad = chunk.iter().filter(|byte| **byte == b'=').count();
        let a = decode_char(chunk[0])?;
        let b = decode_char(chunk[1])?;
        let c = if chunk[2] == b'=' { 0 } else { decode_char(chunk[2])? };
        let d = if chunk[3] == b'=' { 0 } else { decode_char(chunk[3])? };
        out.push((a << 2) | (b >> 4));
        if pad < 2 {
            out.push((b << 4) | (c >> 2));
        }
        if pad < 1 {
            out.push((c << 6) | d);
        }
    }
    Some(out)
}

pub fn hex_id(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
