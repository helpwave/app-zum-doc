use std::fs;
use std::path::{Path, PathBuf};

use ee2e_message_relay::InboxKey;

#[derive(Debug)]
pub struct ConfigError {
    message: String,
}

impl ConfigError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ConfigError {}

pub fn required_practice_id() -> Result<String, ConfigError> {
    let value = std::env::var("PRACTICE_ID").map_err(|_| ConfigError::new("PRACTICE_ID is required"))?;
    let practice_id = value.trim().to_string();
    if practice_id.is_empty() {
        Err(ConfigError::new("PRACTICE_ID is required"))
    } else {
        Ok(practice_id)
    }
}

pub fn inbox_key_path() -> Result<PathBuf, ConfigError> {
    let value = std::env::var("INBOX_KEY_PATH").map_err(|_| ConfigError::new("INBOX_KEY_PATH is required"))?;
    let path = value.trim();
    if path.is_empty() {
        Err(ConfigError::new("INBOX_KEY_PATH is required"))
    } else {
        Ok(PathBuf::from(path))
    }
}

pub fn load_inbox_key(path: &Path) -> Result<InboxKey, ConfigError> {
    if path.exists() {
        let bytes = fs::read(path).map_err(|err| ConfigError::new(format!("inbox key file: {err}")))?;
        return parse_inbox_key(&bytes);
    }
    let key = InboxKey::generate();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|err| ConfigError::new(format!("inbox key file: {err}")))?;
        }
    }
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(&key.secret_key());
    bytes.extend_from_slice(&key.public_key());
    fs::write(path, &bytes).map_err(|err| ConfigError::new(format!("inbox key file: {err}")))?;
    set_private(path)?;
    Ok(key)
}

fn parse_inbox_key(bytes: &[u8]) -> Result<InboxKey, ConfigError> {
    if bytes.len() != 64 {
        return Err(ConfigError::new("inbox key file must contain 64 bytes"));
    }
    let mut secret = [0u8; 32];
    let mut public = [0u8; 32];
    secret.copy_from_slice(&bytes[..32]);
    public.copy_from_slice(&bytes[32..]);
    let key = InboxKey::from_secret(secret);
    if key.public_key() != public {
        return Err(ConfigError::new("inbox key file public key does not match the secret"));
    }
    Ok(key)
}

fn set_private(path: &Path) -> Result<(), ConfigError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|err| ConfigError::new(format!("inbox key file: {err}")))?;
    }
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inbox_key_file_keeps_the_same_pair() {
        let path = std::env::temp_dir().join(format!("portal-inbox-{}-{}", std::process::id(), "key"));
        let _ = fs::remove_file(&path);
        let created = load_inbox_key(&path).unwrap();
        let loaded = load_inbox_key(&path).unwrap();
        assert_eq!(created.public_key(), loaded.public_key());
        assert_eq!(created.secret_key(), loaded.secret_key());
        let _ = fs::remove_file(&path);
    }
}
