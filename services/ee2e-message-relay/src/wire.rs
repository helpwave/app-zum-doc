#[cfg(feature = "net")]
use std::io::{self};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_arch = "wasm32")]
use web_time::{SystemTime, UNIX_EPOCH};

use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_bytes::ByteBuf;
#[cfg(feature = "net")]
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[cfg(feature = "net")]
const MAX_FRAME: usize = 1_048_576;
const MAX_NOTE: usize = 4_100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Portal,
    Device,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Frame {
    Hello {
        role: Role,
        #[serde(with = "serde_bytes")]
        id: Vec<u8>,
    },
    Group {
        #[serde(with = "serde_bytes")]
        group: Vec<u8>,
        epoch: u64,
        members: Vec<ByteBuf>,
    },
    Message {
        #[serde(with = "serde_bytes")]
        group: Vec<u8>,
        epoch: u64,
        #[serde(with = "serde_bytes")]
        user_id: Vec<u8>,
        #[serde(with = "serde_bytes")]
        device_id: Vec<u8>,
        #[serde(with = "serde_bytes")]
        user_signature: Vec<u8>,
        #[serde(with = "serde_bytes")]
        device_signature: Vec<u8>,
        #[serde(with = "serde_bytes")]
        msg: Vec<u8>,
    },
    Item {
        #[serde(with = "serde_bytes")]
        group: Vec<u8>,
        #[serde(with = "serde_bytes")]
        msg: Vec<u8>,
        #[serde(default)]
        epoch: u64,
        #[serde(default)]
        sequence_number: i64,
        #[serde(default, with = "serde_bytes")]
        sender: Vec<u8>,
        #[serde(default)]
        server_received_at: i64,
    },
    Grant {
        #[serde(with = "serde_bytes")]
        device: Vec<u8>,
        #[serde(with = "serde_bytes")]
        group: Vec<u8>,
        epoch: u64,
        #[serde(with = "serde_bytes")]
        welcome: Vec<u8>,
    },
    Ack,
    Err {
        code: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinRequest {
    #[serde(with = "serde_bytes")]
    pub device: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub kp: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinResponse {
    #[serde(with = "serde_bytes")]
    pub group: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub welcome: Vec<u8>,
    pub epoch: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredGroup {
    #[serde(with = "serde_bytes")]
    pub device: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub member: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub group: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub welcome: Vec<u8>,
    pub epoch: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct NoteEnvelope {
    v: u8,
    #[serde(with = "serde_bytes")]
    id: Vec<u8>,
    ts: u64,
    body: NoteBody,
}

#[derive(Debug, Serialize, Deserialize)]
struct NoteBody {
    t: String,
    text: String,
}

pub const SIGNED_MESSAGE_PREFIX: &[u8] = b"relay-message-v1";

pub fn signed_message_bytes(
    group: &[u8],
    epoch: u64,
    user_id: &[u8],
    device_id: &[u8],
    message_cipher: &[u8],
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(
        SIGNED_MESSAGE_PREFIX.len() + group.len() + 8 + user_id.len() + device_id.len() + message_cipher.len(),
    );
    bytes.extend_from_slice(SIGNED_MESSAGE_PREFIX);
    bytes.extend_from_slice(group);
    bytes.extend_from_slice(&epoch.to_be_bytes());
    bytes.extend_from_slice(user_id);
    bytes.extend_from_slice(device_id);
    bytes.extend_from_slice(message_cipher);
    bytes
}

pub fn encode_note(text: &str) -> Result<Vec<u8>, String> {
    let chars = text.chars().count();
    if chars == 0 || chars > MAX_NOTE {
        return Err(format!("note text must be 1 to {MAX_NOTE} characters"));
    }
    let mut id = vec![0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut id);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| err.to_string())?
        .as_secs();
    let envelope = NoteEnvelope {
        v: 1,
        id,
        ts,
        body: NoteBody {
            t: "note".to_string(),
            text: text.to_string(),
        },
    };
    to_json(&envelope)
}

pub fn decode_note(bytes: &[u8]) -> Result<String, String> {
    match decode_application(bytes)? {
        ApplicationMessage::Text { text, .. } => Ok(text),
        ApplicationMessage::Acknowledgement { .. } | ApplicationMessage::Request { .. } => {
            Err("unsupported note".to_string())
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ApplicationMessage {
    Text {
        text: String,
        send_at: u64,
    },
    Acknowledgement {
        acknowledged_from: i64,
        acknowledged_until: i64,
        status: String,
        send_at: u64,
    },
    Request {
        request_type: String,
        request_id: String,
        request_sequence_number: i64,
        command: serde_json::Value,
        send_at: u64,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct AcknowledgementBody {
    t: String,
    acknowledged_from: i64,
    acknowledged_until: i64,
    status: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct AcknowledgementEnvelope {
    v: u8,
    #[serde(with = "serde_bytes")]
    id: Vec<u8>,
    ts: u64,
    body: AcknowledgementBody,
}

pub fn encode_acknowledgement(
    acknowledged_from: i64,
    acknowledged_until: i64,
    status: &str,
) -> Result<Vec<u8>, String> {
    if acknowledged_from <= 0 || acknowledged_until < acknowledged_from {
        return Err("acknowledgement range is invalid".to_string());
    }
    if !matches!(status, "processed" | "read" | "received" | "received-failed" | "processing-failed") {
        return Err("acknowledgement status is invalid".to_string());
    }
    let mut id = vec![0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut id);
    let ts = now_millis()?;
    to_json(&AcknowledgementEnvelope {
        v: 1,
        id,
        ts,
        body: AcknowledgementBody {
            t: "acknowledgement".to_string(),
            acknowledged_from,
            acknowledged_until,
            status: status.to_string(),
        },
    })
}

#[derive(Debug, Serialize, Deserialize)]
struct RequestBody {
    t: String,
    #[serde(rename = "requestType")]
    request_type: String,
    #[serde(rename = "requestId")]
    request_id: String,
    #[serde(rename = "requestSequenceNumber")]
    request_sequence_number: i64,
    command: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize)]
struct RequestEnvelope {
    v: u8,
    #[serde(with = "serde_bytes")]
    id: Vec<u8>,
    ts: u64,
    body: RequestBody,
}

pub fn encode_request(
    request_type: &str,
    request_id: &str,
    request_sequence_number: i64,
    command: &serde_json::Value,
) -> Result<Vec<u8>, String> {
    if !matches!(request_type, "appointment" | "prescription" | "transfer_refferal") {
        return Err("request type is invalid".to_string());
    }
    if request_id.trim().is_empty() {
        return Err("request id is invalid".to_string());
    }
    if request_sequence_number < 0 {
        return Err("request sequence is invalid".to_string());
    }
    if !command.is_object() {
        return Err("request command is invalid".to_string());
    }
    let mut id = vec![0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut id);
    let ts = now_millis()?;
    to_json(&RequestEnvelope {
        v: 1,
        id,
        ts,
        body: RequestBody {
            t: "request".to_string(),
            request_type: request_type.to_string(),
            request_id: request_id.to_string(),
            request_sequence_number,
            command: command.clone(),
        },
    })
}

pub fn decode_application(bytes: &[u8]) -> Result<ApplicationMessage, String> {
    let value: serde_json::Value = from_json(bytes)?;
    let version = value.get("v").and_then(serde_json::Value::as_u64).unwrap_or(0);
    if version != 1 {
        return Err("unsupported note".to_string());
    }
    let send_at = value.get("ts").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let send_at = if send_at < 1_000_000_000_000 { send_at.saturating_mul(1000) } else { send_at };
    let kind = value
        .get("body")
        .and_then(|body| body.get("t"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    match kind {
        "note" | "text" => {
            let text = value
                .get("body")
                .and_then(|body| body.get("text"))
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| "unsupported note".to_string())?
                .to_string();
            Ok(ApplicationMessage::Text { text, send_at })
        }
        "acknowledgement" => {
            let body = value.get("body").ok_or_else(|| "unsupported note".to_string())?;
            let acknowledged_from = body
                .get("acknowledged_from")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| "unsupported note".to_string())?;
            let acknowledged_until = body
                .get("acknowledged_until")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| "unsupported note".to_string())?;
            let status = body
                .get("status")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| "unsupported note".to_string())?
                .to_string();
            Ok(ApplicationMessage::Acknowledgement {
                acknowledged_from,
                acknowledged_until,
                status,
                send_at,
            })
        }
        "request" => {
            let body = value.get("body").ok_or_else(|| "unsupported note".to_string())?;
            let request_type = body
                .get("requestType")
                .or_else(|| body.get("request_type"))
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| "unsupported note".to_string())?
                .to_string();
            let request_id = body
                .get("requestId")
                .or_else(|| body.get("request_id"))
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| "unsupported note".to_string())?
                .to_string();
            let request_sequence_number = body
                .get("requestSequenceNumber")
                .or_else(|| body.get("request_sequence_number"))
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| "unsupported note".to_string())?;
            let command = body
                .get("command")
                .cloned()
                .ok_or_else(|| "unsupported note".to_string())?;
            Ok(ApplicationMessage::Request {
                request_type,
                request_id,
                request_sequence_number,
                command,
                send_at,
            })
        }
        _ => Err("unsupported note".to_string()),
    }
}

fn now_millis() -> Result<u64, String> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| err.to_string())?
        .as_millis();
    u64::try_from(millis).map_err(|err| err.to_string())
}

pub fn to_json<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|err| err.to_string())
}

