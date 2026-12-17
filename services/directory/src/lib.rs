mod schema;

use std::time::{Duration, Instant};

use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
use schema::practices;
use serde::Serialize;
use serde_json::{json, Map, Value};

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const CONNECT_WAIT: Duration = Duration::from_secs(60);
const DEFAULT_PAGE_SIZE: i64 = 25;
const MAX_PAGE_SIZE: i64 = 100;

type DbPool = Pool<ConnectionManager<PgConnection>>;
type DbConnection = PooledConnection<ConnectionManager<PgConnection>>;

#[derive(Queryable, Selectable)]
#[diesel(table_name = practices, check_for_backend(diesel::pg::Pg))]
struct PracticeRow {
    id: String,
    #[allow(dead_code)]
    name: String,
    profile: Value,
}

#[derive(Insertable)]
#[diesel(table_name = practices)]
struct NewPractice<'a> {
    id: &'a str,
    name: &'a str,
    profile: &'a Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    pub page: i64,
    pub page_size: i64,
}

impl PageRequest {
    pub fn parse(page: Option<i64>, page_size: Option<i64>) -> Result<Self, String> {
        let page = page.unwrap_or(1);
        let page_size = page_size.unwrap_or(DEFAULT_PAGE_SIZE);
        if page < 1 {
            return Err("page must be at least 1".to_string());
        }
        if page_size < 1 || page_size > MAX_PAGE_SIZE {
            return Err(format!("page size must be 1 to {MAX_PAGE_SIZE}"));
        }
        Ok(Self { page, page_size })
    }

