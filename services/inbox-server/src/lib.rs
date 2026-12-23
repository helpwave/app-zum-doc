mod db;
mod schema;

use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use schema::inbox_messages;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{broadcast, Mutex};

use db::DbPool;

pub const INBOX_MESSAGE_VERSION: u32 = 1;
pub const INBOX_ENCRYPTION_ALGORITHM: &str = "HPKE-X25519-HKDF-SHA256-AES256GCM";

const DEFAULT_PAGE_SIZE: i64 = 25;
const MAX_PAGE_SIZE: i64 = 100;
const MAX_CIPHER_BYTES: usize = 131_072;

#[derive(Clone)]
pub struct Inbox {
    pool: DbPool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxEncryption {
    pub algorithm: String,
    pub key_id: String,
    pub encapsulated_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxEncryptedMessage {
    pub version: u32,
    pub encryption: InboxEncryption,
    pub cipher_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxMessage {
    pub id: i64,
    pub inbox: String,
    pub message: InboxEncryptedMessage,
    pub server_receive_date: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessagePage {
    pub messages: Vec<InboxMessage>,
    pub page_size: i64,
}

#[derive(Debug)]
pub enum InboxError {
    Invalid(String),
    Unavailable(String),
}

impl std::fmt::Display for InboxError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) | Self::Unavailable(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for InboxError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    pub from_id: Option<i64>,
    pub page_size: i64,
}

impl PageRequest {
    pub fn parse(from_id: Option<i64>, page_size: Option<i64>) -> Result<Self, String> {
        let page_size = page_size.unwrap_or(DEFAULT_PAGE_SIZE);
        if page_size < 1 || page_size > MAX_PAGE_SIZE {
            return Err(format!("page size must be 1 to {MAX_PAGE_SIZE}"));
        }
        if let Some(from_id) = from_id {
            if from_id < 0 {
                return Err("from id must be at least 0".to_string());
            }
        }
        Ok(Self { from_id, page_size })
    }
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = inbox_messages, check_for_backend(diesel::pg::Pg))]
struct InboxMessageRow {
    inbox: String,
    id: i64,
    message: Value,
    server_receive_date: DateTime<Utc>,
}

#[derive(Insertable)]
#[diesel(table_name = inbox_messages)]
struct NewInboxMessage {
    inbox: String,
    id: i64,
    message: Value,
    server_receive_date: DateTime<Utc>,
}

impl Inbox {
    pub fn connect(database_url: &str) -> Result<Self, InboxError> {
        Ok(Self {
            pool: db::connect(database_url)?,
        })
    }

    pub fn post(&self, inbox: &str, message: InboxEncryptedMessage) -> Result<InboxMessage, InboxError> {
        let inbox = checked_inbox(inbox).map_err(InboxError::Invalid)?;
        checked_message(&message).map_err(InboxError::Invalid)?;
        let stored = serde_json::to_value(&message).map_err(|_| InboxError::Invalid("inbox message is invalid".to_string()))?;
        let mut connection = self.connection()?;
        let row = connection
            .transaction::<InboxMessageRow, diesel::result::Error, _>(|connection| assign_message(connection, &inbox, stored))
            .map_err(db_err)?;
        message_from_row(row).map_err(InboxError::Unavailable)
    }

    pub fn message(&self, inbox: &str, id: i64) -> Result<Option<InboxMessage>, InboxError> {
        let inbox = checked_inbox(inbox).map_err(InboxError::Invalid)?;
        if id < 1 {
            return Err(InboxError::Invalid("message id must be at least 1".to_string()));
        }
        let mut connection = self.connection()?;
        let row = inbox_messages::table
            .find((inbox, id))
            .select(InboxMessageRow::as_select())
            .first(&mut connection)
            .optional()
            .map_err(db_err)?;
        row.map(message_from_row).transpose().map_err(InboxError::Unavailable)
    }

    pub fn messages(&self, inbox: &str, page: PageRequest) -> Result<MessagePage, InboxError> {
        let inbox = checked_inbox(inbox).map_err(InboxError::Invalid)?;
        let mut connection = self.connection()?;
        let mut query = inbox_messages::table
            .filter(inbox_messages::inbox.eq(inbox))
            .into_boxed();
        if let Some(from_id) = page.from_id {
            query = query.filter(inbox_messages::id.gt(from_id));
        }
        let rows = query
            .order(inbox_messages::id.asc())
            .limit(page.page_size)
            .select(InboxMessageRow::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        Ok(MessagePage {
            messages: rows.into_iter().map(message_from_row).collect::<Result<Vec<_>, _>>().map_err(InboxError::Unavailable)?,
            page_size: page.page_size,
        })
    }

    fn connection(&self) -> Result<diesel::r2d2::PooledConnection<diesel::r2d2::ConnectionManager<diesel::pg::PgConnection>>, InboxError> {
        self.pool.get().map_err(db_err)
    }
}

fn assign_message(
    connection: &mut impl diesel::connection::LoadConnection<Backend = diesel::pg::Pg>,
    inbox: &str,
    message: Value,
) -> Result<InboxMessageRow, diesel::result::Error> {
    #[derive(QueryableByName)]
    struct Assigned {
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        last_id: i64,
    }

    let assigned = diesel::sql_query(
        "INSERT INTO inbox_counters (inbox, last_id) VALUES ($1, 1) \
         ON CONFLICT (inbox) DO UPDATE SET last_id = inbox_counters.last_id + 1 \
         RETURNING last_id",
    )
    .bind::<diesel::sql_types::Text, _>(inbox)
    .get_result::<Assigned>(connection)?;
    let row = NewInboxMessage {
        inbox: inbox.to_string(),
        id: assigned.last_id,
        message,
        server_receive_date: Utc::now(),
    };
    diesel::insert_into(inbox_messages::table)
        .values(&row)
        .returning(InboxMessageRow::as_returning())
        .get_result(connection)
}

fn message_from_row(row: InboxMessageRow) -> Result<InboxMessage, String> {
    let message = serde_json::from_value(row.message).map_err(|_| "inbox message is invalid".to_string())?;
    Ok(InboxMessage {
        id: row.id,
        inbox: row.inbox,
        message,
        server_receive_date: row.server_receive_date,
    })
}

fn checked_message(message: &InboxEncryptedMessage) -> Result<(), String> {
    if message.version != INBOX_MESSAGE_VERSION {
        return Err("inbox message version is invalid".to_string());
    }
    if message.encryption.algorithm != INBOX_ENCRYPTION_ALGORITHM {
        return Err("inbox message algorithm is invalid".to_string());
    }
    if !valid_key_id(&message.encryption.key_id) {
        return Err("inbox message key id is invalid".to_string());
    }
    let encapsulated = STANDARD
        .decode(message.encryption.encapsulated_key.trim())
        .map_err(|_| "inbox message key is invalid".to_string())?;
    if encapsulated.len() != 32 {
        return Err("inbox message key is invalid".to_string());
    }
    let cipher = STANDARD
        .decode(message.cipher_text.trim())
        .map_err(|_| "inbox message ciphertext is invalid".to_string())?;
    if cipher.len() < 16 || cipher.len() > MAX_CIPHER_BYTES {
        return Err("inbox message ciphertext is invalid".to_string());
    }
    Ok(())
}

fn valid_key_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 80
        && bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b'_')
        && bytes[0] != b'-'
        && bytes[0] != b'_'
        && *bytes.last().unwrap_or(&b'-') != b'-'
        && *bytes.last().unwrap_or(&b'_') != b'_'
}

pub fn checked_inbox(value: &str) -> Result<String, String> {
    let inbox = value.trim().to_string();
    let bytes = inbox.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= 80
        && bytes.iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' || *byte == b'_')
        && bytes[0] != b'-'
        && bytes[0] != b'_'
        && *bytes.last().unwrap_or(&b'-') != b'-'
        && *bytes.last().unwrap_or(&b'_') != b'_';
    if valid {
        Ok(inbox)
    } else {
        Err("inbox id is invalid".to_string())
    }
}

fn db_err(error: impl std::fmt::Display) -> InboxError {
    eprintln!("inbox database: {error}");
    InboxError::Unavailable("inbox is unavailable".to_string())
}

#[derive(Clone)]
pub struct LiveInboxes {
    senders: Arc<Mutex<std::collections::HashMap<String, broadcast::Sender<InboxMessage>>>>,
}

impl LiveInboxes {
    pub fn new() -> Self {
        Self {
            senders: Arc::new(Mutex::new(std::collections::HashMap::new())),
        }
    }

