use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel::upsert::excluded;
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
use rand::RngCore;

use crate::credentials::{ca_public_key, grant_bytes, verify_ed25519, ROLE_PATIENT, ROLE_PRACTICE};
use crate::identity::valid_public_key;
use crate::schema::{devices, grants, groups, members, messages, users, welcomes};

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

#[derive(Clone, Debug)]
pub struct RegisteredIdentity {
    pub user_id: Vec<u8>,
    pub device_id: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct StoredDevice {
    pub id: Vec<u8>,
    pub user_id: Vec<u8>,
    pub public_key: Vec<u8>,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = groups, check_for_backend(diesel::pg::Pg))]
struct GroupRow {
    group_id: Vec<u8>,
    epoch: i64,
    owner: Vec<u8>,
}

#[derive(Insertable)]
#[diesel(table_name = groups)]
struct NewGroup {
    group_id: Vec<u8>,
    epoch: i64,
    owner: Vec<u8>,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = members, check_for_backend(diesel::pg::Pg))]
struct MemberRow {
    group_id: Vec<u8>,
    member: Vec<u8>,
}

#[derive(Insertable)]
#[diesel(table_name = members)]
struct NewMember {
    group_id: Vec<u8>,
    member: Vec<u8>,
}

#[derive(Insertable)]
#[diesel(table_name = messages)]
struct NewMessage {
    group_id: Vec<u8>,
    epoch: i64,
    sender: Vec<u8>,
    message_cipher: Vec<u8>,
    server_receive_date: DateTime<Utc>,
    sequence_number: i64,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = messages, check_for_backend(diesel::pg::Pg))]
struct MessageRow {
    id: i64,
    group_id: Vec<u8>,
    epoch: i64,
    sender: Vec<u8>,
    message_cipher: Vec<u8>,
    server_receive_date: DateTime<Utc>,
    sequence_number: i64,
}

#[derive(Insertable)]
#[diesel(table_name = users)]
struct NewUser {
    id: Vec<u8>,
    public_key: Vec<u8>,
    role: String,
}

#[derive(Insertable)]
#[diesel(table_name = grants)]
struct NewGrant {
    id: Vec<u8>,
    expires_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
}

#[derive(Insertable)]
#[diesel(table_name = devices)]
struct NewDevice {
    id: Vec<u8>,
    user_id: Vec<u8>,
    public_key: Vec<u8>,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = devices, check_for_backend(diesel::pg::Pg))]
struct DeviceRow {
    id: Vec<u8>,
    user_id: Vec<u8>,
    public_key: Vec<u8>,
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

    pub fn register_user(
        &self,
        user_public_key: &[u8],
        device_public_key: &[u8],
        grant: Option<(&[u8], u64, &[u8])>,
        ca_der: &[u8],
    ) -> Result<RegisteredIdentity, StoreError> {
        if !valid_public_key(user_public_key) || !valid_public_key(device_public_key) {
            return Err(StoreError::new("malformed"));
        }
        if user_public_key == device_public_key {
            return Err(StoreError::new("conflict"));
        }
        let mut connection = self.connection()?;
        if public_key_taken(&mut connection, user_public_key)? || public_key_taken(&mut connection, device_public_key)? {
            return Err(StoreError::new("conflict"));
        }
        let role = if let Some((grant_id, expires_at, signature)) = grant {
            consume_grant(&mut connection, grant_id, expires_at, signature, ca_der)?;
            ROLE_PRACTICE
        } else {
            ROLE_PATIENT
        };
        let user_id = unused_id(&mut connection, true)?;
        let device_id = unused_id(&mut connection, false)?;
        connection
            .transaction::<RegisteredIdentity, diesel::result::Error, _>(|connection| {
                diesel::insert_into(users::table)
                    .values(NewUser {
                        id: user_id.clone(),
                        public_key: user_public_key.to_vec(),
                        role: role.to_string(),
                    })
                    .execute(connection)?;
                diesel::insert_into(devices::table)
                    .values(NewDevice {
                        id: device_id.clone(),
                        user_id: user_id.clone(),
                        public_key: device_public_key.to_vec(),
                    })
                    .execute(connection)?;
                Ok(RegisteredIdentity {
                    user_id: user_id.clone(),
                    device_id: device_id.clone(),
                })
            })
            .map_err(map_unique)
    }

