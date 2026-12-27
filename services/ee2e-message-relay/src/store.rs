use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel::upsert::excluded;
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};

use crate::schema::{relay_groups, relay_members, relay_messages, relay_welcomes};

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const CONNECT_WAIT: Duration = Duration::from_secs(60);

type DbPool = Pool<ConnectionManager<PgConnection>>;

#[derive(Clone)]
pub struct RelayStore {
    pool: DbPool,
}

#[derive(Debug)]
pub struct StoreError {
    message: String,
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for StoreError {}

#[derive(Clone, Debug)]
pub struct StoredMessage {
    pub id: i64,
    pub group_id: Vec<u8>,
    pub epoch: u64,
    pub sender: Vec<u8>,
    pub sequence_number: i64,
    pub server_received_at: i64,
    pub message_cipher: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct StoredWelcome {
    pub device: Vec<u8>,
    pub group_id: Vec<u8>,
    pub epoch: u64,
    pub welcome: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct StoredGroup {
    pub group_id: Vec<u8>,
    pub epoch: u64,
    pub owner: Vec<u8>,
    pub members: Vec<Vec<u8>>,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = relay_groups, check_for_backend(diesel::pg::Pg))]
struct GroupRow {
    group_id: Vec<u8>,
    epoch: i64,
    owner: Vec<u8>,
}

#[derive(Insertable)]
#[diesel(table_name = relay_groups)]
struct NewGroup {
    group_id: Vec<u8>,
    epoch: i64,
    owner: Vec<u8>,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = relay_members, check_for_backend(diesel::pg::Pg))]
struct MemberRow {
    group_id: Vec<u8>,
    member: Vec<u8>,
}

#[derive(Insertable)]
#[diesel(table_name = relay_members)]
struct NewMember {
    group_id: Vec<u8>,
    member: Vec<u8>,
}

#[derive(Insertable)]
#[diesel(table_name = relay_messages)]
struct NewMessage {
    group_id: Vec<u8>,
    epoch: i64,
    sender: Vec<u8>,
    message_cipher: Vec<u8>,
    server_receive_date: DateTime<Utc>,
    sequence_number: i64,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = relay_messages, check_for_backend(diesel::pg::Pg))]
struct MessageRow {
    id: i64,
    group_id: Vec<u8>,
    epoch: i64,
    sender: Vec<u8>,
    message_cipher: Vec<u8>,
    server_receive_date: DateTime<Utc>,
    sequence_number: i64,
}

