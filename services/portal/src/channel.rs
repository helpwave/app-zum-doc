use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::api::hex_key;

pub fn open_channel(device: &str) -> Value {
    let mut group = [0u8; 16];
    let mut welcome = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut group);
    rand::rngs::OsRng.fill_bytes(&mut welcome);
    let key = Sha256::digest(welcome);
    json!({
        "device": device,
        "group": hex_key(&group),
        "welcome": STANDARD.encode(welcome),
        "key": STANDARD.encode(key),
        "epoch": 0,
    })
}

pub fn seal_text(key: &[u8], text: &str) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "channel key is invalid".to_string())?;
    let mut nonce = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let encrypted = cipher
        .encrypt(Nonce::from_slice(&nonce), text.as_bytes())
        .map_err(|_| "could not encrypt the message".to_string())?;
    let mut message = nonce.to_vec();
    message.extend(encrypted);
    Ok(message)
}

pub fn open_text(key: &[u8], message: &[u8]) -> Result<String, String> {
    if message.len() < 13 {
        return Err("the message could not be decrypted".to_string());
    }
    let (nonce, body) = message.split_at(12);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "channel key is invalid".to_string())?;
    let plain = cipher
        .decrypt(Nonce::from_slice(nonce), body)
        .map_err(|_| "the message could not be decrypted".to_string())?;
    String::from_utf8(plain).map_err(|_| "the message could not be decrypted".to_string())
}

pub fn decode_key(value: &str) -> Result<Vec<u8>, String> {
    let key = STANDARD.decode(value.trim()).map_err(|_| "channel key is invalid".to_string())?;
    if key.len() != 32 {
        return Err("channel key is invalid".to_string());
    }
    Ok(key)
}