    pub async fn publish(&self, message: InboxMessage) {
        let senders = self.senders.lock().await;
        if let Some(sender) = senders.get(&message.inbox) {
            let _ = sender.send(message);
        }
    }

    pub async fn subscribe(&self, inbox: &str) -> broadcast::Receiver<InboxMessage> {
        let mut senders = self.senders.lock().await;
        senders
            .entry(inbox.to_string())
            .or_insert_with(|| broadcast::channel(64).0)
            .subscribe()
    }
}

impl Default for LiveInboxes {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_defaults_to_25() {
        let page = PageRequest::parse(None, None).unwrap();
        assert_eq!(page.page_size, 25);
        assert_eq!(page.from_id, None);
    }

    #[test]
    fn from_id_sets_the_cursor() {
        let page = PageRequest::parse(Some(4), Some(10)).unwrap();
        assert_eq!(page.from_id, Some(4));
        assert_eq!(page.page_size, 10);
    }

    #[test]
    fn messages_keep_incrementing_ids() {
        let Ok(url) = std::env::var("INBOX_TEST_DATABASE_URL") else {
            return;
        };
        let inbox = Inbox::connect(&url).unwrap();
        let name = format!("inbox-{}", std::process::id());
        let first = inbox.post(&name, sample_message("one")).unwrap();
        let second = inbox.post(&name, sample_message("two")).unwrap();
        assert_eq!(second.id, first.id + 1);
        let page = inbox.messages(&name, PageRequest::parse(Some(first.id), Some(25)).unwrap()).unwrap();
        assert_eq!(page.messages.len(), 1);
        assert_eq!(page.messages[0].id, second.id);
        assert_eq!(page.messages[0].message.encryption.key_id, "abc123");
        let stored = inbox.message(&name, first.id).unwrap().unwrap();
        assert_eq!(stored.message.cipher_text, first.message.cipher_text);
    }

    fn sample_message(label: &str) -> InboxEncryptedMessage {
        InboxEncryptedMessage {
            version: 1,
            encryption: InboxEncryption {
                algorithm: INBOX_ENCRYPTION_ALGORITHM.to_string(),
                key_id: "abc123".to_string(),
                encapsulated_key: STANDARD.encode([7u8; 32]),
            },
            cipher_text: STANDARD.encode([label.as_bytes(), &[9u8; 16]].concat()),
        }
    }
}
