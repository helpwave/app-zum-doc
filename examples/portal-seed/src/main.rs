use std::env;
use std::fs;
use std::process::ExitCode;

fn main() -> ExitCode {
    let database_url = match env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("DATABASE_URL is required");
            return ExitCode::from(1);
        }
    };
    let seed_path = env::var("SEED_PATH").unwrap_or_else(|_| "/seed.json".to_string());
    let bytes = match fs::read_to_string(&seed_path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("could not read {seed_path}: {error}");
            return ExitCode::from(1);
        }
    };
    let document = match serde_json::from_str(&bytes) {
        Ok(document) => document,
        Err(error) => {
            eprintln!("seed is invalid: {error}");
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
    match records.seed_if_empty(&document) {
        Ok(true) => eprintln!("seeded the portal dashboard"),
        Ok(false) => eprintln!("portal dashboard already has data"),
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}
