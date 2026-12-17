use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;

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