    fn offset(&self) -> i64 {
        (self.page - 1) * self.page_size
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub hits: Vec<Value>,
    pub page: i64,
    pub page_size: i64,
    pub total: i64,
}

#[derive(Clone)]
pub struct Directory {
    pool: DbPool,
}

#[derive(Debug)]
pub enum DirectoryError {
    Invalid(String),
    Unavailable(String),
}

impl std::fmt::Display for DirectoryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(message) | Self::Unavailable(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for DirectoryError {}

impl Directory {
    pub fn connect(database_url: &str) -> Result<Self, DirectoryError> {
        ensure_database(database_url)?;
        let manager = ConnectionManager::<PgConnection>::new(database_url);
        let pool = Pool::builder()
            .max_size(8)
            .connection_timeout(Duration::from_secs(5))
            .build(manager)
            .map_err(db_err)?;
        wait_for_connection(&pool)?;
        let mut connection = pool.get().map_err(db_err)?;
        connection
            .run_pending_migrations(MIGRATIONS)
            .map_err(db_err)?;
        Ok(Self { pool })
    }

    pub fn create(&self, body: Value) -> Result<String, DirectoryError> {
        let profile = checked_profile(body, true).map_err(DirectoryError::Invalid)?;
        let id = new_id();
        let name = profile["name"].as_str().unwrap_or("").to_string();
        let row = NewPractice {
            id: &id,
            name: &name,
            profile: &profile,
        };
        let mut connection = self.connection()?;
        diesel::insert_into(practices::table)
            .values(&row)
            .execute(&mut connection)
            .map_err(db_err)?;
        Ok(id)
    }

    pub fn update(&self, id: &str, body: Value) -> Result<Value, DirectoryError> {
        let mut profile = checked_profile(body, false).map_err(DirectoryError::Invalid)?;
        let mut connection = self.connection()?;
        let existing = load_row(&mut connection, id)?;
        let Some(existing) = existing else {
            return Err(DirectoryError::Invalid("practice was not found".to_string()));
        };
        profile["inbox"] = existing.profile["inbox"].clone();
        let name = profile["name"].as_str().unwrap_or("").to_string();
        diesel::update(practices::table.find(id))
            .set((practices::name.eq(name), practices::profile.eq(&profile)))
            .execute(&mut connection)
            .map_err(db_err)?;
        Ok(with_id(id, profile))
    }

    pub fn rollover(&self, id: &str, inbox: Value) -> Result<Value, DirectoryError> {
        let inbox = checked_inbox(&inbox).map_err(DirectoryError::Invalid)?;
        let mut connection = self.connection()?;
        let existing = load_row(&mut connection, id)?;
        let Some(existing) = existing else {
            return Err(DirectoryError::Invalid("practice was not found".to_string()));
        };
        let mut profile = existing.profile;
        profile["inbox"] = inbox;
        diesel::update(practices::table.find(id))
            .set(practices::profile.eq(&profile))
            .execute(&mut connection)
            .map_err(db_err)?;
        Ok(with_id(id, profile))
    }

    pub fn read(&self, id: &str) -> Result<Option<Value>, DirectoryError> {
        let mut connection = self.connection()?;
        Ok(load_row(&mut connection, id)?.map(|row| with_id(&row.id, row.profile)))
    }

    pub fn search(
        &self,
        query: &str,
        specialization: Option<&str>,
        page: PageRequest,
    ) -> Result<SearchPage, DirectoryError> {
        let query = query.trim();
        let specialization = specialization.map(str::trim).filter(|value| !value.is_empty());
        if query.is_empty() && specialization.is_none() {
            return Err(DirectoryError::Invalid("search needs a name or specialization".to_string()));
        }
        if let Some(specialization) = specialization {
            if !valid_specialization_id(specialization) {
                return Err(DirectoryError::Invalid("specialization is invalid".to_string()));
            }
        }
        let mut connection = self.connection()?;
        let mut items = practices::table.into_boxed();
        let mut totals = practices::table.into_boxed();
        if !query.is_empty() {
            let pattern = format!("%{}%", escape_like(query));
            items = items.filter(practices::name.ilike(pattern.clone()));
            totals = totals.filter(practices::name.ilike(pattern));
        }
        if let Some(specialization) = specialization {
            let needle = json!({ "specialization": [specialization] }).to_string().replace('\'', "''");
            let predicate = format!("profile @> '{needle}'");
            items = items.filter(diesel::dsl::sql::<diesel::sql_types::Bool>(&predicate));
            totals = totals.filter(diesel::dsl::sql::<diesel::sql_types::Bool>(&predicate));
        }
        let total = totals.count().get_result(&mut connection).map_err(db_err)?;
        let rows = items
            .order((practices::name.asc(), practices::id.asc()))
            .limit(page.page_size)
            .offset(page.offset())
            .select(PracticeRow::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        Ok(SearchPage {
            hits: rows.into_iter().map(|row| with_id(&row.id, row.profile)).collect(),
            page: page.page,
            page_size: page.page_size,
            total,
        })
    }

    fn connection(&self) -> Result<DbConnection, DirectoryError> {
        self.pool.get().map_err(db_err)
    }
}

fn ensure_database(database_url: &str) -> Result<(), DirectoryError> {
    let (admin_url, name) = admin_database(database_url)?;
    if name == "postgres" {
        establish(&admin_url).map(|_| ())
    } else if !valid_database_name(&name) {
        Err(DirectoryError::Unavailable("database name is invalid".to_string()))
    } else {
        let mut connection = establish(&admin_url)?;
        let found = database_exists(&mut connection, &name)?;
        if found {
            return Ok(());
        }
        match diesel::sql_query(format!("CREATE DATABASE \"{name}\"")).execute(&mut connection) {
            Ok(_) => Ok(()),
            Err(error) if error.to_string().contains("already exists") => Ok(()),
            Err(error) => Err(db_err(error)),
        }
    }
}

fn database_exists(connection: &mut PgConnection, name: &str) -> Result<bool, DirectoryError> {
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

fn admin_database(database_url: &str) -> Result<(String, String), DirectoryError> {
    let (base, query) = match database_url.split_once('?') {
        Some((base, query)) => (base, Some(query)),
        None => (database_url, None),
    };
    let (prefix, name) = base.rsplit_once('/').ok_or_else(|| {
        DirectoryError::Unavailable("database url is invalid".to_string())
    })?;
    if name.is_empty() || prefix.is_empty() {
        return Err(DirectoryError::Unavailable("database url is invalid".to_string()));
    }
    let mut admin_url = format!("{prefix}/postgres");
    if let Some(query) = query {
        admin_url.push('?');
        admin_url.push_str(query);
    }
    Ok((admin_url, name.to_string()))
}

fn valid_database_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn establish(database_url: &str) -> Result<PgConnection, DirectoryError> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match PgConnection::establish(database_url) {
            Ok(connection) => return Ok(connection),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn wait_for_connection(pool: &DbPool) -> Result<(), DirectoryError> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match pool.get() {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn load_row(connection: &mut DbConnection, id: &str) -> Result<Option<PracticeRow>, DirectoryError> {
    practices::table
        .find(id)
        .select(PracticeRow::as_select())
        .first(connection)
        .optional()
        .map_err(db_err)
}

fn with_id(id: &str, mut profile: Value) -> Value {
    if let Some(object) = profile.as_object_mut() {
        object.insert("id".to_string(), json!(id));
    }
    profile
}

fn new_id() -> String {
    let mut bytes = [0u8; 16];
    rand_bytes(&mut bytes);
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn rand_bytes(bytes: &mut [u8]) {
    use std::fs::File;
    use std::io::Read;
    if let Ok(mut file) = File::open("/dev/urandom") {
        if file.read_exact(bytes).is_ok() {
            return;
        }
    }
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(17).wrapping_add(3);
    }
}

fn checked_profile(body: Value, require_inbox: bool) -> Result<Value, String> {
    let Some(object) = body.as_object().cloned() else {
        return Err("practice profile is invalid".to_string());
    };
    if !require_inbox && object.contains_key("inbox") {
        return Err("profile update must not include an inbox key".to_string());
    }
    let name = required_text(&object, "name")?;
    if name.chars().count() > 120 {
        return Err("name must be 1 to 120 characters".to_string());
    }
    let specialization = required_specializations(&object)?;
    checked_opening_hours(object.get("openingHours"))?;
    checked_address(object.get("address"))?;
    checked_online_services(object.get("onlineServices"))?;
    let mut profile = Map::new();
    profile.insert("name".to_string(), json!(name));
    profile.insert("specialization".to_string(), json!(specialization));
    profile.insert("openingHours".to_string(), object.get("openingHours").cloned().unwrap_or(Value::Null));
    profile.insert("address".to_string(), object.get("address").cloned().unwrap_or(Value::Null));
    profile.insert("onlineServices".to_string(), object.get("onlineServices").cloned().unwrap_or(Value::Null));
    copy_optional_string(&object, &mut profile, "imageUri")?;
    copy_optional_string(&object, &mut profile, "openingHoursNote")?;
    if let Some(contact) = object.get("contact") {
        profile.insert("contact".to_string(), checked_contact(contact)?);
    }
    if let Some(notifications) = object.get("temporaryNotifications") {
        if !notifications.is_object() {
            return Err("temporary notifications are invalid".to_string());
        }
        profile.insert("temporaryNotifications".to_string(), notifications.clone());
    }
    if let Some(services) = object.get("services") {
        profile.insert("services".to_string(), checked_services(services)?);
    }
    if let Some(offers) = object.get("offers") {
        profile.insert("offers".to_string(), checked_services(offers)?);
    }
    if require_inbox {
        let inbox = object.get("inbox").cloned().unwrap_or(Value::Null);
        profile.insert("inbox".to_string(), checked_inbox(&inbox)?);
    }
    Ok(Value::Object(profile))
}

fn checked_inbox(inbox: &Value) -> Result<Value, String> {
    let Some(object) = inbox.as_object() else {
        return Err("inbox key is missing".to_string());
    };
    let key_id = object.get("keyId").and_then(Value::as_str).unwrap_or("").trim();
    if !valid_key_id(key_id) {
        return Err("inbox key id is invalid".to_string());
    }
    let public_key = object.get("publicKey").and_then(Value::as_array).ok_or_else(|| "inbox public key is missing".to_string())?;
    if public_key.len() != 32
        || public_key.iter().any(|byte| match byte.as_u64() {
            Some(value) if value <= 255 => false,
            _ => true,
        })
    {
        return Err("inbox public key must be 32 bytes".to_string());
    }
    Ok(json!({
        "keyId": key_id,
        "publicKey": public_key,
    }))
}

fn required_text(object: &Map<String, Value>, key: &str) -> Result<String, String> {
    let value = object.get(key).and_then(Value::as_str).unwrap_or("").trim();
    if value.is_empty() {
        return Err(format!("{key} is missing"));
    }
    Ok(value.to_string())
}

fn required_specializations(object: &Map<String, Value>) -> Result<Vec<String>, String> {
    let Some(items) = object.get("specialization").and_then(Value::as_array) else {
        return Err("specialization is missing".to_string());
    };
    if items.is_empty() || items.len() > 20 {
        return Err("specialization must contain 1 to 20 ids".to_string());
    }
    let mut ids = Vec::new();
    for item in items {
        let id = item.as_str().unwrap_or("").trim();
        if !valid_specialization_id(id) {
            return Err("specialization is invalid".to_string());
        }
        ids.push(id.to_string());
    }
    Ok(ids)
}

fn checked_opening_hours(value: Option<&Value>) -> Result<(), String> {
    let Some(hours) = value.and_then(Value::as_object) else {
        return Err("opening hours are missing".to_string());
    };
    for day in ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"] {
        let Some(ranges) = hours.get(day).and_then(Value::as_array) else {
            return Err("opening hours are invalid".to_string());
        };
        for range in ranges {
            let Some(pair) = range.as_array() else {
                return Err("opening hours are invalid".to_string());
            };
            if pair.len() != 2 || pair.iter().any(|time| !valid_time(time)) {
                return Err("opening hours are invalid".to_string());
            }
        }
    }
    Ok(())
}

fn valid_time(value: &Value) -> bool {
    let Some(time) = value.as_object() else {
        return false;
    };
    let Some(hour) = time.get("hour").and_then(Value::as_u64) else {
        return false;
    };
    let Some(minute) = time.get("minute").and_then(Value::as_u64) else {
        return false;
    };
    hour <= 23 && minute <= 59
}

fn checked_address(value: Option<&Value>) -> Result<(), String> {
    let Some(address) = value.and_then(Value::as_object) else {
        return Err("address is missing".to_string());
    };
    for key in ["country", "city", "postalCode", "street"] {
        if address.get(key).and_then(Value::as_str).unwrap_or("").trim().is_empty() {
            return Err("address is invalid".to_string());
        }
    }
    if address.get("streetNumber").and_then(Value::as_u64).is_none() {
        return Err("address is invalid".to_string());
    }
    Ok(())
}

fn checked_online_services(value: Option<&Value>) -> Result<(), String> {
    let Some(services) = value.and_then(Value::as_object) else {
        return Err("online services are missing".to_string());
    };
    for key in [
        "orderPrescriptions",
        "shipPrescriptionByMail",
        "orderReferrals",
        "receiveDocuments",
        "requestAppointments",
    ] {
        if services.get(key).and_then(Value::as_bool).is_none() {
            return Err("online services are invalid".to_string());
        }
    }
    Ok(())
}

fn checked_contact(value: &Value) -> Result<Value, String> {
    let Some(contact) = value.as_object() else {
        return Err("contact is invalid".to_string());
    };
    let mut next = Map::new();
    for key in ["phone", "email", "website", "fax"] {
        if let Some(item) = contact.get(key) {
            let Some(text) = item.as_str() else {
                return Err("contact is invalid".to_string());
            };
            let text = text.trim();
            if !text.is_empty() {
                next.insert(key.to_string(), json!(text));
            }
        }
    }
    Ok(Value::Object(next))
}

fn checked_services(value: &Value) -> Result<Value, String> {
    let Some(items) = value.as_array() else {
        return Err("services are invalid".to_string());
    };
    let mut next = Vec::new();
    for item in items {
        let Some(service) = item.as_object() else {
            return Err("services are invalid".to_string());
        };
        let name = service.get("name").and_then(Value::as_str).unwrap_or("").trim();
        if name.is_empty() {
            return Err("services are invalid".to_string());
        }
        let mut stored = Map::new();
        stored.insert("name".to_string(), json!(name));
        if let Some(description) = service.get("description").and_then(Value::as_str) {
            let description = description.trim();
            if !description.is_empty() {
                stored.insert("description".to_string(), json!(description));
            }
        }
        if let Some(url) = service.get("url").and_then(Value::as_str) {
            let url = url.trim();
            if !url.is_empty() {
                stored.insert("url".to_string(), json!(url));
            }
        }
        next.push(Value::Object(stored));
    }
    Ok(Value::Array(next))
}

fn copy_optional_string(source: &Map<String, Value>, target: &mut Map<String, Value>, key: &str) -> Result<(), String> {
    let Some(value) = source.get(key) else {
        return Ok(());
    };
    let Some(text) = value.as_str() else {
        return Err(format!("{key} is invalid"));
    };
    let text = text.trim();
    if !text.is_empty() {
        target.insert(key.to_string(), json!(text));
    }
    Ok(())
}

fn valid_specialization_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 40
        && bytes.iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && bytes[0] != b'-'
        && *bytes.last().unwrap_or(&b'-') != b'-'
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

fn escape_like(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if character == '%' || character == '_' || character == '\\' {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn db_err(error: impl std::fmt::Display) -> DirectoryError {
    eprintln!("directory database: {error}");
    DirectoryError::Unavailable("directory is unavailable".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_defaults_to_the_first_page_of_25() {
        let page = PageRequest::parse(None, None).unwrap();
        assert_eq!(page.page, 1);
        assert_eq!(page.page_size, 25);
        assert_eq!(page.offset(), 0);
    }

    #[test]
    fn page_size_can_be_overridden() {
        let page = PageRequest::parse(Some(3), Some(10)).unwrap();
        assert_eq!(page.offset(), 20);
    }

    #[test]
    fn page_size_rejects_zero() {
        assert!(PageRequest::parse(Some(1), Some(0)).is_err());
    }

    #[test]
    fn like_pattern_escapes_wildcards() {
        assert_eq!(escape_like("100%_a\\b"), "100\\%\\_a\\\\b");
    }

    #[test]
    fn search_matches_the_practice_name() {
        let Ok(url) = std::env::var("DIRECTORY_TEST_DATABASE_URL") else {
            return;
        };
        let directory = Directory::connect(&url).unwrap();
        let prefix = format!("test-{}", std::process::id());
        clear_prefix(&directory, &prefix);
        let office = directory.create(sample(&format!("{prefix} Doctor's office"), &["general-medicine"])).unwrap();
        directory.create(sample(&format!("{prefix} City clinic"), &["cardiology"])).unwrap();
        let hits = directory.search("doctor", None, PageRequest::parse(None, None).unwrap()).unwrap();
        assert_eq!(hits.total, 1);
        assert_eq!(hits.page_size, 25);
        assert_eq!(hits.hits[0]["name"], format!("{prefix} Doctor's office"));
        assert!(directory.search("clinic-missing", None, PageRequest::parse(None, None).unwrap()).unwrap().hits.is_empty());
        let filtered = directory
            .search("", Some("general-medicine"), PageRequest::parse(None, None).unwrap())
            .unwrap();
        assert_eq!(filtered.total, 1);
        assert!(directory.create(json!({"name": "Missing key"})).is_err());
        let rolled = directory
            .rollover(&office, json!({"keyId": "next-key", "publicKey": vec![2u8; 32]}))
            .unwrap();
        assert_eq!(rolled["inbox"]["keyId"], "next-key");

        for index in 0..30 {
            directory
                .create(sample(&format!("{prefix} North clinic {index:02}"), &["general-medicine"]))
                .unwrap();
        }
        let second = directory
            .search("north clinic", None, PageRequest::parse(Some(2), Some(10)).unwrap())
            .unwrap();
        assert_eq!(second.total, 30);
        assert_eq!(second.hits.len(), 10);
        assert_eq!(second.hits[0]["name"], format!("{prefix} North clinic 10"));
        clear_prefix(&directory, &prefix);
    }

    fn sample(name: &str, specialization: &[&str]) -> Value {
        json!({
            "name": name,
            "specialization": specialization,
            "openingHours": empty_hours(),
            "address": {
                "country": "Deutschland",
                "city": "Berlin",
                "postalCode": "10117",
                "street": "Friedrichstrasse",
                "streetNumber": 100
            },
            "onlineServices": {
                "orderPrescriptions": false,
                "shipPrescriptionByMail": false,
                "orderReferrals": false,
                "receiveDocuments": false,
                "requestAppointments": true
            },
            "inbox": {
                "keyId": "abc123",
                "publicKey": vec![1u8; 32]
            }
        })
    }

    fn empty_hours() -> Value {
        json!({
            "monday": [],
            "tuesday": [],
            "wednesday": [],
            "thursday": [],
            "friday": [],
            "saturday": [],
            "sunday": []
        })
    }

    fn clear_prefix(directory: &Directory, prefix: &str) {
        let mut connection = directory.pool.get().unwrap();
        diesel::delete(practices::table.filter(practices::name.like(format!("{prefix}%"))))
            .execute(&mut connection)
            .unwrap();
    }
}
