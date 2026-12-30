use std::fs;
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::relay_http::RelayHttp;

const FILE_NAME: &str = "relay-identity.json";

#[derive(Clone)]
pub struct RelayIdentity {
    pub user_id: [u8; 16],
    pub device_id: [u8; 16],
    user_key: SigningKey,
    device_key: SigningKey,
}

#[derive(Serialize, Deserialize)]
struct StoredIdentity {
    #[serde(rename = "userId")]
    user_id: Option<String>,
    #[serde(rename = "deviceId")]
    device_id: Option<String>,
    #[serde(rename = "userSecret")]
    user_secret: String,
    #[serde(rename = "deviceSecret")]
    device_secret: String,
}

impl RelayIdentity {
    pub fn sign_message(&self, group: &[u8], epoch: u64, message: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let bytes = ee2e_message_relay::signed_message_bytes(group, epoch, &self.user_id, &self.device_id, message);
        let user_signature = self.user_key.sign(&bytes).to_bytes().to_vec();
        let device_signature = self.device_key.sign(&bytes).to_bytes().to_vec();
        (user_signature, device_signature)
    }

    pub fn sign_credential(&self, mls_public_key: &[u8]) -> Vec<u8> {
        let bytes = ee2e_message_relay::credential_request_bytes(&self.user_id, mls_public_key);
        self.user_key.sign(&bytes).to_bytes().to_vec()
    }
}

pub async fn load_or_register_relay_identity(directory: &Path, relay: &RelayHttp) -> Result<RelayIdentity, String> {
    fs::create_dir_all(directory).map_err(|err| format!("relay identity store: {err}"))?;
    let path = directory.join(FILE_NAME);
    let grant = load_grant(directory)?;
    let mut stored = if path.exists() {
        let bytes = fs::read(&path).map_err(|err| format!("relay identity store: {err}"))?;
        serde_json::from_slice(&bytes).map_err(|err| format!("relay identity store: {err}"))?
    } else {
        new_secrets()
    };
    if let (Some(user_id), Some(device_id)) = (stored.user_id.as_deref(), stored.device_id.as_deref()) {
        if let (Some(user_id), Some(device_id)) = (decode_id(user_id), decode_id(device_id)) {
            if relay.device_known(&device_id).await.unwrap_or(false) {
                return identity_from_stored(&stored, user_id, device_id);
            }
        }
    }
    for _ in 0..8 {
        stored = new_secrets();
        let user_key = signing_key(&stored.user_secret)?;
        let device_key = signing_key(&stored.device_secret)?;
        match relay
            .register_user(
                user_key.verifying_key().as_bytes(),
                device_key.verifying_key().as_bytes(),
                Some(&grant),
            )
            .await
        {
            Ok((user_id, device_id)) => {
                stored.user_id = Some(hex(&user_id));
                stored.device_id = Some(hex(&device_id));
                let bytes = serde_json::to_vec(&stored).map_err(|err| format!("relay identity store: {err}"))?;
                fs::write(&path, bytes).map_err(|err| format!("relay identity store: {err}"))?;
                set_private(&path)?;
                return identity_from_stored(&stored, user_id, device_id);
            }
            Err(code) if code == "conflict" => continue,
            Err(err) => return Err(err),
        }
    }
    Err("relay identity registration failed".to_string())
}

pub async fn load_or_issue_mls_credential(
    directory: &Path,
    relay: &RelayHttp,
    identity: &RelayIdentity,
    mls_public_key: &[u8],
) -> Result<Vec<u8>, String> {
    let path = directory.join("mls-credential.json");
    if path.exists() {
        let bytes = fs::read(&path).map_err(|err| format!("mls credential store: {err}"))?;
        let stored: StoredCredential = serde_json::from_slice(&bytes).map_err(|err| format!("mls credential store: {err}"))?;
        let chain = STANDARD
            .decode(stored.chain.trim())
            .map_err(|_| "mls credential is invalid".to_string())?;
        return Ok(chain);
    }
    let signature = identity.sign_credential(mls_public_key);
    let chain = relay.issue_credential(&identity.user_id, mls_public_key, &signature).await?;
    let stored = StoredCredential {
        chain: STANDARD.encode(&chain),
    };
    fs::write(&path, serde_json::to_vec(&stored).map_err(|err| format!("mls credential store: {err}"))?)
        .map_err(|err| format!("mls credential store: {err}"))?;
    set_private(&path)?;
    Ok(chain)
}

fn load_grant(directory: &Path) -> Result<serde_json::Value, String> {
    let path = directory.join("grant.json");
    let fallback = directory.parent().map(|parent| parent.join("grant.json"));
    let bytes = fs::read(&path).or_else(|_| {
        fallback
            .as_ref()
            .ok_or_else(|| "practice grant is missing".to_string())
            .and_then(|path| fs::read(path).map_err(|err| format!("practice grant: {err}")))
    })?;
    serde_json::from_slice(&bytes).map_err(|err| format!("practice grant: {err}"))
}

#[derive(Serialize, Deserialize)]
struct StoredCredential {
    chain: String,
}

fn identity_from_stored(stored: &StoredIdentity, user_id: [u8; 16], device_id: [u8; 16]) -> Result<RelayIdentity, String> {
    Ok(RelayIdentity {
        user_id,
        device_id,
        user_key: signing_key(&stored.user_secret)?,
        device_key: signing_key(&stored.device_secret)?,
    })
}

fn new_secrets() -> StoredIdentity {
    StoredIdentity {
        user_id: None,
        device_id: None,
        user_secret: STANDARD.encode(random_secret()),
        device_secret: STANDARD.encode(random_secret()),
    }
}

fn random_secret() -> [u8; 32] {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes
}

fn signing_key(secret: &str) -> Result<SigningKey, String> {
    let bytes = STANDARD
        .decode(secret.trim())
        .map_err(|_| "relay identity secret is invalid".to_string())?;
    let secret: [u8; 32] = bytes
        .try_into()
        .map_err(|_| "relay identity secret is invalid".to_string())?;
    Ok(SigningKey::from_bytes(&secret))
}

fn decode_id(value: &str) -> Option<[u8; 16]> {
    if value.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (index, chunk) in value.as_bytes().chunks(2).enumerate() {
        let text = std::str::from_utf8(chunk).ok()?;
        out[index] = u8::from_str_radix(text, 16).ok()?;
    }
    Some(out)
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn set_private(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|err| format!("relay identity store: {err}"))?;
    }
    let _ = path;
    Ok(())
}
