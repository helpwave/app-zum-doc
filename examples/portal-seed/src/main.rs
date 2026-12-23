use std::env;
use std::process::ExitCode;

use serde_json::Value;

fn main() -> ExitCode {
    let database_url = match env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("DATABASE_URL is required");
            return ExitCode::from(1);
        }
    };
    let records = match portal::PortalRecords::connect(&database_url) {
        Ok(records) => records,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    let Some(path) = env::var("SEED_PATH").ok().filter(|path| !path.trim().is_empty()) else {
        eprintln!("portal schema is ready");
        return ExitCode::SUCCESS;
    };
    let bytes = match std::fs::read(path.trim()) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("seed file: {error}");
            return ExitCode::from(1);
        }
    };
    let mut document: Value = match serde_json::from_slice(&bytes) {
        Ok(document) => document,
        Err(error) => {
            eprintln!("seed file: {error}");
            return ExitCode::from(1);
        }
    };
    let inbox_key = document.as_object_mut().and_then(|object| object.remove("inboxKey"));
    if let Err(error) = records.seed_if_empty(&document) {
        eprintln!("{error}");
        return ExitCode::from(1);
    }
    if let Err(error) = install_seed_key(&records, inbox_key.as_ref()) {
        eprintln!("{error}");
        return ExitCode::from(1);
    }
    eprintln!("portal schema is ready");
    ExitCode::SUCCESS
}

fn install_seed_key(records: &portal::PortalRecords, inbox_key: Option<&Value>) -> Result<(), String> {
    let Ok(store) = env::var("INBOX_KEY_STORE") else {
        return Ok(());
    };
    if store.trim().is_empty() {
        return Ok(());
    }
    if !records.inbox_keys().map_err(|error| error)?.is_empty() {
        return Ok(());
    }
    let Some(inbox_key) = inbox_key else {
        return Ok(());
    };
    let key_id = inbox_key["keyId"].as_str().ok_or_else(|| "seed inbox key id is missing".to_string())?;
    let secret = decode_secret(inbox_key["secret"].as_str().ok_or_else(|| "seed inbox secret is missing".to_string())?)?;
    portal::install_inbox_key(records, std::path::Path::new(store.trim()), key_id, secret).map_err(|error| error.to_string())
}

fn decode_secret(value: &str) -> Result<[u8; 32], String> {
    if value.len() != 64 {
        return Err("seed inbox secret must be 32 bytes".to_string());
    }
    let mut secret = [0u8; 32];
    for (index, byte) in secret.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| "seed inbox secret must be hex".to_string())?;
    }
    Ok(secret)
}
