use std::time::{Duration, Instant};

use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
use serde_json::{json, Value};

use crate::schema::{
    acknowledgement_messages, group_acknowledgements, group_members, member_acknowledgements, messages_metadata,
    outgoing_messages, portal_runtime, request_messages, text_messages,
};

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const CONNECT_WAIT: Duration = Duration::from_secs(60);
const RUNTIME_ID: &str = "default";
const LAST_MESSAGES: i64 = 50;

type DbPool = Pool<ConnectionManager<PgConnection>>;

#[derive(Clone)]
pub struct MessageStore {
    pool: DbPool,
}

#[derive(Clone, Debug)]
pub struct MetadataRow {
    pub group_id: String,
    pub sequence_number: i64,
    pub epoch: i64,
    pub server_received_at: i64,
    pub received_at: i64,
    pub send_at: i64,
    pub sender_id: String,
    pub message_type: String,
}

#[derive(Clone, Debug)]
pub struct OutgoingRow {
    pub id: String,
    pub group_id: String,
    pub message_type: String,
    pub payload: String,
    pub cipher: String,
    pub created_at: i64,
    pub state: String,
}

#[derive(Clone, Debug)]
pub struct ChatRow {
    pub metadata: MetadataRow,
    pub text: Option<String>,
    pub request_id: Option<String>,
    pub request_type: Option<String>,
    pub command: Option<Value>,
}

#[derive(Queryable, Selectable, Insertable, AsChangeset)]
#[diesel(table_name = messages_metadata, check_for_backend(diesel::pg::Pg))]
struct MetadataDb {
    group_id: String,
    sequence_number: i64,
    epoch: i64,
    server_received_at: i64,
    received_at: i64,
    send_at: i64,
    sender_id: String,
    #[diesel(column_name = type_)]
    message_type: String,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = text_messages, check_for_backend(diesel::pg::Pg))]
struct TextDb {
    group_id: String,
    sequence_number: i64,
    text: String,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = acknowledgement_messages, check_for_backend(diesel::pg::Pg))]
struct AckDb {
    group_id: String,
    sequence_number: i64,
    acknowledged_from: i64,
    acknowledged_until: i64,
    user_id: String,
    status: String,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = outgoing_messages, check_for_backend(diesel::pg::Pg))]
struct OutgoingDb {
    id: String,
    group_id: String,
    #[diesel(column_name = type_)]
    message_type: String,
    payload: String,
    cipher: String,
    created_at: i64,
    state: String,
}

#[derive(Insertable)]
#[diesel(table_name = group_members)]
struct MemberDb {
    group_id: String,
    epoch: i64,
    user_id: String,
}

#[derive(Queryable, Selectable, Insertable, AsChangeset)]
#[diesel(table_name = member_acknowledgements, check_for_backend(diesel::pg::Pg))]
struct MemberAckDb {
    group_id: String,
    epoch: i64,
    member_id: String,
    status: String,
    acknowledged_from: i64,
    acknowledged_until: i64,
}

#[derive(Queryable, Selectable, Insertable, AsChangeset)]
#[diesel(table_name = group_acknowledgements, check_for_backend(diesel::pg::Pg))]
struct GroupAckDb {
    group_id: String,
    epoch: i64,
    status: String,
    acknowledged_from: i64,
    acknowledged_until: i64,
}

impl MessageStore {
    pub fn connect(database_url: &str) -> Result<Self, String> {
        let manager = ConnectionManager::<PgConnection>::new(database_url);
        let pool = Pool::builder()
            .max_size(8)
            .connection_timeout(Duration::from_secs(5))
            .build(manager)
            .map_err(db_err)?;
        wait_for_connection(&pool)?;
        let mut connection = pool.get().map_err(db_err)?;
        connection.run_pending_migrations(MIGRATIONS).map_err(db_err)?;
        Ok(Self { pool })
    }

    pub fn relay_cursor(&self) -> Result<i64, String> {
        let mut connection = self.connection()?;
        let cursor = portal_runtime::table
            .find(RUNTIME_ID)
            .select(portal_runtime::relay_cursor)
            .first::<i64>(&mut connection)
            .optional()
            .map_err(db_err)?;
        Ok(cursor.unwrap_or(0))
    }