    pub fn insert_grant(&self, grant_id: &[u8], expires_at: DateTime<Utc>) -> Result<(), StoreError> {
        if grant_id.len() != 16 {
            return Err(StoreError::new("malformed"));
        }
        let mut connection = self.connection()?;
        diesel::insert_into(grants::table)
            .values(NewGrant {
                id: grant_id.to_vec(),
                expires_at,
                used_at: None,
            })
            .on_conflict(grants::id)
            .do_nothing()
            .execute(&mut connection)
            .map_err(db_err)?;
        Ok(())
    }

    pub fn user_role(&self, user_id: &[u8]) -> Result<Option<String>, StoreError> {
        let mut connection = self.connection()?;
        users::table
            .filter(users::id.eq(user_id))
            .select(users::role)
            .first::<String>(&mut connection)
            .optional()
            .map_err(db_err)
    }

    pub fn user_exists(&self, user_id: &[u8]) -> Result<bool, StoreError> {
        let mut connection = self.connection()?;
        let count: i64 = users::table
            .filter(users::id.eq(user_id))
            .count()
            .get_result(&mut connection)
            .map_err(db_err)?;
        Ok(count > 0)
    }

    pub fn device(&self, device_id: &[u8]) -> Result<Option<StoredDevice>, StoreError> {
        let mut connection = self.connection()?;
        let row = devices::table
            .filter(devices::id.eq(device_id))
            .select(DeviceRow::as_select())
            .first::<DeviceRow>(&mut connection)
            .optional()
            .map_err(db_err)?;
        Ok(row.map(|row| StoredDevice {
            id: row.id,
            user_id: row.user_id,
            public_key: row.public_key,
        }))
    }

    pub fn user_public_key(&self, user_id: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        let mut connection = self.connection()?;
        users::table
            .filter(users::id.eq(user_id))
            .select(users::public_key)
            .first::<Vec<u8>>(&mut connection)
            .optional()
            .map_err(db_err)
    }

    pub fn devices_for_user(&self, user_id: &[u8]) -> Result<Vec<Vec<u8>>, StoreError> {
        let mut connection = self.connection()?;
        devices::table
            .filter(devices::user_id.eq(user_id))
            .select(devices::id)
            .load::<Vec<u8>>(&mut connection)
            .map_err(db_err)
    }

    pub fn user_in_group(&self, group_id: &[u8], user_id: &[u8]) -> Result<bool, StoreError> {
        let mut connection = self.connection()?;
        let owner: Option<Vec<u8>> = groups::table
            .filter(groups::group_id.eq(group_id))
            .select(groups::owner)
            .first(&mut connection)
            .optional()
            .map_err(db_err)?;
        let Some(owner) = owner else {
            return Ok(false);
        };
        if owner == user_id {
            return Ok(true);
        }
        let count: i64 = members::table
            .filter(members::group_id.eq(group_id))
            .filter(members::member.eq(user_id))
            .count()
            .get_result(&mut connection)
            .map_err(db_err)?;
        Ok(count > 0)
    }

