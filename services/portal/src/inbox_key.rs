use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use inbox_server::InboxEncryptedMessage;

use crate::inbox_crypto::{self, InboxSecret, PairRequest};
use crate::records::{PortalRecords, StoredInboxKey};

#[derive(Debug)]
pub struct ConfigError {
    message: String,
}

impl ConfigError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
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

#[derive(Clone)]
pub struct InboxKeys {
    current_id: String,
    current_public: [u8; 32],
    secrets: HashMap<String, [u8; 32]>,
    publics: HashMap<String, [u8; 32]>,
}

impl InboxKeys {
    pub fn current_id(&self) -> &str {
        &self.current_id
    }

    pub fn current_public(&self) -> [u8; 32] {
        self.current_public
    }

    #[cfg(test)]
    pub fn for_tests() -> Self {
        let secret = crate::inbox_crypto::InboxSecret::generate();
        let public_key = secret.public_key();
        let mut secrets = HashMap::new();
        let mut publics = HashMap::new();
        secrets.insert("test".to_string(), secret.secret_key());
        publics.insert("test".to_string(), public_key);
        Self {
            current_id: "test".to_string(),
            current_public: public_key,
            secrets,
            publics,
        }
    }

    pub fn open(&self, message: &InboxEncryptedMessage) -> Result<PairRequest, String> {
        let key_id = message.encryption.key_id.as_str();
        let secret = self.secrets.get(key_id).ok_or_else(|| "inbox key was not found".to_string())?;
        let public_key = self.publics.get(key_id).ok_or_else(|| "inbox key was not found".to_string())?;
        inbox_crypto::open_pair_request(secret, public_key, message)
    }
}

pub fn required_practice_id() -> Result<String, ConfigError> {
    let value = std::env::var("PRACTICE_ID").map_err(|_| ConfigError::new("PRACTICE_ID is required"))?;
    let practice_id = value.trim().to_string();
    if practice_id.is_empty() {
        Err(ConfigError::new("PRACTICE_ID is required"))
    } else {
        Ok(practice_id)
    }
}

pub fn inbox_key_store_path() -> Result<PathBuf, ConfigError> {
    let value = std::env::var("INBOX_KEY_STORE").map_err(|_| ConfigError::new("INBOX_KEY_STORE is required"))?;
    let path = value.trim();
    if path.is_empty() {
        Err(ConfigError::new("INBOX_KEY_STORE is required"))
    } else {
        Ok(PathBuf::from(path))
    }
}

pub fn load_inbox_keys(records: &PortalRecords, directory: &Path) -> Result<InboxKeys, ConfigError> {
    fs::create_dir_all(directory).map_err(|err| ConfigError::new(format!("inbox key store: {err}")))?;
    if records.inbox_keys().map_err(ConfigError::new)?.is_empty() {
        import_or_create(records, directory)?;
    }
    let rows = records.inbox_keys().map_err(ConfigError::new)?;
    let mut secrets = HashMap::new();
    let mut publics = HashMap::new();
    let mut current: Option<(String, [u8; 32])> = None;
    for row in rows {
        let public_key = fixed_key(&row.public_key)?;
        let secret = read_secret(directory, &row.store_name)?;
        let loaded = InboxSecret::from_secret(secret);
        if loaded.public_key() != public_key {
            return Err(ConfigError::new("inbox key does not match the index"));
        }
        if row.current {
            current = Some((row.key_id.clone(), public_key));
        }
        secrets.insert(row.key_id.clone(), secret);
        publics.insert(row.key_id, public_key);
    }
    let Some((current_id, current_public)) = current else {
        return Err(ConfigError::new("inbox key index has no current key"));
    };
    Ok(InboxKeys {
        current_id,
        current_public,
        secrets,
        publics,
    })
}

pub fn install_inbox_key(
    records: &PortalRecords,
    directory: &Path,
    key_id: &str,
    secret: [u8; 32],
) -> Result<(), ConfigError> {
    fs::create_dir_all(directory).map_err(|err| ConfigError::new(format!("inbox key store: {err}")))?;
    let loaded = InboxSecret::from_secret(secret);
    write_secret(directory, key_id, &loaded.secret_key())?;
    records
        .insert_inbox_key(&StoredInboxKey {
            key_id: key_id.to_string(),
            public_key: loaded.public_key().to_vec(),
            store_name: key_id.to_string(),
            current: true,
        })
        .map_err(ConfigError::new)
}

pub fn rotate_inbox_key(records: &PortalRecords, directory: &Path) -> Result<(String, [u8; 32]), ConfigError> {
    let secret = InboxSecret::generate();
    let key_id = inbox_crypto::random_key_id();
    install_inbox_key(records, directory, &key_id, secret.secret_key())?;
    Ok((key_id, secret.public_key()))
}

fn import_or_create(records: &PortalRecords, directory: &Path) -> Result<(), ConfigError> {
    let secret = match legacy_secret()? {
        Some(secret) => secret,
        None => InboxSecret::generate(),
    };
    let key_id = inbox_crypto::random_key_id();
    write_secret(directory, &key_id, &secret.secret_key())?;
    records
        .insert_inbox_key(&StoredInboxKey {
            key_id: key_id.clone(),
            public_key: secret.public_key().to_vec(),
            store_name: key_id,
            current: true,
        })
        .map_err(ConfigError::new)
}

fn legacy_secret() -> Result<Option<InboxSecret>, ConfigError> {
    let Ok(value) = std::env::var("INBOX_KEY_PATH") else {
        return Ok(None);
    };
    let path = PathBuf::from(value.trim());
    if value.trim().is_empty() || !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&path).map_err(|err| ConfigError::new(format!("inbox key file: {err}")))?;
    if bytes.len() != 64 {
        return Err(ConfigError::new("inbox key file must contain 64 bytes"));
    }
    let mut secret = [0u8; 32];
    let mut public = [0u8; 32];
    secret.copy_from_slice(&bytes[..32]);
    public.copy_from_slice(&bytes[32..]);
    let key = InboxSecret::from_secret(secret);
    if key.public_key() != public {
        return Err(ConfigError::new("inbox key file public key does not match the secret"));
    }
    Ok(Some(key))
}

fn write_secret(directory: &Path, name: &str, secret: &[u8; 32]) -> Result<(), ConfigError> {
    let path = directory.join(name);
    fs::write(&path, secret).map_err(|err| ConfigError::new(format!("inbox key store: {err}")))?;
    set_private(&path)
}

fn read_secret(directory: &Path, name: &str) -> Result<[u8; 32], ConfigError> {
    let bytes = fs::read(directory.join(name)).map_err(|err| ConfigError::new(format!("inbox key store: {err}")))?;
    bytes.try_into().map_err(|_| ConfigError::new("inbox key store entry must contain 32 bytes"))
}

fn fixed_key(bytes: &[u8]) -> Result<[u8; 32], ConfigError> {
    bytes.try_into().map_err(|_| ConfigError::new("inbox key index public key must be 32 bytes"))
}

fn set_private(path: &Path) -> Result<(), ConfigError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|err| ConfigError::new(format!("inbox key store: {err}")))?;
    }
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn created_key_round_trips_through_the_store() {
        let directory = std::env::temp_dir().join(format!("portal-inbox-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let secret = InboxSecret::generate();
        write_secret(&directory, "abc123", &secret.secret_key()).unwrap();
        let loaded = read_secret(&directory, "abc123").unwrap();
        assert_eq!(loaded, secret.secret_key());
        let _ = fs::remove_dir_all(&directory);
    }
}
