mod schema;

use std::time::{Duration, Instant};

use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel::upsert::excluded;
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};
use schema::practices;
use serde::{Deserialize, Serialize};

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const CONNECT_WAIT: Duration = Duration::from_secs(60);
const DEFAULT_PAGE_SIZE: i64 = 25;
const MAX_PAGE_SIZE: i64 = 100;

type DbPool = Pool<ConnectionManager<PgConnection>>;
type DbConnection = PooledConnection<ConnectionManager<PgConnection>>;

#[derive(Clone, Debug, PartialEq, Eq, Queryable, Selectable, Serialize, Deserialize)]
#[diesel(table_name = practices, check_for_backend(diesel::pg::Pg))]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    pub practice: String,
    pub name: String,
    pub address: String,
    pub inbox_pk: String,
}

#[derive(Insertable)]
#[diesel(table_name = practices)]
struct NewPractice<'a> {
    practice: &'a str,
    name: &'a str,
    address: &'a str,
    inbox_pk: &'a str,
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
    pub hits: Vec<Practice>,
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

    pub fn register(&self, practice: Practice) -> Result<Practice, DirectoryError> {
        let practice = checked(practice).map_err(DirectoryError::Invalid)?;
        let row = NewPractice {
            practice: &practice.practice,
            name: &practice.name,
            address: &practice.address,
            inbox_pk: &practice.inbox_pk,
        };
        let mut connection = self.connection()?;
        diesel::insert_into(practices::table)
            .values(&row)
            .on_conflict(practices::practice)
            .do_update()
            .set((
                practices::name.eq(excluded(practices::name)),
                practices::address.eq(excluded(practices::address)),
                practices::inbox_pk.eq(excluded(practices::inbox_pk)),
            ))
            .returning(Practice::as_returning())
            .get_result(&mut connection)
            .map_err(db_err)
    }

    pub fn read(&self, practice: &str) -> Result<Option<Practice>, DirectoryError> {
        let mut connection = self.connection()?;
        practices::table
            .find(practice)
            .select(Practice::as_select())
            .first(&mut connection)
            .optional()
            .map_err(db_err)
    }

    pub fn search(&self, query: &str, page: PageRequest) -> Result<SearchPage, DirectoryError> {
        let query = query.trim();
        if query.is_empty() {
            return Err(DirectoryError::Invalid("search needs a name".to_string()));
        }
        let pattern = format!("%{}%", escape_like(query));
        let mut connection = self.connection()?;
        let total = practices::table
            .filter(practices::name.ilike(pattern.clone()))
            .count()
            .get_result(&mut connection)
            .map_err(db_err)?;
        let hits = practices::table
            .filter(practices::name.ilike(pattern))
            .order((practices::name.asc(), practices::practice.asc()))
            .limit(page.page_size)
            .offset(page.offset())
            .select(Practice::as_select())
            .load(&mut connection)
            .map_err(db_err)?;
        Ok(SearchPage {
            hits,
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

fn checked(mut practice: Practice) -> Result<Practice, String> {
    practice.practice = practice.practice.trim().to_string();
    practice.name = practice.name.trim().to_string();
    practice.address = practice.address.trim().to_string();
    practice.inbox_pk = practice.inbox_pk.trim().to_lowercase();
    if !valid_practice_id(&practice.practice) {
        return Err("practice id is invalid".to_string());
    }
    if practice.name.is_empty() || practice.name.chars().count() > 120 {
        return Err("name must be 1 to 120 characters".to_string());
    }
    if practice.address.is_empty() || practice.address.chars().count() > 400 {
        return Err("address must be 1 to 400 characters".to_string());
    }
    let key = decode_hex(&practice.inbox_pk)?;
    if key.len() != 32 {
        return Err("inbox key must be 32 bytes".to_string());
    }
    Ok(practice)
}

fn valid_practice_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 3 || bytes.len() > 40 {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        && bytes[0] != b'-'
        && bytes[bytes.len() - 1] != b'-'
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

fn decode_hex(value: &str) -> Result<Vec<u8>, String> {
    if value.len() % 2 != 0 {
        return Err("inbox key must be hex".to_string());
    }
    let mut bytes = Vec::with_capacity(value.len() / 2);
    let digits = value.as_bytes();
    let mut index = 0;
    while index < digits.len() {
        let high = hex_value(digits[index])?;
        let low = hex_value(digits[index + 1])?;
        bytes.push((high << 4) | low);
        index += 2;
    }
    Ok(bytes)
}

fn hex_value(byte: u8) -> Result<u8, String> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err("inbox key must be hex".to_string()),
    }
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
        directory
            .register(sample(&prefix, "office", "Doctor's office"))
            .unwrap();
        directory
            .register(sample(&prefix, "clinic", "City clinic"))
            .unwrap();
        let hits = directory
            .search("doctor", PageRequest::parse(None, None).unwrap())
            .unwrap();
        assert_eq!(hits.total, 1);
        assert_eq!(hits.page_size, 25);
        assert_eq!(hits.hits[0].address, "Friedrichstrasse 100, Berlin");
        assert!(directory
            .search("clinic-missing", PageRequest::parse(None, None).unwrap())
            .unwrap()
            .hits
            .is_empty());

        for index in 0..30 {
            directory
                .register(sample(&prefix, &format!("north-{index:02}"), &format!("North clinic {index:02}")))
                .unwrap();
        }
        let second = directory
            .search("north clinic", PageRequest::parse(Some(2), Some(10)).unwrap())
            .unwrap();
        assert_eq!(second.total, 30);
        assert_eq!(second.hits.len(), 10);
        assert_eq!(second.hits[0].name, "North clinic 10");
        let replaced = directory
            .register(sample(&prefix, "office", "Doctor's office west"))
            .unwrap();
        assert_eq!(replaced.name, "Doctor's office west");
        clear_prefix(&directory, &prefix);
    }

    fn sample(prefix: &str, id: &str, name: &str) -> Practice {
        Practice {
            practice: format!("{prefix}-{id}"),
            name: name.to_string(),
            address: "Friedrichstrasse 100, Berlin".to_string(),
            inbox_pk: "11".repeat(32),
        }
    }

    fn clear_prefix(directory: &Directory, prefix: &str) {
        let mut connection = directory.pool.get().unwrap();
        diesel::delete(practices::table.filter(practices::practice.like(format!("{prefix}%"))))
            .execute(&mut connection)
            .unwrap();
    }
}