    pub fn load_groups(&self) -> Result<Vec<StoredGroup>, StoreError> {
        let mut connection = self.connection()?;
        let group_rows = groups::table
            .select(GroupRow::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        let member_rows = members::table
            .select(MemberRow::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        Ok(group_rows
            .into_iter()
            .map(|group| {
                let group_members = member_rows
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

    pub fn save_group(&self, group_id: &[u8], epoch: u64, owner: &[u8], member_ids: &[Vec<u8>]) -> Result<(), StoreError> {
        if !self.user_exists(owner)? {
            return Err(StoreError::new("not_found"));
        }
        for member in member_ids {
            if !self.user_exists(member)? {
                return Err(StoreError::new("not_found"));
            }
        }
        let epoch = i64::try_from(epoch).map_err(|_| StoreError::new("malformed"))?;
        let group = NewGroup {
            group_id: group_id.to_vec(),
            epoch,
            owner: owner.to_vec(),
        };
        let member_rows: Vec<NewMember> = member_ids
            .iter()
            .map(|member| NewMember {
                group_id: group_id.to_vec(),
                member: member.clone(),
            })
            .collect();
        let mut connection = self.connection()?;
        connection
            .transaction::<(), diesel::result::Error, _>(|connection| {
                diesel::insert_into(groups::table)
                    .values(&group)
                    .on_conflict(groups::group_id)
                    .do_update()
                    .set((
                        groups::epoch.eq(excluded(groups::epoch)),
                        groups::owner.eq(excluded(groups::owner)),
                    ))
                    .execute(connection)?;
                diesel::delete(members::table.filter(members::group_id.eq(group_id)))
                    .execute(connection)?;
                if !member_rows.is_empty() {
                    diesel::insert_into(members::table)
                        .values(&member_rows)
                        .execute(connection)?;
                }
                Ok(())
            })
            .map_err(db_err)
    }

    pub fn add_member(&self, group_id: &[u8], member: &[u8], epoch: Option<u64>) -> Result<(), StoreError> {
        if !self.user_exists(member)? {
            return Err(StoreError::new("not_found"));
        }
        let mut connection = self.connection()?;
        let exists: i64 = groups::table
            .filter(groups::group_id.eq(group_id))
            .count()
            .get_result(&mut connection)
            .map_err(db_err)?;
        if exists == 0 {
            return Err(StoreError::new("not_found"));
        }
        if let Some(epoch) = epoch {
            let epoch = i64::try_from(epoch).map_err(|_| StoreError::new("malformed"))?;
            diesel::update(groups::table.filter(groups::group_id.eq(group_id)))
                .set(groups::epoch.eq(epoch))
                .execute(&mut connection)
                .map_err(db_err)?;
        }
        diesel::insert_into(members::table)
            .values(NewMember {
                group_id: group_id.to_vec(),
                member: member.to_vec(),
            })
            .on_conflict((members::group_id, members::member))
            .do_nothing()
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn remove_member(&self, group_id: &[u8], member: &[u8]) -> Result<(), StoreError> {
        let mut connection = self.connection()?;
        let exists: i64 = groups::table
            .filter(groups::group_id.eq(group_id))
            .count()
            .get_result(&mut connection)
            .map_err(db_err)?;
        if exists == 0 {
            return Err(StoreError::new("not_found"));
        }
        diesel::delete(
            members::table
                .filter(members::group_id.eq(group_id))
                .filter(members::member.eq(member)),
        )
        .execute(&mut connection)
        .map(|_| ())
        .map_err(db_err)
    }

    pub fn save_message(&self, group_id: &[u8], epoch: u64, sender: &[u8], message_cipher: &[u8]) -> Result<StoredMessage, StoreError> {
        let epoch_value = i64::try_from(epoch).map_err(|_| StoreError::new("malformed"))?;
        let mut connection = self.connection()?;
        connection
            .transaction::<StoredMessage, diesel::result::Error, _>(|connection| {
                diesel::sql_query("SELECT group_id FROM groups WHERE group_id = $1 FOR UPDATE")
                    .bind::<diesel::sql_types::Bytea, _>(group_id)
                    .execute(connection)?;
                #[derive(QueryableByName)]
                struct NextSequence {
                    #[diesel(sql_type = diesel::sql_types::BigInt)]
                    next: i64,
                }
                let next = diesel::sql_query(
                    "SELECT COALESCE(MAX(sequence_number), 0) + 1 AS next FROM messages WHERE group_id = $1",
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
                let stored = diesel::insert_into(messages::table)
                    .values(&row)
                    .returning(MessageRow::as_returning())
                    .get_result::<MessageRow>(connection)?;
                Ok(stored_message(stored))
            })
            .map_err(db_err)
    }

    pub fn messages_for_device(&self, device: &[u8], after: i64) -> Result<Vec<StoredMessage>, StoreError> {
        let Some(stored) = self.device(device)? else {
            return Err(StoreError::new("not_found"));
        };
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
             FROM messages m
             WHERE m.id > $1
               AND (
                 EXISTS (SELECT 1 FROM members mem WHERE mem.group_id = m.group_id AND mem.member = $2)
                 OR EXISTS (SELECT 1 FROM groups g WHERE g.group_id = m.group_id AND g.owner = $2)
               )
             ORDER BY m.id
             LIMIT 200",
        )
        .bind::<diesel::sql_types::BigInt, _>(after)
        .bind::<diesel::sql_types::Bytea, _>(&stored.user_id)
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
        let Some(stored) = self.device(device)? else {
            return Err(StoreError::new("not_found"));
        };
        if !self.user_in_group(group_id, &stored.user_id)? {
            return Err(StoreError::new("not_member"));
        }
        let epoch = i64::try_from(epoch).map_err(|_| StoreError::new("malformed"))?;
        #[derive(Insertable)]
        #[diesel(table_name = welcomes)]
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
        diesel::insert_into(welcomes::table)
            .values(&row)
            .on_conflict((welcomes::device, welcomes::group_id))
            .do_update()
            .set((
                welcomes::epoch.eq(epoch),
                welcomes::welcome.eq(welcome),
            ))
            .execute(&mut connection)
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn welcomes_for_device(&self, device: &[u8]) -> Result<Vec<StoredWelcome>, StoreError> {
        if self.device(device)?.is_none() {
            return Err(StoreError::new("not_found"));
        }
        #[derive(Queryable, Selectable)]
        #[diesel(table_name = welcomes, check_for_backend(diesel::pg::Pg))]
        struct WelcomeRow {
            device: Vec<u8>,
            group_id: Vec<u8>,
            epoch: i64,
            welcome: Vec<u8>,
        }
        let mut connection = self.connection()?;
        let rows = welcomes::table
            .filter(welcomes::device.eq(device))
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
            welcomes::table
                .filter(welcomes::device.eq(device))
                .filter(welcomes::group_id.eq(group_id)),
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
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn code(&self) -> &str {
        &self.message
    }
}

fn consume_grant(
    connection: &mut PgConnection,
    grant_id: &[u8],
    expires_at: u64,
    signature: &[u8],
    ca_der: &[u8],
) -> Result<(), StoreError> {
    if grant_id.len() != 16 {
        return Err(StoreError::new("malformed"));
    }
    let ca_key = ca_public_key(ca_der).map_err(|_| StoreError::new("unavailable"))?;
    if !verify_ed25519(&ca_key, &grant_bytes(grant_id, expires_at), signature) {
        return Err(StoreError::new("invalid_signature"));
    }
    let now = Utc::now();
    let expires = DateTime::<Utc>::from_timestamp(expires_at as i64, 0).ok_or_else(|| StoreError::new("malformed"))?;
    if expires <= now {
        return Err(StoreError::new("conflict"));
    }
    let updated = diesel::update(
        grants::table
            .filter(grants::id.eq(grant_id))
            .filter(grants::used_at.is_null())
            .filter(grants::expires_at.gt(now)),
    )
    .set(grants::used_at.eq(now))
    .execute(connection)
    .map_err(db_err)?;
    if updated != 1 {
        return Err(StoreError::new("conflict"));
    }
    Ok(())
}

fn public_key_taken(connection: &mut PgConnection, public_key: &[u8]) -> Result<bool, StoreError> {
    let users_count: i64 = users::table
        .filter(users::public_key.eq(public_key))
        .count()
        .get_result(connection)
        .map_err(db_err)?;
    if users_count > 0 {
        return Ok(true);
    }
    let devices_count: i64 = devices::table
        .filter(devices::public_key.eq(public_key))
        .count()
        .get_result(connection)
        .map_err(db_err)?;
    Ok(devices_count > 0)
}

fn unused_id(connection: &mut PgConnection, user: bool) -> Result<Vec<u8>, StoreError> {
    for _ in 0..8 {
        let mut id = vec![0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut id);
        let taken = if user {
            users::table
                .filter(users::id.eq(&id))
                .count()
                .get_result::<i64>(connection)
                .map_err(db_err)?
        } else {
            devices::table
                .filter(devices::id.eq(&id))
                .count()
                .get_result::<i64>(connection)
                .map_err(db_err)?
        };
        if taken == 0 {
            return Ok(id);
        }
    }
    Err(StoreError::new("unavailable"))
}

fn map_unique(error: diesel::result::Error) -> StoreError {
    if error.to_string().contains("duplicate key") {
        StoreError::new("conflict")
    } else {
        db_err(error)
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
    StoreError::new("unavailable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn test_store() -> Option<RelayStore> {
        let url = std::env::var("RELAY_TEST_DATABASE_URL").ok()?;
        Some(RelayStore::connect(&url).unwrap())
    }

    fn key(seed: u8) -> Vec<u8> {
        SigningKey::from_bytes(&[seed; 32]).verifying_key().as_bytes().to_vec()
    }

    #[test]
    fn saved_group_is_loaded_and_message_is_stored() {
        let Some(store) = test_store() else {
            return;
        };
        let owner = store.register_user(&key(11), &key(12), None, &[]).unwrap();
        let member = store.register_user(&key(13), &key(14), None, &[]).unwrap();
        let group_id = {
            let mut id = vec![0u8; 16];
            rand::rngs::OsRng.fill_bytes(&mut id);
            id
        };
        store.save_group(&group_id, 3, &owner.user_id, &[member.user_id.clone()]).unwrap();
        let saved = store.save_message(&group_id, 3, &owner.user_id, b"cipher").unwrap();
        assert_eq!(saved.sequence_number, 1);
        assert_eq!(saved.sender, owner.user_id);
        let second = store.save_message(&group_id, 3, &owner.user_id, b"cipher-2").unwrap();
        assert_eq!(second.sequence_number, 2);
        let groups = store.load_groups().unwrap();
        let group = groups.iter().find(|group| group.group_id == group_id).unwrap();
        assert_eq!(group.epoch, 3);
        assert_eq!(group.members, vec![member.user_id]);
        let pulled = store.messages_for_device(&owner.device_id, 0).unwrap();
        assert!(pulled.iter().any(|message| message.group_id == group_id && message.sender == owner.user_id));
        let mut connection = store.connection().unwrap();
        let count: i64 = messages::table
            .filter(messages::group_id.eq(&group_id))
            .count()
            .get_result(&mut connection)
            .unwrap();
        assert_eq!(count, 2);
    }

    #[test]
    fn registration_rejects_taken_public_keys() {
        let Some(store) = test_store() else {
            return;
        };
        let user_key = key(21);
        let device_key = key(22);
        let first = store.register_user(&user_key, &device_key, None, &[]).unwrap();
        assert_eq!(first.user_id.len(), 16);
        assert_eq!(first.device_id.len(), 16);
        assert_eq!(store.user_role(&first.user_id).unwrap().as_deref(), Some("patient"));
        let devices = store.devices_for_user(&first.user_id).unwrap();
        assert_eq!(devices, vec![first.device_id.clone()]);
        let reused_user = store.register_user(&user_key, &key(23), None, &[]).unwrap_err();
        assert_eq!(reused_user.code(), "conflict");
        let reused_device = store.register_user(&key(24), &device_key, None, &[]).unwrap_err();
        assert_eq!(reused_device.code(), "conflict");
        let crossed = store.register_user(&device_key, &key(25), None, &[]).unwrap_err();
        assert_eq!(crossed.code(), "conflict");
    }

    #[test]
    fn practice_grant_is_consumed_once() {
        let Some(store) = test_store() else {
            return;
        };
        let ca_pem = include_str!("../../../examples/certificates/relay-ca/ca.crt");
        let ca_der = crate::credentials::pem_to_der(ca_pem).unwrap();
        let grant_id = [0x11u8; 16];
        let expires_at = 4_102_444_800u64;
        store
            .insert_grant(
                &grant_id,
                DateTime::<Utc>::from_timestamp(expires_at as i64, 0).unwrap(),
            )
            .unwrap();
        let signature = sign_grant(&grant_id, expires_at);
        let practice = store
            .register_user(&key(31), &key(32), Some((&grant_id, expires_at, &signature)), &ca_der)
            .unwrap();
        assert_eq!(store.user_role(&practice.user_id).unwrap().as_deref(), Some("practice"));
        let reused = store
            .register_user(&key(33), &key(34), Some((&grant_id, expires_at, &signature)), &ca_der)
            .unwrap_err();
        assert_eq!(reused.code(), "conflict");
        let patient = store.register_user(&key(35), &key(36), None, &[]).unwrap();
        assert_eq!(store.user_role(&patient.user_id).unwrap().as_deref(), Some("patient"));
    }

    fn sign_grant(grant_id: &[u8], expires_at: u64) -> Vec<u8> {
        use ed25519_dalek::pkcs8::DecodePrivateKey;
        use ed25519_dalek::Signer;
        let ca_key = include_str!("../../../examples/certificates/relay-ca/ca.key");
        let der = crate::credentials::pem_to_der(ca_key).unwrap();
        let key = SigningKey::from_pkcs8_der(&der).unwrap();
        key.sign(&crate::credentials::grant_bytes(grant_id, expires_at)).to_bytes().to_vec()
    }
}
