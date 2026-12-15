use std::env;
use std::io;

use tokio::net::TcpListener;

mod app_env;

#[tokio::main]
async fn main() -> io::Result<()> {
    let app_env = app_env::AppEnv::load();
    app_env::warn_if_development(app_env);
    let addr = env::var("RELAY_ADDR").unwrap_or_else(|_| "127.0.0.1:7400".to_string());
    let database_url = env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ee2e_message_relay:ee2e_message_relay@127.0.0.1:5432/ee2e_message_relay".to_string()
    });
    let store = ee2e_message_relay::RelayStore::connect(&database_url).map_err(|err| io::Error::other(err))?;
    let listener = TcpListener::bind(&addr).await?;
    eprintln!("ee2e message relay listening on {addr}");
    ee2e_message_relay::serve(listener, store).await
}
