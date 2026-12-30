use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
use crate::schema::{
    conversation_messages, conversations, identification_codes, insurers, key_store_index, offices, patients, portal_settings, practice_requests,
    roster_entries, specializations,
};
use serde_json::{json, Map, Value};

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const CONNECT_WAIT: Duration = Duration::from_secs(60);
const SETTINGS_ID: &str = "default";

type DbPool = Pool<ConnectionManager<PgConnection>>;
type DbConnection = PooledConnection<ConnectionManager<PgConnection>>;

#[derive(Clone)]
pub struct PortalRecords {
    pool: DbPool,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = portal_settings, check_for_backend(diesel::pg::Pg))]
struct SettingsRow {
    id: String,
    default_office_id: String,
    has_doctors_office: bool,
    public_key: Option<Value>,
    directory_practice_id: Option<String>,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = patients, check_for_backend(diesel::pg::Pg))]
struct PatientRow {
    id: String,
    position: i32,
    body: Value,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = conversations, check_for_backend(diesel::pg::Pg))]
struct ConversationRow {
    id: String,
    position: i32,
    body: Value,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = conversation_messages, check_for_backend(diesel::pg::Pg))]
struct MessageRow {
    conversation_id: String,
    body: Value,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = offices, check_for_backend(diesel::pg::Pg))]
struct OfficeRow {
    id: String,
    position: i32,
    body: Value,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = practice_requests, check_for_backend(diesel::pg::Pg))]
struct RequestRow {
    id: String,
    position: i32,
    body: Value,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = specializations, check_for_backend(diesel::pg::Pg))]
struct SpecializationRow {
    id: String,
    position: i32,
    body: Value,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = roster_entries, check_for_backend(diesel::pg::Pg))]
struct RosterRow {
    id: String,
    position: i32,
    body: Value,
}

#[derive(Queryable, Selectable, Insertable)]
#[diesel(table_name = insurers, check_for_backend(diesel::pg::Pg))]
struct InsurerRow {
    id: String,
    body: Value,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = identification_codes, check_for_backend(diesel::pg::Pg))]
struct IdentificationCodeRow {
    code: String,
    patient_id: String,
    expires_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
}

#[derive(Insertable)]
#[diesel(table_name = identification_codes)]
struct NewIdentificationCode {
    code: String,
    patient_id: String,
    expires_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    used_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug)]
pub struct StoredIdentificationCode {
    pub code: String,
    pub patient_id: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub used_at: Option<DateTime<Utc>>,
}

impl From<IdentificationCodeRow> for StoredIdentificationCode {
    fn from(row: IdentificationCodeRow) -> Self {
        Self {
            code: row.code,
            patient_id: row.patient_id,
            expires_at: row.expires_at,
            created_at: row.created_at,
            used_at: row.used_at,
        }
    }
}

struct Snapshot {
    settings: SettingsRow,
    patients: Vec<PatientRow>,
    conversations: Vec<ConversationRow>,
    messages: Vec<MessageRow>,
    offices: Vec<OfficeRow>,
    requests: Vec<RequestRow>,
    specializations: Vec<SpecializationRow>,
    roster: Vec<RosterRow>,
    insurers: Vec<InsurerRow>,
}

impl PortalRecords {
    pub fn connect(database_url: &str) -> Result<Self, String> {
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

    pub fn load(&self) -> Result<Value, String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        if !is_seeded(&mut connection)? {
            return Err("portal is not seeded".to_string());
        }
        load_document(&mut connection)
    }