impl RelayStore {
    pub fn connect(database_url: &str) -> Result<Self, StoreError> {
        ensure_database(database_url)?;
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

    pub fn load_groups(&self) -> Result<Vec<StoredGroup>, StoreError> {
        let mut connection = self.connection()?;
        let groups = relay_groups::table
            .select(GroupRow::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        let members = relay_members::table
            .select(MemberRow::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        Ok(groups
            .into_iter()
            .map(|group| {
                let group_members = members
                    .iter()
                    .filter(|member| member.group_id == group.group_id)
                    .map(|member| member.member.clone())
                    .collect();
                StoredGroup {
                    group_id: group.group_id,
                    epoch: u64::try_from(group.epoch).unwrap_or(0),
                    owner: group.owner,
                    members: group_members,
                }
            })
            .collect())
    }

    pub fn save_group(&self, group_id: &[u8], epoch: u64, owner: &[u8], members: &[Vec<u8>]) -> Result<(), StoreError> {
        let epoch = i64::try_from(epoch).map_err(|_| StoreError::new("epoch is too large"))?;
        let group = NewGroup {
            group_id: group_id.to_vec(),
            epoch,
            owner: owner.to_vec(),
        };
        let member_rows: Vec<NewMember> = members
            .iter()
            .map(|member| NewMember {
                group_id: group_id.to_vec(),
                member: member.clone(),
            })
            .collect();
        let mut connection = self.connection()?;
        connection
            .transaction::<(), diesel::result::Error, _>(|connection| {
                diesel::insert_into(relay_groups::table)
                    .values(&group)
                    .on_conflict(relay_groups::group_id)
                    .do_update()
                    .set((
                        relay_groups::epoch.eq(excluded(relay_groups::epoch)),
                        relay_groups::owner.eq(excluded(relay_groups::owner)),
                    ))
                    .execute(connection)?;
                diesel::delete(relay_members::table.filter(relay_members::group_id.eq(group_id)))
                    .execute(connection)?;
                if !member_rows.is_empty() {
                    diesel::insert_into(relay_members::table)
                        .values(&member_rows)
                        .execute(connection)?;
                }
                Ok(())
            })
            .map_err(db_err)
    }

    pub fn add_member(&self, group_id: &[u8], member: &[u8], epoch: Option<u64>) -> Result<(), StoreError> {
        let mut connection = self.connection()?;
        let exists: i64 = relay_groups::table
            .filter(relay_groups::group_id.eq(group_id))
            .count()
            .get_result(&mut connection)
            .map_err(db_err)?;
        if exists == 0 {
            return Err(StoreError::new("group was not found"));
        }
        if let Some(epoch) = epoch {
            let epoch = i64::try_from(epoch).map_err(|_| StoreError::new("epoch is too large"))?;
            diesel::update(relay_groups::table.filter(relay_groups::group_id.eq(group_id)))
                .set(relay_groups::epoch.eq(epoch))
                .execute(&mut connection)
                .map_err(db_err)?;
        }
        #[derive(Insertable)]
        #[diesel(table_name = relay_members)]
        struct NewMemberRow {
            group_id: Vec<u8>,
            member: Vec<u8>,
        }
        diesel::insert_into(relay_members::table)
            .values(NewMemberRow {
                group_id: group_id.to_vec(),
                member: member.to_vec(),
            })
            .on_conflict((relay_members::group_id, relay_members::member))
            .do_nothing()
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn remove_member(&self, group_id: &[u8], member: &[u8]) -> Result<(), StoreError> {
        let mut connection = self.connection()?;
        let exists: i64 = relay_groups::table
            .filter(relay_groups::group_id.eq(group_id))
            .count()
            .get_result(&mut connection)
            .map_err(db_err)?;
        if exists == 0 {
            return Err(StoreError::new("group was not found"));
        }
        diesel::delete(
            relay_members::table
                .filter(relay_members::group_id.eq(group_id))
                .filter(relay_members::member.eq(member)),
        )
        .execute(&mut connection)
        .map(|_| ())
        .map_err(db_err)
    }

    pub fn save_message(&self, group_id: &[u8], epoch: u64, sender: &[u8], message_cipher: &[u8]) -> Result<StoredMessage, StoreError> {
        let epoch_value = i64::try_from(epoch).map_err(|_| StoreError::new("epoch is too large"))?;
        let mut connection = self.connection()?;
        connection
            .transaction::<StoredMessage, diesel::result::Error, _>(|connection| {
                diesel::sql_query("SELECT group_id FROM relay_groups WHERE group_id = $1 FOR UPDATE")
                    .bind::<diesel::sql_types::Bytea, _>(group_id)
                    .execute(connection)?;
                #[derive(QueryableByName)]
                struct NextSequence {
                    #[diesel(sql_type = diesel::sql_types::BigInt)]
                    next: i64,
                }
                let next = diesel::sql_query(
                    "SELECT COALESCE(MAX(sequence_number), 0) + 1 AS next FROM relay_messages WHERE group_id = $1",
                )
                .bind::<diesel::sql_types::Bytea, _>(group_id)
                .get_result::<NextSequence>(connection)?;
                let row = NewMessage {
                    group_id: group_id.to_vec(),
                    epoch: epoch_value,
                    sender: sender.to_vec(),
                    message_cipher: message_cipher.to_vec(),
                    server_receive_date: Utc::now(),
                    sequence_number: next.next,
                };
                let stored = diesel::insert_into(relay_messages::table)
                    .values(&row)
                    .returning(MessageRow::as_returning())
                    .get_result::<MessageRow>(connection)?;
                Ok(stored_message(stored))
            })
            .map_err(db_err)
    }

    pub fn messages_for_device(&self, device: &[u8], after: i64) -> Result<Vec<StoredMessage>, StoreError> {
        #[derive(QueryableByName)]
        struct MessageHit {
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            id: i64,
            #[diesel(sql_type = diesel::sql_types::Bytea)]
            group_id: Vec<u8>,
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            epoch: i64,
            #[diesel(sql_type = diesel::sql_types::Bytea)]
            sender: Vec<u8>,
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            sequence_number: i64,
            #[diesel(sql_type = diesel::sql_types::Timestamptz)]
            server_receive_date: DateTime<Utc>,
            #[diesel(sql_type = diesel::sql_types::Bytea)]
            message_cipher: Vec<u8>,
        }

        let mut connection = self.connection()?;
        let rows = diesel::sql_query(
            "SELECT m.id, m.group_id, m.epoch, m.sender, m.sequence_number, m.server_receive_date, m.message_cipher
             FROM relay_messages m
             WHERE m.id > $1
               AND (
                 EXISTS (SELECT 1 FROM relay_members mem WHERE mem.group_id = m.group_id AND mem.member = $2)
                 OR EXISTS (SELECT 1 FROM relay_groups g WHERE g.group_id = m.group_id AND g.owner = $2)
               )
             ORDER BY m.id
             LIMIT 200",
        )
        .bind::<diesel::sql_types::BigInt, _>(after)
        .bind::<diesel::sql_types::Bytea, _>(device)
        .load::<MessageHit>(&mut connection)
        .map_err(db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| StoredMessage {
                id: row.id,
                group_id: row.group_id,
                epoch: u64::try_from(row.epoch).unwrap_or(0),
                sender: row.sender,
                sequence_number: row.sequence_number,
                server_received_at: row.server_receive_date.timestamp_millis(),
                message_cipher: row.message_cipher,
            })
            .collect())
    }

    pub fn save_welcome(&self, device: &[u8], group_id: &[u8], epoch: u64, welcome: &[u8]) -> Result<(), StoreError> {
        let epoch = i64::try_from(epoch).map_err(|_| StoreError::new("epoch is too large"))?;
        #[derive(Insertable)]
        #[diesel(table_name = relay_welcomes)]
        struct NewWelcome {
            device: Vec<u8>,
            group_id: Vec<u8>,
            epoch: i64,
            welcome: Vec<u8>,
        }
        let row = NewWelcome {
            device: device.to_vec(),
            group_id: group_id.to_vec(),
            epoch,
            welcome: welcome.to_vec(),
        };
        let mut connection = self.connection()?;
        diesel::insert_into(relay_welcomes::table)
            .values(&row)
            .on_conflict((relay_welcomes::device, relay_welcomes::group_id))
            .do_update()
            .set((
                relay_welcomes::epoch.eq(epoch),
                relay_welcomes::welcome.eq(welcome),
            ))
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn welcomes_for_device(&self, device: &[u8]) -> Result<Vec<StoredWelcome>, StoreError> {
        #[derive(Queryable, Selectable)]
        #[diesel(table_name = relay_welcomes, check_for_backend(diesel::pg::Pg))]
        struct WelcomeRow {
            device: Vec<u8>,
            group_id: Vec<u8>,
            epoch: i64,
            welcome: Vec<u8>,
        }
        let mut connection = self.connection()?;
        let rows = relay_welcomes::table
            .filter(relay_welcomes::device.eq(device))
            .select(WelcomeRow::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        Ok(rows
            .into_iter()
            .map(|row| StoredWelcome {
                device: row.device,
                group_id: row.group_id,
                epoch: u64::try_from(row.epoch).unwrap_or(0),
                welcome: row.welcome,
            })
            .collect())
    }

    pub fn delete_welcome(&self, device: &[u8], group_id: &[u8]) -> Result<(), StoreError> {
        let mut connection = self.connection()?;
        diesel::delete(
            relay_welcomes::table
                .filter(relay_welcomes::device.eq(device))
                .filter(relay_welcomes::group_id.eq(group_id)),
        )
        .execute(&mut connection)
        .map(|_| ())
        .map_err(db_err)
    }

    fn connection(&self) -> Result<PooledConnection<ConnectionManager<PgConnection>>, StoreError> {
        self.pool.get().map_err(db_err)
    }
}

impl StoreError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

fn ensure_database(database_url: &str) -> Result<(), StoreError> {
    let (admin_url, name) = admin_database(database_url)?;
    if name == "postgres" {
        return establish(&admin_url).map(|_| ());
    }
    if !valid_database_name(&name) {
        return Err(StoreError::new("database name is invalid"));
    }
    let mut connection = establish(&admin_url)?;
    if database_exists(&mut connection, &name)? {
        return Ok(());
    }
    match diesel::sql_query(format!("CREATE DATABASE \"{name}\"")).execute(&mut connection) {
        Ok(_) => Ok(()),
        Err(error) if error.to_string().contains("already exists") => Ok(()),
        Err(error) => Err(db_err(error)),
    }
}

fn database_exists(connection: &mut PgConnection, name: &str) -> Result<bool, StoreError> {
    #[derive(QueryableByName)]
    struct Found {
        #[diesel(sql_type = diesel::sql_types::Integer)]
        found: i32,
    }

    let rows = diesel::sql_query("SELECT 1 AS found FROM pg_database WHERE datname = $1")
        .bind::<diesel::sql_types::Text, _>(name)
        .load::<Found>(connection)
        .map_err(db_err)?;
    Ok(rows.iter().any(|row| row.found == 1))
}

fn admin_database(database_url: &str) -> Result<(String, String), StoreError> {
    let (base, query) = match database_url.split_once('?') {
        Some((base, query)) => (base, Some(query)),
        None => (database_url, None),
    };
    let (prefix, name) = base.rsplit_once('/').ok_or_else(|| StoreError::new("database url is invalid"))?;
    if name.is_empty() || prefix.is_empty() {
        return Err(StoreError::new("database url is invalid"));
    }
    let mut admin_url = format!("{prefix}/postgres");
    if let Some(query) = query {
        admin_url.push('?');
        admin_url.push_str(query);
    }
    Ok((admin_url, name.to_string()))
}

fn valid_database_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn establish(database_url: &str) -> Result<PgConnection, StoreError> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match PgConnection::establish(database_url) {
            Ok(connection) => return Ok(connection),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn wait_for_connection(pool: &DbPool) -> Result<(), StoreError> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match pool.get() {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn stored_message(row: MessageRow) -> StoredMessage {
    StoredMessage {
        id: row.id,
        group_id: row.group_id,
        epoch: u64::try_from(row.epoch).unwrap_or(0),
        sender: row.sender,
        sequence_number: row.sequence_number,
        server_received_at: row.server_receive_date.timestamp_millis(),
        message_cipher: row.message_cipher,
    }
}

fn db_err(error: impl std::fmt::Display) -> StoreError {
    eprintln!("ee2e message relay database: {error}");
    StoreError::new("relay is unavailable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_group_is_loaded_and_message_is_stored() {
        let Ok(url) = std::env::var("RELAY_TEST_DATABASE_URL") else {
            return;
        };
        let store = RelayStore::connect(&url).unwrap();
        let group_id = b"group-id-0123456".to_vec();
        let owner = vec![1u8; 16];
        let member = vec![2u8; 16];
        store.save_group(&group_id, 3, &owner, &[member.clone()]).unwrap();
        let saved = store.save_message(&group_id, 3, &owner, b"cipher").unwrap();
        assert_eq!(saved.sequence_number, 1);
        let second = store.save_message(&group_id, 3, &owner, b"cipher-2").unwrap();
        assert_eq!(second.sequence_number, 2);
        let groups = store.load_groups().unwrap();
        let group = groups.iter().find(|group| group.group_id == group_id).unwrap();
        assert_eq!(group.epoch, 3);
        assert_eq!(group.members, vec![member]);
        let mut connection = store.connection().unwrap();
        let count: i64 = relay_messages::table
            .filter(relay_messages::group_id.eq(&group_id))
            .count()
            .get_result(&mut connection)
            .unwrap();
        assert_eq!(count, 1);
    }
}
