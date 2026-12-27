use std::env;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use serde_json::json;

pub struct RelayItem {
    pub id: i64,
    pub group: Vec<u8>,
    pub epoch: u64,
    pub sequence_number: i64,
    pub sender: Vec<u8>,
    pub server_received_at: i64,
    pub message: Vec<u8>,
}

pub struct PostedMessage {
    pub sequence_number: i64,
    pub epoch: u64,
    pub sender: Vec<u8>,
    pub server_received_at: i64,
}

pub struct RelayHttp {
    base: String,
    client: reqwest::Client,
}

impl RelayHttp {
    pub fn from_env() -> Self {
        let base = env::var("RELAY_HTTP_URL").unwrap_or_else(|_| "http://127.0.0.1:7405".to_string());
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            base: base.trim_end_matches('/').to_string(),
            client,
        }
    }

    pub async fn create_group(&self, epoch: u64, owner: &[u8]) -> Result<Vec<u8>, String> {
        let response = self
            .client
            .post(format!("{}/groups", self.base))
            .json(&json!({
                "epoch": epoch,
                "owner": hex_key(owner),
            }))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if !response.status().is_success() {
            return Err(format!("relay returned {}", response.status()));
        }
        let body: CreatedGroup = response.json().await.map_err(|err| err.to_string())?;
        decode_hex(&body.id).ok_or_else(|| "relay group id is invalid".to_string())
    }

    pub async fn add_member(&self, group: &[u8], member: &[u8], epoch: u64) -> Result<(), String> {
        let response = self
            .client
            .post(format!("{}/groups/{}/members", self.base, hex_key(group)))
            .json(&json!({
                "member": hex_key(member),
                "epoch": epoch,
            }))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        accepted(response).await
    }

    pub async fn post_welcome(&self, group: &[u8], device: &[u8], epoch: u64, welcome: &[u8]) -> Result<(), String> {
        let response = self
            .client
            .post(format!("{}/groups/{}/welcomes", self.base, hex_key(group)))
            .json(&json!({
                "device": hex_key(device),
                "epoch": epoch,
                "welcome": STANDARD.encode(welcome),
            }))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        accepted(response).await
    }

    pub async fn post_message(&self, group: &[u8], sender: &[u8], epoch: u64, message: &[u8]) -> Result<PostedMessage, String> {
        let response = self
            .client
            .post(format!("{}/groups/{}/message", self.base, hex_key(group)))
            .json(&json!({
                "sender": hex_key(sender),
                "epoch": epoch,
                "message": STANDARD.encode(message),
            }))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if !response.status().is_success() {
            return Err(format!("relay returned {}", response.status()));
        }
        let body: PostedBody = response.json().await.map_err(|err| err.to_string())?;
        Ok(PostedMessage {
            sequence_number: body.sequence_number,
            epoch: body.epoch,
            sender: decode_hex(&body.sender).unwrap_or_else(|| sender.to_vec()),
            server_received_at: body.server_received_at,
        })
    }

    pub async fn messages(&self, device: &[u8], after: i64) -> Result<Vec<RelayItem>, String> {
        let response = self
            .client
            .get(format!("{}/devices/{}/messages?after={after}", self.base, hex_key(device)))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if !response.status().is_success() {
            return Err(format!("relay returned {}", response.status()));
        }
        let body: MessageList = response.json().await.map_err(|err| err.to_string())?;
        let mut items = Vec::new();
        for item in body.items {
            let group = decode_hex(&item.group).ok_or_else(|| "relay message is invalid".to_string())?;
            let message = STANDARD
                .decode(item.message.trim())
                .map_err(|_| "relay message is invalid".to_string())?;
            items.push(RelayItem {
                id: item.id,
                group,
                epoch: item.epoch,
                sequence_number: item.sequence_number,
                sender: decode_hex(&item.sender).unwrap_or_default(),
                server_received_at: item.server_received_at,
                message,
            });
        }
        Ok(items)
    }
}

#[derive(Deserialize)]
struct CreatedGroup {
    id: String,
}

#[derive(Deserialize)]
struct MessageList {
    items: Vec<MessageItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessageItem {
    id: i64,
    group: String,
    epoch: u64,
    sequence_number: i64,
    sender: String,
    server_received_at: i64,
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PostedBody {
    sequence_number: i64,
    epoch: u64,
    sender: String,
    server_received_at: i64,
}

async fn accepted(response: reqwest::Response) -> Result<(), String> {
    if response.status().is_success() {
        return Ok(());
    }
    Err(format!("relay returned {}", response.status()))
}

fn hex_key(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok())
        .collect()
}
