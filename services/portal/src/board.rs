use std::sync::Arc;

use serde::Serialize;
use tokio::sync::{mpsc, Mutex};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxMessage {
    pub id: String,
    pub text: String,
    pub at: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub group: String,
    pub text: String,
    pub direction: String,
    pub at: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub inbox_count: usize,
    pub new_chats: u64,
}

#[derive(Clone, Default)]
pub struct Board {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
struct Inner {
    inbox: Vec<InboxMessage>,
    chats: Vec<ChatMessage>,
    new_chats: u64,
    next_id: u64,
    listeners: Vec<mpsc::UnboundedSender<String>>,
}

impl Board {
    pub async fn summary(&self) -> Summary {
        let inner = self.inner.lock().await;
        Summary {
            inbox_count: inner.inbox.len(),
            new_chats: inner.new_chats,
        }
    }

    pub async fn inbox(&self) -> Vec<InboxMessage> {
        self.inner.lock().await.inbox.clone()
    }

    pub async fn chats(&self) -> Vec<ChatMessage> {
        self.inner.lock().await.chats.clone()
    }

    pub async fn add_inbox(&self, id: String, text: String, at: u64) {
        let mut inner = self.inner.lock().await;
        inner.inbox.push(InboxMessage { id, text, at });
        let line = event_line(
            "inbox",
            &inner.inbox.last().cloned(),
            None,
            inner.inbox.len(),
            inner.new_chats,
        );
        inner.publish(line);
    }

    pub async fn add_chat(&self, group: &[u8], direction: &str, text: &str) {
        let mut inner = self.inner.lock().await;
        inner.next_id += 1;
        let id = inner.next_id.to_string();
        if direction == "incoming" {
            inner.new_chats += 1;
        }
        inner.chats.push(ChatMessage {
            id,
            group: hex(group),
            text: text.to_string(),
            direction: direction.to_string(),
            at: unix_now(),
        });
        let line = event_line(
            "chat",
            &None,
            inner.chats.last().cloned(),
            inner.inbox.len(),
            inner.new_chats,
        );
        inner.publish(line);
    }

    pub async fn mark_chats_seen(&self) -> Summary {
        let mut inner = self.inner.lock().await;
        inner.new_chats = 0;
        let summary = Summary {
            inbox_count: inner.inbox.len(),
            new_chats: 0,
        };
        let line = seen_line(summary.inbox_count, summary.new_chats);
        inner.publish(line);
        summary
    }

    pub async fn subscribe(&self) -> (String, mpsc::UnboundedReceiver<String>) {
        let mut inner = self.inner.lock().await;
        let snapshot = snapshot_line(&inner.inbox, &inner.chats, inner.inbox.len(), inner.new_chats);
        let (sender, receiver) = mpsc::unbounded_channel();
        inner.listeners.push(sender);
        (snapshot, receiver)
    }
}

impl Inner {
    fn publish(&mut self, line: String) {
        self.listeners.retain(|listener| listener.send(line.clone()).is_ok());
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotLine<'a> {
    t: &'a str,
    inbox: &'a [InboxMessage],
    chats: &'a [ChatMessage],
    inbox_count: usize,
    new_chats: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InboxLine {
    t: &'static str,
    message: InboxMessage,
    inbox_count: usize,
    new_chats: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChatLine {
    t: &'static str,
    message: ChatMessage,
    inbox_count: usize,
    new_chats: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SeenLine {
    t: &'static str,
    inbox_count: usize,
    new_chats: u64,
}

fn snapshot_line(inbox: &[InboxMessage], chats: &[ChatMessage], inbox_count: usize, new_chats: u64) -> String {
    serde_json::to_string(&SnapshotLine {
        t: "snapshot",
        inbox,
        chats,
        inbox_count,
        new_chats,
    })
    .unwrap_or_else(|_| "{}".to_string())
}

fn event_line(
    kind: &str,
    inbox: &Option<InboxMessage>,
    chat: Option<ChatMessage>,
    inbox_count: usize,
    new_chats: u64,
) -> String {
    if kind == "inbox" {
        let Some(message) = inbox.clone() else {
            return "{}".to_string();
        };
        return serde_json::to_string(&InboxLine {
            t: "inbox",
            message,
            inbox_count,
            new_chats,
        })
        .unwrap_or_else(|_| "{}".to_string());
    }
    let Some(message) = chat else {
        return "{}".to_string();
    };
    serde_json::to_string(&ChatLine {
        t: "chat",
        message,
        inbox_count,
        new_chats,
    })
    .unwrap_or_else(|_| "{}".to_string())
}

fn seen_line(inbox_count: usize, new_chats: u64) -> String {
    serde_json::to_string(&SeenLine {
        t: "seen",
        inbox_count,
        new_chats,
    })
    .unwrap_or_else(|_| "{}".to_string())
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

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}
