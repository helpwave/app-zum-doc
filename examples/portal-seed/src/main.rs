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
    let document: Value = match serde_json::from_slice(&bytes) {
        Ok(document) => document,
        Err(error) => {
            eprintln!("seed file: {error}");
            return ExitCode::from(1);
        }
    };
    if let Err(error) = records.seed_if_empty(&document) {
        eprintln!("{error}");
        return ExitCode::from(1);
    }
    eprintln!("portal schema is ready");
    ExitCode::SUCCESS
}
