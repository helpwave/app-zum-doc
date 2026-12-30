use std::env;
use std::process::ExitCode;

use chrono::{TimeZone, Utc};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GrantFile {
    id: String,
    expires_at: u64,
}

fn main() -> ExitCode {
    let database_url = match env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("DATABASE_URL is required");
            return ExitCode::from(1);
        }
    };
    let store = match ee2e_message_relay::RelayStore::connect(&database_url) {
        Ok(store) => store,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };
    let paths = env::var("GRANT_PATHS").unwrap_or_else(|_| {
        "/grants/doctors-office.json,/grants/doctors-office-keller.json,/grants/doctors-office-brandt.json".to_string()
    });
    for path in paths.split(',').map(str::trim).filter(|path| !path.is_empty()) {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("grant file: {error}");
                return ExitCode::from(1);
            }
        };
        let grant: GrantFile = match serde_json::from_slice(&bytes) {
            Ok(grant) => grant,
            Err(error) => {
                eprintln!("grant file: {error}");
                return ExitCode::from(1);
            }
        };
        let Some(id) = decode_hex(&grant.id) else {
            eprintln!("grant id is invalid");
            return ExitCode::from(1);
        };
        let Some(expires_at) = Utc.timestamp_opt(grant.expires_at as i64, 0).single() else {
            eprintln!("grant expiry is invalid");
            return ExitCode::from(1);
        };
        if let Err(error) = store.insert_grant(&id, expires_at) {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    }
    eprintln!("relay grants are ready");
    ExitCode::SUCCESS
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() != 32 {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok())
        .collect()
}