    pub fn save_relay_cursor(&self, cursor: i64) -> Result<(), String> {
        let mut connection = self.connection()?;
        diesel::insert_into(portal_runtime::table)
            .values((
                portal_runtime::id.eq(RUNTIME_ID),
                portal_runtime::relay_cursor.eq(cursor),
            ))
            .on_conflict(portal_runtime::id)
            .do_update()
            .set(portal_runtime::relay_cursor.eq(cursor))
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn remember_members(&self, group_id: &str, epoch: i64, members: &[String]) -> Result<(), String> {
        let mut connection = self.connection()?;
        for user_id in members {
            diesel::insert_into(group_members::table)
                .values(MemberDb {
                    group_id: group_id.to_string(),
                    epoch,
                    user_id: user_id.clone(),
                })
                .on_conflict_do_nothing()
                .execute(&mut connection)
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub fn insert_pending(&self, row: &OutgoingRow) -> Result<(), String> {
        let mut connection = self.connection()?;
        diesel::insert_into(outgoing_messages::table)
            .values(OutgoingDb {
                id: row.id.clone(),
                group_id: row.group_id.clone(),
                message_type: row.message_type.clone(),
                payload: row.payload.clone(),
                cipher: row.cipher.clone(),
                created_at: row.created_at,
                state: row.state.clone(),
            })
            .on_conflict_do_nothing()
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn pending(&self) -> Result<Vec<OutgoingRow>, String> {
        let mut connection = self.connection()?;
        let rows = outgoing_messages::table
            .order(outgoing_messages::created_at.asc())
            .select(OutgoingDb::as_select())
            .load::<OutgoingDb>(&mut connection)
            .map_err(db_err)?;
        Ok(rows.into_iter().map(outgoing_from).collect())
    }

    pub fn pending_for_group(&self, group_id: &str) -> Result<Vec<OutgoingRow>, String> {
        let mut connection = self.connection()?;
        let rows = outgoing_messages::table
            .filter(outgoing_messages::group_id.eq(group_id))
            .order(outgoing_messages::created_at.asc())
            .select(OutgoingDb::as_select())
            .load::<OutgoingDb>(&mut connection)
            .map_err(db_err)?;
        Ok(rows.into_iter().map(outgoing_from).collect())
    }

    pub fn delete_pending(&self, id: &str) -> Result<(), String> {
        let mut connection = self.connection()?;
        diesel::delete(outgoing_messages::table.find(id))
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn save_failed(&self, metadata: &MetadataRow) -> Result<(), String> {
        let mut connection = self.connection()?;
        insert_metadata(&mut connection, metadata).map(|_| ()).map_err(db_err)
    }

    pub fn save_metadata(&self, metadata: &MetadataRow) -> Result<(), String> {
        self.save_failed(metadata)
    }

    pub fn save_text(
        &self,
        metadata: &MetadataRow,
        text: &str,
    ) -> Result<(), String> {
        let mut connection = self.connection()?;
        connection
            .transaction::<(), diesel::result::Error, _>(|connection| {
                insert_metadata(connection, metadata)?;
                diesel::insert_into(text_messages::table)
                    .values(TextDb {
                        group_id: metadata.group_id.clone(),
                        sequence_number: metadata.sequence_number,
                        text: text.to_string(),
                    })
                    .on_conflict((text_messages::group_id, text_messages::sequence_number))
                    .do_nothing()
                    .execute(connection)?;
                Ok(())
            })
            .map_err(db_err)
    }

    pub fn save_acknowledgement(
        &self,
        metadata: &MetadataRow,
        acknowledged_from: i64,
        acknowledged_until: i64,
        user_id: &str,
        status: &str,
    ) -> Result<(), String> {
        let mut connection = self.connection()?;
        connection
            .transaction::<(), diesel::result::Error, _>(|connection| {
                insert_metadata(connection, metadata)?;
                diesel::insert_into(acknowledgement_messages::table)
                    .values(AckDb {
                        group_id: metadata.group_id.clone(),
                        sequence_number: metadata.sequence_number,
                        acknowledged_from,
                        acknowledged_until,
                        user_id: user_id.to_string(),
                        status: status.to_string(),
                    })
                    .on_conflict((
                        acknowledgement_messages::group_id,
                        acknowledgement_messages::sequence_number,
                    ))
                    .do_nothing()
                    .execute(connection)?;
                Ok(())
            })
            .map_err(db_err)?;
        if self.range_has_content(&metadata.group_id, acknowledged_from, acknowledged_until)? {
            self.refresh_member_cache(
                &metadata.group_id,
                metadata.epoch,
                user_id,
                status,
                acknowledged_from,
                acknowledged_until,
            )?;
            self.refresh_group_cache(&metadata.group_id, metadata.epoch)?;
        }
        Ok(())
    }

    pub fn next_sequence(&self, group_id: &str) -> Result<i64, String> {
        let mut connection = self.connection()?;
        let current = messages_metadata::table
            .filter(messages_metadata::group_id.eq(group_id))
            .select(diesel::dsl::max(messages_metadata::sequence_number))
            .first::<Option<i64>>(&mut connection)
            .map_err(db_err)?
            .unwrap_or(0);
        Ok(current + 1)
    }

    pub fn last_messages(&self, group_id: &str) -> Result<Vec<ChatRow>, String> {
        let mut connection = self.connection()?;
        let rows = messages_metadata::table
            .filter(messages_metadata::group_id.eq(group_id))
            .filter(messages_metadata::type_.ne("acknowledgement"))
            .order(messages_metadata::received_at.desc())
            .limit(LAST_MESSAGES)
            .select(MetadataDb::as_select())
            .load::<MetadataDb>(&mut connection)
            .map_err(db_err)?;
        let mut chats = Vec::new();
        for row in rows.into_iter().rev() {
            let text = text_messages::table
                .find((group_id, row.sequence_number))
                .select(text_messages::text)
                .first::<String>(&mut connection)
                .optional()
                .map_err(db_err)?;
            let request = request_messages::table
                .find((group_id, row.sequence_number))
                .select((
                    request_messages::request_id,
                    request_messages::request_type,
                    request_messages::command,
                ))
                .first::<(String, String, Value)>(&mut connection)
                .optional()
                .map_err(db_err)?;
            chats.push(ChatRow {
                metadata: metadata_from(row),
                text: text.or_else(|| request.as_ref().and_then(|(_, _, command)| {
                    command.get("t").and_then(Value::as_str).map(str::to_string)
                })),
                request_id: request.as_ref().map(|(request_id, _, _)| request_id.clone()),
                request_type: request.as_ref().map(|(_, request_type, _)| request_type.clone()),
                command: request.map(|(_, _, command)| command),
            });
        }
        Ok(chats)
    }

    pub fn unacked_range(&self, group_id: &str, local_user: &str) -> Result<Option<(i64, i64, String)>, String> {
        let mut connection = self.connection()?;
        let last_until = acknowledgement_messages::table
            .filter(acknowledgement_messages::group_id.eq(group_id))
            .filter(acknowledgement_messages::user_id.eq(local_user))
            .select(diesel::dsl::max(acknowledgement_messages::acknowledged_until))
            .first::<Option<i64>>(&mut connection)
            .map_err(db_err)?
            .unwrap_or(0);
        let rows = messages_metadata::table
            .filter(messages_metadata::group_id.eq(group_id))
            .filter(messages_metadata::sequence_number.gt(last_until))
            .order(messages_metadata::sequence_number.asc())
            .select(MetadataDb::as_select())
            .load::<MetadataDb>(&mut connection)
            .map_err(db_err)?;
        if rows.is_empty() {
            return Ok(None);
        }
        let has_content = rows.iter().any(|row| row.message_type != "acknowledgement");
        if !has_content {
            return Ok(None);
        }
        let mut status = "processed".to_string();
        for row in &rows {
            if row.message_type == "acknowledgement" {
                continue;
            }
            let stored = text_messages::table
                .find((group_id, row.sequence_number))
                .select(text_messages::text)
                .first::<String>(&mut connection)
                .optional()
                .map_err(db_err)?;
            let request = request_messages::table
                .find((group_id, row.sequence_number))
                .select(request_messages::request_id)
                .first::<String>(&mut connection)
                .optional()
                .map_err(db_err)?;
            if stored.is_none() && request.is_none() {
                status = "received-failed".to_string();
                break;
            }
        }
        let from = rows.first().map(|row| row.sequence_number).unwrap_or(0);
        let until = rows.last().map(|row| row.sequence_number).unwrap_or(0);
        Ok(Some((from, until, status)))
    }

    pub fn mark_readable_read(&self, group_id: &str, local_user: &str) -> Result<(), String> {
        let mut connection = self.connection()?;
        let rows = messages_metadata::table
            .filter(messages_metadata::group_id.eq(group_id))
            .filter(messages_metadata::sender_id.ne(local_user))
            .filter(messages_metadata::type_.eq_any(["text", "file", "image"]))
            .order(messages_metadata::sequence_number.asc())
            .select(MetadataDb::as_select())
            .load::<MetadataDb>(&mut connection)
            .map_err(db_err)?;
        let acks = member_acknowledgements::table
            .filter(member_acknowledgements::group_id.eq(group_id))
            .filter(member_acknowledgements::member_id.eq(local_user))
            .select(MemberAckDb::as_select())
            .load::<MemberAckDb>(&mut connection)
            .map_err(db_err)?;
        let mut unread = Vec::new();
        for row in rows {
            let stored = text_messages::table
                .find((group_id, row.sequence_number))
                .select(text_messages::text)
                .first::<String>(&mut connection)
                .optional()
                .map_err(db_err)?;
            if stored.is_none() {
                continue;
            }
            let covered = acks.iter().any(|ack| {
                ack.epoch == row.epoch
                    && ack.status == "read"
                    && row.sequence_number >= ack.acknowledged_from
                    && row.sequence_number <= ack.acknowledged_until
            });
            if !covered {
                unread.push(row);
            }
        }
        let Some(first) = unread.first() else {
            return Ok(());
        };
        let last = unread.last().unwrap_or(first);
        drop(connection);
        self.refresh_member_cache(
            group_id,
            last.epoch,
            local_user,
            "read",
            first.sequence_number,
            last.sequence_number,
        )?;
        self.refresh_group_cache(group_id, last.epoch)
    }

    pub fn group_status(&self, group_id: &str, epoch: i64, sequence_number: i64) -> Result<Option<String>, String> {
        let mut connection = self.connection()?;
        let row = group_acknowledgements::table
            .find((group_id, epoch))
            .select(GroupAckDb::as_select())
            .first::<GroupAckDb>(&mut connection)
            .optional()
            .map_err(db_err)?;
        Ok(row.and_then(|ack| {
            if sequence_number >= ack.acknowledged_from && sequence_number <= ack.acknowledged_until {
                Some(ack.status)
            } else {
                None
            }
        }))
    }

    fn range_has_content(&self, group_id: &str, from: i64, until: i64) -> Result<bool, String> {
        let mut connection = self.connection()?;
        let count = messages_metadata::table
            .filter(messages_metadata::group_id.eq(group_id))
            .filter(messages_metadata::sequence_number.ge(from))
            .filter(messages_metadata::sequence_number.le(until))
            .filter(messages_metadata::type_.ne("acknowledgement"))
            .count()
            .get_result::<i64>(&mut connection)
            .map_err(db_err)?;
        Ok(count > 0)
    }

    fn refresh_member_cache(
        &self,
        group_id: &str,
        epoch: i64,
        member_id: &str,
        status: &str,
        acknowledged_from: i64,
        acknowledged_until: i64,
    ) -> Result<(), String> {
        let mapped = member_status(status);
        let mut connection = self.connection()?;
        let existing = member_acknowledgements::table
            .find((group_id, epoch, member_id))
            .select(MemberAckDb::as_select())
            .first::<MemberAckDb>(&mut connection)
            .optional()
            .map_err(db_err)?;
        let (from, until, next_status) = match existing {
            Some(current) => (
                current.acknowledged_from.min(acknowledged_from),
                current.acknowledged_until.max(acknowledged_until),
                better_member_status(&current.status, mapped),
            ),
            None => (acknowledged_from, acknowledged_until, mapped.to_string()),
        };
        diesel::insert_into(member_acknowledgements::table)
            .values(MemberAckDb {
                group_id: group_id.to_string(),
                epoch,
                member_id: member_id.to_string(),
                status: next_status.clone(),
                acknowledged_from: from,
                acknowledged_until: until,
            })
            .on_conflict((
                member_acknowledgements::group_id,
                member_acknowledgements::epoch,
                member_acknowledgements::member_id,
            ))
            .do_update()
            .set((
                member_acknowledgements::status.eq(next_status),
                member_acknowledgements::acknowledged_from.eq(from),
                member_acknowledgements::acknowledged_until.eq(until),
            ))
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    fn refresh_group_cache(&self, group_id: &str, epoch: i64) -> Result<(), String> {
        let mut connection = self.connection()?;
        let members = group_members::table
            .filter(group_members::group_id.eq(group_id))
            .filter(group_members::epoch.eq(epoch))
            .select(group_members::user_id)
            .load::<String>(&mut connection)
            .map_err(db_err)?;
        let acks = member_acknowledgements::table
            .filter(member_acknowledgements::group_id.eq(group_id))
            .filter(member_acknowledgements::epoch.eq(epoch))
            .select(MemberAckDb::as_select())
            .load::<MemberAckDb>(&mut connection)
            .map_err(db_err)?;
        let mut lowest = "read";
        let mut from = i64::MAX;
        let mut until = i64::MIN;
        let expected = if members.is_empty() {
            acks.iter().map(|ack| ack.member_id.clone()).collect::<Vec<_>>()
        } else {
            members
        };
        if expected.is_empty() {
            return Ok(());
        }
        for member in &expected {
            let Some(ack) = acks.iter().find(|item| item.member_id == *member) else {
                lowest = "not-received";
                from = 0;
                until = 0;
                break;
            };
            lowest = lowest_group_status(lowest, group_status_of(&ack.status));
            from = from.min(ack.acknowledged_from);
            until = if until == i64::MIN {
                ack.acknowledged_until
            } else {
                until.min(ack.acknowledged_until)
            };
        }
        if from == i64::MAX {
            from = 0;
        }
        if until == i64::MIN {
            until = 0;
        }
        diesel::insert_into(group_acknowledgements::table)
            .values(GroupAckDb {
                group_id: group_id.to_string(),
                epoch,
                status: lowest.to_string(),
                acknowledged_from: from,
                acknowledged_until: until,
            })
            .on_conflict((group_acknowledgements::group_id, group_acknowledgements::epoch))
            .do_update()
            .set((
                group_acknowledgements::status.eq(lowest),
                group_acknowledgements::acknowledged_from.eq(from),
                group_acknowledgements::acknowledged_until.eq(until),
            ))
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    fn connection(&self) -> Result<PooledConnection<ConnectionManager<PgConnection>>, String> {
        self.pool.get().map_err(db_err)
    }
}

pub fn chat_json(row: &ChatRow, local_user: &str, status: &str) -> Value {
    let direction = if row.metadata.sender_id == local_user { "outgoing" } else { "incoming" };
    let time = json!({ "$date": millis_rfc3339(row.metadata.send_at.max(row.metadata.received_at)) });
    if let (Some(request_id), Some(command)) = (&row.request_id, &row.command) {
        return json!({
            "id": format!("{}-{}", row.metadata.group_id, row.metadata.sequence_number),
            "type": "card",
            "kind": row.request_type.clone().unwrap_or_else(|| "appointment".to_string()),
            "direction": direction,
            "status": status,
            "title": "",
            "subtitle": "",
            "primary": "",
            "detail": "",
            "requestId": request_id,
            "command": command,
            "time": time,
        });
    }
    json!({
        "id": format!("{}-{}", row.metadata.group_id, row.metadata.sequence_number),
        "type": "text",
        "direction": direction,
        "status": status,
        "body": row.text.clone().unwrap_or_default(),
        "time": time,
    })
}

pub fn pending_json(row: &OutgoingRow) -> Value {
    let time = json!({ "$date": millis_rfc3339(row.created_at) });
    if row.message_type == "request" {
        if let Ok(payload) = serde_json::from_str::<Value>(&row.payload) {
            if let (Some(request_id), Some(command)) = (
                payload.get("requestId").and_then(Value::as_str),
                payload.get("command"),
            ) {
                return json!({
                    "id": row.id,
                    "type": "card",
                    "kind": payload.get("requestType").and_then(Value::as_str).unwrap_or("appointment"),
                    "direction": "outgoing",
                    "status": "sending",
                    "title": "",
                    "subtitle": "",
                    "primary": "",
                    "detail": "",
                    "requestId": request_id,
                    "command": command,
                    "time": time,
                });
            }
        }
    }
    json!({
        "id": row.id,
        "type": "text",
        "direction": "outgoing",
        "status": "sending",
        "body": row.payload,
        "time": time,
    })
}

fn insert_metadata(connection: &mut PgConnection, metadata: &MetadataRow) -> QueryResult<usize> {
    diesel::insert_into(messages_metadata::table)
        .values(MetadataDb {
            group_id: metadata.group_id.clone(),
            sequence_number: metadata.sequence_number,
            epoch: metadata.epoch,
            server_received_at: metadata.server_received_at,
            received_at: metadata.received_at,
            send_at: metadata.send_at,
            sender_id: metadata.sender_id.clone(),
            message_type: metadata.message_type.clone(),
        })
        .on_conflict((messages_metadata::group_id, messages_metadata::sequence_number))
        .do_nothing()
        .execute(connection)
}

fn metadata_from(row: MetadataDb) -> MetadataRow {
    MetadataRow {
        group_id: row.group_id,
        sequence_number: row.sequence_number,
        epoch: row.epoch,
        server_received_at: row.server_received_at,
        received_at: row.received_at,
        send_at: row.send_at,
        sender_id: row.sender_id,
        message_type: row.message_type,
    }
}

fn outgoing_from(row: OutgoingDb) -> OutgoingRow {
    OutgoingRow {
        id: row.id,
        group_id: row.group_id,
        message_type: row.message_type,
        payload: row.payload,
        cipher: row.cipher,
        created_at: row.created_at,
        state: row.state,
    }
}

fn member_status(status: &str) -> &'static str {
    match status {
        "received-failed" => "receiving-failed",
        "processing-failed" => "processing-failed",
        "received" => "received",
        "read" => "read",
        _ => "processed",
    }
}

fn better_member_status(current: &str, next: &str) -> String {
    if member_rank(next) >= member_rank(current) {
        next.to_string()
    } else {
        current.to_string()
    }
}

fn member_rank(status: &str) -> i32 {
    match status {
        "receiving-failed" => 1,
        "received" => 2,
        "processing-failed" => 3,
        "processed" => 4,
        "read" => 5,
        _ => 0,
    }
}

fn group_status_of(status: &str) -> &'static str {
    match status {
        "read" => "read",
        "processed" => "processed",
        "received" | "processing-failed" => "received",
        _ => "not-received",
    }
}

fn lowest_group_status(left: &'static str, right: &'static str) -> &'static str {
    if group_rank(right) < group_rank(left) {
        right
    } else {
        left
    }
}

fn group_rank(status: &str) -> i32 {
    match status {
        "read" => 3,
        "processed" => 2,
        "received" => 1,
        _ => 0,
    }
}

fn millis_rfc3339(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis)
        .unwrap_or_else(chrono::Utc::now)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn wait_for_connection(pool: &DbPool) -> Result<(), String> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match pool.get() {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn db_err(error: impl std::fmt::Display) -> String {
    eprintln!("portal messages: {error}");
    "portal is unavailable".to_string()
}