    pub fn seed_if_empty(&self, document: &Value) -> Result<bool, String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        if is_seeded(&mut connection)? {
            return Ok(false);
        }
        save_document(&mut connection, document)?;
        Ok(true)
    }

    pub fn save(&self, document: &Value) -> Result<(), String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        save_document(&mut connection, document)
    }

    pub fn insert_identification_code(
        &self,
        code: &str,
        patient_id: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<(), String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        diesel::insert_into(identification_codes::table)
            .values(NewIdentificationCode {
                code: code.to_string(),
                patient_id: patient_id.to_string(),
                expires_at,
                created_at: Utc::now(),
                used_at: None,
            })
            .execute(&mut connection)
            .map_err(db_err)?;
        Ok(())
    }

    pub fn identification_code_exists(&self, code: &str) -> Result<bool, String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        let found = identification_codes::table
            .find(code)
            .select(identification_codes::code)
            .first::<String>(&mut connection)
            .optional()
            .map_err(db_err)?;
        Ok(found.is_some())
    }

    pub fn identification_code(&self, code: &str) -> Result<Option<StoredIdentificationCode>, String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        identification_codes::table
            .find(code)
            .select(IdentificationCodeRow::as_select())
            .first::<IdentificationCodeRow>(&mut connection)
            .optional()
            .map_err(db_err)
            .map(|row| row.map(StoredIdentificationCode::from))
    }

    pub fn mark_identification_code_used(&self, code: &str) -> Result<(), String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        diesel::update(identification_codes::table.find(code))
            .set(identification_codes::used_at.eq(Utc::now()))
            .execute(&mut connection)
            .map_err(db_err)?;
        Ok(())
    }

    pub fn inbox_keys(&self) -> Result<Vec<StoredInboxKey>, String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        let rows = key_store_index::table
            .select(KeyIndexRow::as_select())
            .load::<KeyIndexRow>(&mut connection)
            .map_err(db_err)?;
        Ok(rows.into_iter().map(StoredInboxKey::from).collect())
    }

    pub fn insert_inbox_key(&self, key: &StoredInboxKey) -> Result<(), String> {
        let mut connection = self.pool.get().map_err(db_err)?;
        connection
            .transaction::<(), diesel::result::Error, _>(|connection| {
                if key.current {
                    diesel::update(key_store_index::table.filter(key_store_index::current.eq(true)))
                        .set(key_store_index::current.eq(false))
                        .execute(connection)?;
                }
                diesel::insert_into(key_store_index::table)
                    .values(&NewKeyIndex::from(key))
                    .execute(connection)?;
                Ok(())
            })
            .map_err(db_err)
    }
}

#[derive(Clone, Debug)]
pub struct StoredInboxKey {
    pub key_id: String,
    pub public_key: Vec<u8>,
    pub store_name: String,
    pub current: bool,
}

#[derive(Queryable, Selectable)]
#[diesel(table_name = key_store_index, check_for_backend(diesel::pg::Pg))]
struct KeyIndexRow {
    key_id: String,
    public_key: Vec<u8>,
    store_name: String,
    current: bool,
    created_at: DateTime<Utc>,
}

#[derive(Insertable)]
#[diesel(table_name = key_store_index)]
struct NewKeyIndex {
    key_id: String,
    public_key: Vec<u8>,
    store_name: String,
    current: bool,
    created_at: DateTime<Utc>,
}

impl From<KeyIndexRow> for StoredInboxKey {
    fn from(row: KeyIndexRow) -> Self {
        let _ = row.created_at;
        Self {
            key_id: row.key_id,
            public_key: row.public_key,
            store_name: row.store_name,
            current: row.current,
        }
    }
}

impl From<&StoredInboxKey> for NewKeyIndex {
    fn from(key: &StoredInboxKey) -> Self {
        Self {
            key_id: key.key_id.clone(),
            public_key: key.public_key.clone(),
            store_name: key.store_name.clone(),
            current: key.current,
            created_at: Utc::now(),
        }
    }
}

fn is_seeded(connection: &mut DbConnection) -> Result<bool, String> {
    let existing = portal_settings::table
        .find(SETTINGS_ID)
        .select(SettingsRow::as_select())
        .first::<SettingsRow>(connection)
        .optional()
        .map_err(db_err)?;
    Ok(existing.is_some())
}

