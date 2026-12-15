use std::io::Cursor;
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
        msg: Vec<u8>,
    },
    Item {
        #[serde(with = "serde_bytes")]
        group: Vec<u8>,
        #[serde(with = "serde_bytes")]
        msg: Vec<u8>,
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
    let mut buf = Vec::new();
    ciborium::into_writer(&envelope, &mut buf).map_err(|err| err.to_string())?;
    Ok(buf)
}

pub fn decode_note(bytes: &[u8]) -> Result<String, String> {
    let envelope: NoteEnvelope = ciborium::from_reader(bytes).map_err(|err| err.to_string())?;
    if envelope.v != 1 || envelope.body.t != "note" {
        return Err("unsupported note".to_string());
    }
    Ok(envelope.body.text)
}

pub fn to_cbor<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    ciborium::into_writer(value, &mut buf).map_err(|err| err.to_string())?;
    Ok(buf)
}

pub fn from_cbor<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, String> {
    ciborium::from_reader(bytes).map_err(|err| err.to_string())
}

#[cfg(feature = "net")]
pub async fn write_frame<W>(write: &mut W, frame: &Frame) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    let body = to_cbor(frame).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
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
    from_cbor(&body).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

pub fn frame_from_slice(bytes: &[u8]) -> Result<Frame, String> {
    from_cbor(bytes)
}

pub fn frame_to_vec(frame: &Frame) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    ciborium::into_writer(frame, Cursor::new(&mut buf)).map_err(|err| err.to_string())?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_roundtrip() {
        let bytes = encode_note("hello").unwrap();
        assert_eq!(decode_note(&bytes).unwrap(), "hello");
    }

    #[test]
    fn frame_roundtrip() {
        let frame = Frame::Message {
            group: vec![1u8; 16],
            epoch: 1,
            msg: vec![9, 8, 7],
        };
        let bytes = frame_to_vec(&frame).unwrap();
        assert_eq!(frame_from_slice(&bytes).unwrap(), frame);
    }
}
