use std::time::{Duration, Instant};

use diesel::pg::PgConnection;
use diesel::prelude::*;
use diesel::r2d2::{ConnectionManager, Pool};
use diesel_migrations::{embed_migrations, EmbeddedMigrations, MigrationHarness};

use crate::InboxError;

const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");
const CONNECT_WAIT: Duration = Duration::from_secs(60);

pub type DbPool = Pool<ConnectionManager<PgConnection>>;

pub fn connect(database_url: &str) -> Result<DbPool, InboxError> {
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
    Ok(pool)
}

fn ensure_database(database_url: &str) -> Result<(), InboxError> {
    let (admin_url, name) = admin_database(database_url)?;
    if name == "postgres" {
        return establish(&admin_url).map(|_| ());
    }
    if !valid_database_name(&name) {
        return Err(InboxError::Unavailable("database name is invalid".to_string()));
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

fn database_exists(connection: &mut PgConnection, name: &str) -> Result<bool, InboxError> {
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

fn admin_database(database_url: &str) -> Result<(String, String), InboxError> {
    let (base, query) = match database_url.split_once('?') {
        Some((base, query)) => (base, Some(query)),
        None => (database_url, None),
    };
    let (prefix, name) = base.rsplit_once('/').ok_or_else(|| InboxError::Unavailable("database url is invalid".to_string()))?;
    if name.is_empty() || prefix.is_empty() {
        return Err(InboxError::Unavailable("database url is invalid".to_string()));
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

fn establish(database_url: &str) -> Result<PgConnection, InboxError> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match PgConnection::establish(database_url) {
            Ok(connection) => return Ok(connection),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn wait_for_connection(pool: &DbPool) -> Result<(), InboxError> {
    let deadline = Instant::now() + CONNECT_WAIT;
    loop {
        match pool.get() {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => return Err(db_err(error)),
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

fn db_err(error: impl std::fmt::Display) -> InboxError {
    eprintln!("inbox database: {error}");
    InboxError::Unavailable("inbox is unavailable".to_string())
}