fn load_document(connection: &mut DbConnection) -> Result<Value, String> {
    let settings = portal_settings::table
        .find(SETTINGS_ID)
        .select(SettingsRow::as_select())
        .first(connection)
        .map_err(db_err)?;
    let patients = patients::table
        .order(patients::position.asc())
        .select(PatientRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    let conversations = conversations::table
        .order(conversations::position.asc())
        .select(ConversationRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    let messages = conversation_messages::table
        .order(conversation_messages::conversation_id.asc())
        .select(MessageRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    let offices = offices::table
        .order(offices::position.asc())
        .select(OfficeRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    let requests = practice_requests::table
        .order(practice_requests::position.asc())
        .select(RequestRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    let specializations = specializations::table
        .order(specializations::position.asc())
        .select(SpecializationRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    let roster = roster_entries::table
        .order(roster_entries::position.asc())
        .select(RosterRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    let insurers = insurers::table
        .order(insurers::id.asc())
        .select(InsurerRow::as_select())
        .load(connection)
        .map_err(db_err)?;
    Ok(document_from(Snapshot {
        settings,
        patients,
        conversations,
        messages,
        offices,
        requests,
        specializations,
        roster,
        insurers,
    }))
}

fn save_document(connection: &mut DbConnection, document: &Value) -> Result<(), String> {
    let snapshot = snapshot_from(document)?;
    connection
        .transaction::<(), diesel::result::Error, _>(|connection| {
            diesel::delete(portal_settings::table).execute(connection)?;
            diesel::insert_into(portal_settings::table)
                .values(&snapshot.settings)
                .execute(connection)?;
            replace_positioned(connection, snapshot.patients)?;
            replace_conversations(connection, snapshot.conversations)?;
            replace_messages(connection, snapshot.messages)?;
            replace_offices(connection, snapshot.offices)?;
            replace_requests(connection, snapshot.requests)?;
            replace_specializations(connection, snapshot.specializations)?;
            replace_roster(connection, snapshot.roster)?;
            replace_insurers(connection, snapshot.insurers)?;
            Ok(())
        })
        .map_err(db_err)
}

fn replace_positioned(connection: &mut impl Connection<Backend = diesel::pg::Pg>, rows: Vec<PatientRow>) -> QueryResult<usize> {
    diesel::delete(patients::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(patients::table).values(&rows).execute(connection)
}

fn replace_conversations(
    connection: &mut impl Connection<Backend = diesel::pg::Pg>,
    rows: Vec<ConversationRow>,
) -> QueryResult<usize> {
    diesel::delete(conversations::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(conversations::table).values(&rows).execute(connection)
}

fn replace_messages(connection: &mut impl Connection<Backend = diesel::pg::Pg>, rows: Vec<MessageRow>) -> QueryResult<usize> {
    diesel::delete(conversation_messages::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(conversation_messages::table)
        .values(&rows)
        .execute(connection)
}

fn replace_offices(connection: &mut impl Connection<Backend = diesel::pg::Pg>, rows: Vec<OfficeRow>) -> QueryResult<usize> {
    diesel::delete(offices::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(offices::table).values(&rows).execute(connection)
}

fn replace_requests(connection: &mut impl Connection<Backend = diesel::pg::Pg>, rows: Vec<RequestRow>) -> QueryResult<usize> {
    diesel::delete(practice_requests::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(practice_requests::table)
        .values(&rows)
        .execute(connection)
}

fn replace_specializations(
    connection: &mut impl Connection<Backend = diesel::pg::Pg>,
    rows: Vec<SpecializationRow>,
) -> QueryResult<usize> {
    diesel::delete(specializations::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(specializations::table)
        .values(&rows)
        .execute(connection)
}

fn replace_roster(connection: &mut impl Connection<Backend = diesel::pg::Pg>, rows: Vec<RosterRow>) -> QueryResult<usize> {
    diesel::delete(roster_entries::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(roster_entries::table).values(&rows).execute(connection)
}

fn replace_insurers(connection: &mut impl Connection<Backend = diesel::pg::Pg>, rows: Vec<InsurerRow>) -> QueryResult<usize> {
    diesel::delete(insurers::table).execute(connection)?;
    if rows.is_empty() {
        return Ok(0);
    }
    diesel::insert_into(insurers::table).values(&rows).execute(connection)
}

fn document_from(snapshot: Snapshot) -> Value {
    json!({
        "defaultOfficeId": snapshot.settings.default_office_id,
        "patients": snapshot.patients.into_iter().map(|row| row.body).collect::<Vec<_>>(),
        "conversations": snapshot.conversations.into_iter().map(|row| row.body).collect::<Vec<_>>(),
        "messages": object_from(snapshot.messages.into_iter().map(|row| (row.conversation_id, row.body))),
        "offices": snapshot.offices.into_iter().map(|row| row.body).collect::<Vec<_>>(),
        "requests": snapshot.requests.into_iter().map(|row| row.body).collect::<Vec<_>>(),
        "specializations": snapshot.specializations.into_iter().map(|row| row.body).collect::<Vec<_>>(),
        "todayRoster": snapshot.roster.into_iter().map(|row| row.body).collect::<Vec<_>>(),
        "insurers": object_from(snapshot.insurers.into_iter().map(|row| (row.id, row.body))),
        "directoryPracticeId": snapshot.settings.directory_practice_id,
        "onboarding": {
            "hasDoctorsOffice": snapshot.settings.has_doctors_office,
            "publicKey": snapshot.settings.public_key.unwrap_or(Value::Null),
        },
    })
}

fn snapshot_from(document: &Value) -> Result<Snapshot, String> {
    let default_office_id = document["defaultOfficeId"]
        .as_str()
        .ok_or_else(|| "default office is missing".to_string())?
        .to_string();
    let onboarding = &document["onboarding"];
    let public_key = match &onboarding["publicKey"] {
        Value::Null => None,
        value => Some(value.clone()),
    };
    Ok(Snapshot {
        settings: SettingsRow {
            id: SETTINGS_ID.to_string(),
            default_office_id,
            has_doctors_office: onboarding["hasDoctorsOffice"].as_bool().unwrap_or(false),
            public_key,
            directory_practice_id: document["directoryPracticeId"].as_str().map(str::to_string),
        },
        patients: indexed(document["patients"].as_array(), "patient", |position, id, body| PatientRow {
            id,
            position,
            body,
        })?,
        conversations: indexed(
            document["conversations"].as_array(),
            "conversation",
            |position, id, body| ConversationRow { id, position, body },
        )?,
        messages: keyed(document["messages"].as_object(), |conversation_id, body| MessageRow {
            conversation_id,
            body,
        })?,
        offices: indexed(document["offices"].as_array(), "office", |position, id, body| OfficeRow {
            id,
            position,
            body,
        })?,
        requests: indexed(document["requests"].as_array(), "request", |position, id, body| RequestRow {
            id,
            position,
            body,
        })?,
        specializations: indexed(
            document["specializations"].as_array(),
            "specialization",
            |position, id, body| SpecializationRow { id, position, body },
        )?,
        roster: indexed(document["todayRoster"].as_array(), "roster entry", |position, id, body| {
            RosterRow { id, position, body }
        })?,
        insurers: keyed(document["insurers"].as_object(), |id, body| InsurerRow { id, body })?,
    })
}

fn indexed<T>(
    items: Option<&Vec<Value>>,
    label: &str,
    row: impl Fn(i32, String, Value) -> T,
) -> Result<Vec<T>, String> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    items
        .iter()
        .enumerate()
        .map(|(position, body)| {
            let id = body["id"]
                .as_str()
                .ok_or_else(|| format!("{label} id is missing"))?
                .to_string();
            let position = i32::try_from(position).map_err(|_| format!("{label} list is too long"))?;
            Ok(row(position, id, body.clone()))
        })
        .collect()
}

fn keyed<T>(items: Option<&Map<String, Value>>, row: impl Fn(String, Value) -> T) -> Result<Vec<T>, String> {
    let Some(items) = items else {
        return Ok(Vec::new());
    };
    Ok(items
        .iter()
        .map(|(key, body)| row(key.clone(), body.clone()))
        .collect())
}

fn object_from(entries: impl Iterator<Item = (String, Value)>) -> Value {
    let mut object = Map::new();
    for (key, body) in entries {
        object.insert(key, body);
    }
    Value::Object(object)
}

fn ensure_database(database_url: &str) -> Result<(), String> {
    let (admin_url, name) = admin_database(database_url)?;
    if name == "postgres" {
        return establish(&admin_url).map(|_| ());
    }
    if !valid_database_name(&name) {
        return Err("database name is invalid".to_string());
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

fn database_exists(connection: &mut PgConnection, name: &str) -> Result<bool, String> {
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

fn admin_database(database_url: &str) -> Result<(String, String), String> {
    let (base, query) = match database_url.split_once('?') {
        Some((base, query)) => (base, Some(query)),
        None => (database_url, None),
    };
    let (prefix, name) = base
        .rsplit_once('/')
        .ok_or_else(|| "database url is invalid".to_string())?;
    if name.is_empty() || prefix.is_empty() {
        return Err("database url is invalid".to_string());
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

fn establish(database_url: &str) -> Result<PgConnection, String> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match PgConnection::establish(database_url) {
            Ok(connection) => return Ok(connection),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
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
    eprintln!("portal database: {error}");
    "portal is unavailable".to_string()
}

#[cfg(test)]
mod tests {
    use super::snapshot_from;
    use super::document_from;
    use serde_json::Value;

    #[test]
    fn seed_round_trip_keeps_the_dashboard_document() {
        let seed: Value = serde_json::from_str(include_str!("../../../examples/portal-seed/seed.json")).unwrap();
        let snapshot = snapshot_from(&seed).unwrap();
        let restored = document_from(snapshot);
        assert_eq!(restored["patients"], seed["patients"]);
        assert_eq!(restored["conversations"], serde_json::json!([]));
        assert_eq!(restored["messages"], serde_json::json!({}));
        assert_eq!(restored["offices"], seed["offices"]);
        assert_eq!(restored["requests"], serde_json::json!([]));
        assert_eq!(restored["specializations"], seed["specializations"]);
        assert_eq!(restored["todayRoster"], serde_json::json!([]));
        assert_eq!(restored["insurers"], seed["insurers"]);
        assert_eq!(restored["defaultOfficeId"], seed["defaultOfficeId"]);
        assert_eq!(restored["onboarding"], seed["onboarding"]);
    }

    #[test]
    fn database_round_trip_keeps_a_patient_change() {
        let Ok(database_url) = std::env::var("PORTAL_TEST_DATABASE_URL") else {
            return;
        };
        let records = super::PortalRecords::connect(&database_url).unwrap();
        let seed: Value = serde_json::from_str(include_str!("../../../examples/portal-seed/seed.json")).unwrap();
        records.seed_if_empty(&seed).unwrap();
        let mut document = records.load().unwrap();
        let created = serde_json::json!({
            "id": "patient-round-trip",
            "firstName": "Ada",
            "lastName": "Lovelace",
        });
        document["patients"].as_array_mut().unwrap().insert(0, created);
        records.save(&document).unwrap();
        let loaded = records.load().unwrap();
        assert_eq!(loaded["patients"][0]["id"], "patient-round-trip");
        assert_eq!(loaded["offices"], document["offices"]);
        assert_eq!(loaded["requests"], document["requests"]);
        assert_eq!(loaded["specializations"], document["specializations"]);
        assert_eq!(loaded["messages"], document["messages"]);
        assert_eq!(loaded["insurers"], document["insurers"]);
        assert_eq!(loaded["onboarding"], document["onboarding"]);
    }
}