pub fn from_json<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|err| err.to_string())
}

#[cfg(feature = "net")]
pub async fn write_frame<W>(write: &mut W, frame: &Frame) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let body = to_json(frame).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    if body.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let len = u32::try_from(body.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame too large"))?
        .to_be_bytes();
    write.write_all(&len).await?;
    write.write_all(&body).await?;
    write.flush().await?;
    Ok(())
}

#[cfg(feature = "net")]
pub async fn read_frame<R>(read: &mut R) -> io::Result<Frame>
where
    R: AsyncRead + Unpin,
{
    let mut len_buf = [0u8; 4];
    read.read_exact(&mut len_buf).await?;
    let len = usize::try_from(u32::from_be_bytes(len_buf)).unwrap_or(usize::MAX);
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut body = vec![0u8; len];
    read.read_exact(&mut body).await?;
    from_json(&body).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

pub fn frame_from_slice(bytes: &[u8]) -> Result<Frame, String> {
    from_json(bytes)
}

pub fn frame_to_vec(frame: &Frame) -> Result<Vec<u8>, String> {
    to_json(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_roundtrip() {
        let bytes = encode_note("hello").unwrap();
        assert_eq!(decode_note(&bytes).unwrap(), "hello");
        match decode_application(&bytes).unwrap() {
            ApplicationMessage::Text { text, .. } => assert_eq!(text, "hello"),
            ApplicationMessage::Acknowledgement { .. } | ApplicationMessage::Request { .. } => {
                panic!("expected text")
            }
        }
        let json = serde_json::to_value(decode_application(&bytes).unwrap()).unwrap();
        assert_eq!(json["type"], "text");
        assert!(json.get("sendAt").and_then(serde_json::Value::as_u64).unwrap_or(0) > 0);
        assert!(json.get("send_at").is_none());
    }

    #[test]
    fn acknowledgement_roundtrip() {
        let bytes = encode_acknowledgement(1, 4, "processed").unwrap();
        match decode_application(&bytes).unwrap() {
            ApplicationMessage::Acknowledgement {
                acknowledged_from,
                acknowledged_until,
                status,
                ..
            } => {
                assert_eq!(acknowledged_from, 1);
                assert_eq!(acknowledged_until, 4);
                assert_eq!(status, "processed");
            }
            ApplicationMessage::Text { .. } | ApplicationMessage::Request { .. } => {
                panic!("expected acknowledgement")
            }
        }
    }

    #[test]
    fn acknowledgement_accepts_read() {
        let bytes = encode_acknowledgement(1, 4, "read").unwrap();
        match decode_application(&bytes).unwrap() {
            ApplicationMessage::Acknowledgement { status, .. } => {
                assert_eq!(status, "read");
            }
            ApplicationMessage::Text { .. } | ApplicationMessage::Request { .. } => {
                panic!("expected acknowledgement")
            }
        }
    }

    #[test]
    fn request_roundtrip() {
        let command = serde_json::json!({ "t": "appt.request", "reason": "checkup", "kind": "checkup" });
        let bytes = encode_request("appointment", "11111111-1111-1111-1111-111111111111", 0, &command).unwrap();
        match decode_application(&bytes).unwrap() {
            ApplicationMessage::Request {
                request_type,
                request_id,
                request_sequence_number,
                command: decoded,
                ..
            } => {
                assert_eq!(request_type, "appointment");
                assert_eq!(request_id, "11111111-1111-1111-1111-111111111111");
                assert_eq!(request_sequence_number, 0);
                assert_eq!(decoded["t"], "appt.request");
            }
            _ => panic!("expected request"),
        }
    }

    #[test]
    fn frame_roundtrip() {
        let frame = Frame::Message {
            group: vec![1u8; 16],
            epoch: 1,
            user_id: vec![2u8; 16],
            device_id: vec![3u8; 16],
            user_signature: vec![4u8; 64],
            device_signature: vec![5u8; 64],
            msg: vec![9, 8, 7],
        };
        let bytes = frame_to_vec(&frame).unwrap();
        assert_eq!(frame_from_slice(&bytes).unwrap(), frame);
    }
}
