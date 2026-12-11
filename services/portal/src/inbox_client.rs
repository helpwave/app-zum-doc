use std::env;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::StreamExt;
use serde::Deserialize;

#[derive(Clone)]
pub struct InboxClient {
    http: reqwest::Client,
    base: String,
}

#[derive(Debug)]
pub struct SealedMessage {
    pub id: i64,
    pub cipher: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InboxMessageBody {
    id: i64,
    message_cipher: String,
}

#[derive(Deserialize)]
struct MessagePageBody {
    messages: Vec<InboxMessageBody>,
}

impl InboxClient {
    pub fn from_env() -> Self {
        let base = env::var("INBOX_URL").unwrap_or_else(|_| "http://127.0.0.1:7404".to_string());
        Self {
            http: reqwest::Client::new(),
            base: base.trim_end_matches('/').to_string(),
        }
    }

    pub async fn messages(&self, inbox: &str, from_id: i64) -> Result<Vec<SealedMessage>, String> {
        let url = format!("{}/v1/inboxes/{inbox}/messages?fromId={from_id}&pageSize=25", self.base);
        let response = self.http.get(url).send().await.map_err(|err| err.to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("inbox returned {status}"));
        }
        let page: MessagePageBody = response.json().await.map_err(|err| err.to_string())?;
        page.messages.into_iter().map(sealed).collect()
    }

    pub async fn mark_read(&self, inbox: &str, id: i64) -> Result<(), String> {
        let url = format!("{}/v1/inboxes/{inbox}/read", self.base);
        let response = self
            .http
            .post(url)
            .json(&serde_json::json!({ "id": id }))
            .send()
            .await
            .map_err(|err| err.to_string())?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(format!("inbox returned {status}"))
        }
    }

    pub async fn subscribe(&self, inbox: &str, from_id: i64) -> Result<InboxSubscription, String> {
        let url = format!("{}/v1/inboxes/{inbox}/subscribe?fromId={from_id}", self.base);
        let response = self.http.get(url).send().await.map_err(|err| err.to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("inbox returned {status}"));
        }
        Ok(InboxSubscription {
            buffer: String::new(),
            stream: response.bytes_stream().boxed(),
        })
    }
}

pub struct InboxSubscription {
    buffer: String,
    stream: futures_util::stream::BoxStream<'static, Result<bytes::Bytes, reqwest::Error>>,
}

impl InboxSubscription {
    pub async fn next_message(&mut self) -> Result<Option<SealedMessage>, String> {
        loop {
            if let Some(message) = take_event(&mut self.buffer)? {
                return Ok(Some(message));
            }
            match self.stream.next().await {
                Some(Ok(chunk)) => self.buffer.push_str(&String::from_utf8_lossy(&chunk)),
                Some(Err(err)) => return Err(err.to_string()),
                None => return Ok(None),
            }
        }
    }
}

fn take_event(buffer: &mut String) -> Result<Option<SealedMessage>, String> {
    while let Some(index) = buffer.find('\n') {
        let line = buffer[..index].trim_end_matches('\r').to_string();
        buffer.drain(..=index);
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let body: InboxMessageBody = serde_json::from_str(data.trim()).map_err(|err| err.to_string())?;
        return sealed(body).map(Some);
    }
    Ok(None)
}

fn sealed(body: InboxMessageBody) -> Result<SealedMessage, String> {
    let cipher = STANDARD.decode(body.message_cipher.trim()).map_err(|_| "message cipher must be base64".to_string())?;
    Ok(SealedMessage { id: body.id, cipher })
}
