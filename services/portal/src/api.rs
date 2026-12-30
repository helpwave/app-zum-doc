use std::env;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use chrono::{DateTime, Local, NaiveDate, SecondsFormat, TimeZone, Utc};
use rand::RngCore;
use serde_json::{json, Map, Value};

use crate::records::PortalRecords;

#[derive(Clone)]
struct AppState {
    store: Arc<Mutex<Store>>,
}

struct Store {
    records: PortalRecords,
    messages: crate::messages::MessageStore,
    appointments: crate::appointments::AppointmentStore,
    raw: Value,
    inbox_key_id: String,
    inbox_public: [u8; 32],
    key_store: std::path::PathBuf,
    user_id: String,
    processed_since_ack: u32,
    last_ack_check: u128,
}

enum CallError {
    Rejected(String),
    Unavailable(String),
}

pub async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let app_env = crate::app_env::AppEnv::load();
    crate::app_env::warn_if_development(app_env);
    let practice_id = crate::required_practice_id()?;
    let database_url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://portal:portal@127.0.0.1:5432/portal".to_string());
    let records = PortalRecords::connect(&database_url)?;
    let messages = crate::messages::MessageStore::connect(&database_url)?;
    let appointments = crate::appointments::AppointmentStore::connect(&database_url)?;
    let key_store = crate::inbox_key_store_path()?;
    let inbox = crate::load_inbox_keys(&records, &key_store)?;
    let identity = crate::load_or_create_mls_identity(&key_store)?;
    let inbox_key_id = inbox.current_id().to_string();
    let inbox_public = inbox.current_public();
    let mut raw = records.load()?;
    if let Some(id) = publish_directory(&mut raw, &inbox_key_id, &inbox_public).await {
        raw["directoryPracticeId"] = json!(id);
        let _ = records.save(&raw);
    }
    let state = AppState {
        store: Arc::new(Mutex::new(Store {
            records,
            messages,
            appointments,
            raw,
            inbox_key_id,
            inbox_public,
            key_store: key_store.clone(),
            user_id: String::new(),
            processed_since_ack: 0,
            last_ack_check: unix_millis(),
        })),
    };
    let watched = state.store.clone();
    let relay_store = state.store.clone();
    let relay_practice = practice_id.clone();
    let relay_inbox = inbox.clone();
    let relay_signer = identity.signer;
    let relay_keys = key_store.clone();
    tokio::spawn(async move {
        watch_inbox(watched, practice_id, inbox).await;
    });
    tokio::spawn(async move {
        run_relay_queue(relay_store, relay_practice, relay_inbox, relay_signer, relay_keys).await;
    });
    let mut app = Router::new()
        .route("/health", get(health))
        .route("/v1/call", post(call))
        .route("/v1/devices/{device}/welcome", get(device_welcome))
        .route("/v1/groups/{group}/items", get(group_items).post(post_group_item))
        .fallback(not_found)
        .with_state(state);
    if app_env.allows_cors() {
        app = app.layer(middleware::from_fn(crate::app_env::development_cors));
    }
    let address = listen_address();
    let listener = tokio::net::TcpListener::bind(address).await?;
    eprintln!("portal listening on {address}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn publish_directory(raw: &mut Value, key_id: &str, public_key: &[u8; 32]) -> Option<String> {
    if raw["directoryPracticeId"].as_str().is_some() {
        return raw["directoryPracticeId"].as_str().map(str::to_string);
    }
    let Some(profile) = crate::directory::profile_from_office(raw, key_id, public_key) else {
        eprintln!("portal profile is incomplete, directory upload skipped");
        return None;
    };
    loop {
        match crate::directory::create_practice(&profile).await {
            Ok(id) => {
                eprintln!("portal registered {id} with the directory");
                return Some(id);
            }
            Err(err) if err.contains("directory returned 4") => {
                eprintln!("portal directory rejected the profile: {err}");
                return None;
            }
            Err(err) => eprintln!("portal waiting for directory: {err}"),
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    }
}

async fn sync_directory_profile(store: Arc<Mutex<Store>>) {
    let (existing_id, profile) = {
        let Ok(locked) = store.lock() else {
            return;
        };
        let profile = crate::directory::profile_from_office(&locked.raw, &locked.inbox_key_id, &locked.inbox_public);
        (locked.raw["directoryPracticeId"].as_str().map(str::to_string), profile)
    };
    let Some(profile) = profile else {
        return;
    };
    if let Some(id) = existing_id {
        if let Err(err) = crate::directory::update_practice(&id, &profile).await {
            eprintln!("portal directory update: {err}");
        }
        return;
    }
    match crate::directory::create_practice(&profile).await {
        Ok(id) => {
            if let Ok(mut locked) = store.lock() {
                locked.raw["directoryPracticeId"] = json!(id);
                let _ = locked.records.save(&locked.raw);
            }
        }
        Err(err) => eprintln!("portal directory create: {err}"),
    }
}

pub fn hex_key(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[derive(Deserialize)]
struct AfterQuery {
    after: Option<String>,
}

#[derive(Deserialize)]
struct ItemBody {
    message: String,
}

async fn watch_inbox(
    store: Arc<Mutex<Store>>,
    practice_id: String,
    inbox: crate::InboxKeys,
) {
    let client = crate::InboxClient::from_env();
    let mut cursor = 0i64;
    loop {
        let mailbox = store
            .lock()
            .ok()
            .and_then(|locked| locked.raw["directoryPracticeId"].as_str().map(str::to_string))
            .unwrap_or_else(|| practice_id.clone());
        match client.messages(&mailbox, cursor).await {
            Ok(messages) => {
                for message in messages {
                    cursor = message.id.max(cursor);
                    if let Ok(mut locked) = store.lock() {
                        if locked.ingest_pair(&inbox, &mailbox, &message.message) {
                            let _ = locked.records.save(&locked.raw);
                        }
                    }
                }
            }
            Err(error) => eprintln!("portal inbox: {error}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

async fn device_welcome(State(state): State<AppState>, Path(device): Path<String>) -> Response {
    let Ok(store) = state.store.lock() else {
        return json_response(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "portal is unavailable" }));
    };
    for request in store.requests() {
        let channel = &request["channel"];
        if request["status"].as_str() == Some("confirmed") && channel["device"].as_str() == Some(device.as_str()) {
            let office = &request["doctorsOffice"];
            let address = &office["address"];
            let formatted = format!(
                "{} {}, {} {}",
                address["street"].as_str().unwrap_or(""),
                address["streetNumber"].as_u64().unwrap_or(0),
                address["postalCode"].as_str().unwrap_or(""),
                address["city"].as_str().unwrap_or(""),
            );
            return json_response(StatusCode::OK, json!({
                "group": channel["group"].clone(),
                "epoch": channel["epoch"].clone(),
                "welcome": channel["welcome"].clone(),
                "practice": request["practiceId"].clone(),
                "name": office["name"].clone(),
                "address": formatted.trim(),
            }));
        }
    }
    json_response(StatusCode::NOT_FOUND, json!({ "error": "welcome was not found" }))
}

async fn group_items(
    State(state): State<AppState>,
    Path(group): Path<String>,
    Query(query): Query<AfterQuery>,
) -> Response {
    let Ok(store) = state.store.lock() else {
        return json_response(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "portal is unavailable" }));
    };
    let items = store.outbox(&group);
    let after = query.after.unwrap_or_default();
    let items = items
        .into_iter()
        .filter(|item| item["id"].as_str().unwrap_or("") > after.as_str())
        .collect::<Vec<_>>();
    json_response(StatusCode::OK, json!({ "items": items }))
}

async fn post_group_item(
    State(state): State<AppState>,
    Path(group): Path<String>,
    Json(body): Json<ItemBody>,
) -> Response {
    let Ok(mut store) = state.store.lock() else {
        return json_response(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": "portal is unavailable" }));
    };
    let cipher = match STANDARD.decode(body.message.trim()) {
        Ok(cipher) => cipher,
        Err(_) => return json_response(StatusCode::BAD_REQUEST, json!({ "error": "message cipher must be base64" })),
    };
    match store.receive_patient_message(&group, &cipher) {
        Ok(()) => {
            if let Err(message) = store.records.save(&store.raw) {
                return json_response(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": message }));
            }
            json_response(StatusCode::OK, json!({ "ok": true }))
        }
        Err(message) => json_response(StatusCode::BAD_REQUEST, json!({ "error": message })),
    }
}

async fn run_relay_queue(
    store: Arc<Mutex<Store>>,
    practice_id: String,
    inbox: crate::InboxKeys,
    signer: openmls_basic_credential::SignatureKeyPair,
    key_store: std::path::PathBuf,
) {
    let relay = crate::relay_http::RelayHttp::from_env();
    let identity = loop {
        match crate::load_or_register_relay_identity(&key_store, &relay).await {
            Ok(identity) => break identity,
            Err(err) => {
                eprintln!("portal relay identity: {err}");
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    };
    if let Ok(mut locked) = store.lock() {
        locked.user_id = hex_key(&identity.user_id);
    }
    let credential = loop {
        match crate::load_or_issue_mls_credential(&key_store, &relay, &identity, signer.public()).await {
            Ok(credential) => break credential,
            Err(err) => {
                eprintln!("portal mls credential: {err}");
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        }
    };
    let mut session = match crate::PracticeSession::open(practice_id, inbox, signer, credential) {
        Ok(session) => session,
        Err(err) => {
            eprintln!("portal mls: {err}");
            return;
        }
    };
    loop {
        if let Err(err) = deliver_group_jobs(&store, &mut session, &relay, &identity).await {
            eprintln!("portal group: {err}");
        }
        if let Err(err) = deliver_outgoing(&store, &mut session, &relay, &identity).await {
            eprintln!("portal outgoing: {err}");
        }
        if let Err(err) = collect_incoming(&store, &mut session, &relay, &identity).await {
            eprintln!("portal incoming: {err}");
        }
        if let Err(err) = process_appointments(&store).await {
            eprintln!("portal appointments: {err}");
        }
        if let Err(err) = send_due_acknowledgements(&store).await {
            eprintln!("portal acknowledgement: {err}");
        }
        if let Err(err) = deliver_outgoing(&store, &mut session, &relay, &identity).await {
            eprintln!("portal outgoing: {err}");
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

async fn deliver_group_jobs(
    store: &Arc<Mutex<Store>>,
    session: &mut crate::PracticeSession,
    relay: &crate::relay_http::RelayHttp,
    identity: &crate::RelayIdentity,
) -> Result<(), String> {
    let jobs = {
        let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        locked.raw["groupJobs"].as_array().cloned().unwrap_or_default()
    };
    for mut job in jobs {
        let request_id = job["requestId"].as_str().unwrap_or("").to_string();
        if request_id.is_empty() {
            continue;
        }
        if job["group"].as_str().unwrap_or("").is_empty() {
            let user_id = decode_hex(job["userId"].as_str().unwrap_or("")).map_err(|_| "user id is invalid".to_string())?;
            let user_id: [u8; 16] = user_id.try_into().map_err(|_| "user id is invalid".to_string())?;
            let key_package = STANDARD
                .decode(job["keyPackage"].as_str().unwrap_or("").trim())
                .map_err(|_| "key package is invalid".to_string())?;
            let created = relay.create_group(0, &identity.user_id).await?;
            let group_id: [u8; 16] = created.as_slice().try_into().map_err(|_| "group id is invalid".to_string())?;
            let admitted = session.admit(user_id, &key_package, group_id).map_err(|err| err.to_string())?;
            job["group"] = json!(hex_key(&admitted.group));
            job["epoch"] = json!(admitted.epoch);
            job["welcome"] = json!(STANDARD.encode(admitted.welcome));
            let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
            locked.replace_group_job(&request_id, &job);
            locked.records.save(&locked.raw).map_err(|err| err)?;
        }
        if job["delivered"].as_bool() != Some(true) {
            let group = decode_hex(job["group"].as_str().unwrap_or("")).map_err(|_| "group id is invalid".to_string())?;
            let user_id = decode_hex(job["userId"].as_str().unwrap_or("")).map_err(|_| "user id is invalid".to_string())?;
            let device = decode_hex(job["device"].as_str().unwrap_or("")).map_err(|_| "device id is invalid".to_string())?;
            let welcome = STANDARD
                .decode(job["welcome"].as_str().unwrap_or("").trim())
                .map_err(|_| "welcome is invalid".to_string())?;
            let epoch = job["epoch"].as_u64().unwrap_or(0);
            relay.add_member(&group, &user_id, epoch).await?;
            relay.post_welcome(&group, &device, epoch, &welcome).await?;
            job["delivered"] = json!(true);
            let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
            locked.replace_group_job(&request_id, &job);
            locked.records.save(&locked.raw)?;
        }
        let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        locked.finish_group_job(&request_id);
        locked.records.save(&locked.raw)?;
    }
    Ok(())
}

async fn deliver_outgoing(
    store: &Arc<Mutex<Store>>,
    session: &mut crate::PracticeSession,
    relay: &crate::relay_http::RelayHttp,
    identity: &crate::RelayIdentity,
) -> Result<(), String> {
    let jobs = {
        let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        locked.messages.pending()?
    };
    for job in jobs {
        let group = decode_hex(&job.group_id).unwrap_or_default();
        if job.id.is_empty() || group.len() != 16 {
            continue;
        }
        let sealed = if job.message_type == "acknowledgement" {
            let parsed: Value = serde_json::from_str(&job.payload).unwrap_or(Value::Null);
            match session.seal_acknowledgement(
                &group,
                parsed["acknowledgedFrom"].as_i64().unwrap_or(0),
                parsed["acknowledgedUntil"].as_i64().unwrap_or(0),
                parsed["status"].as_str().unwrap_or("processed"),
            ) {
                Ok(sealed) => sealed,
                Err(err) => {
                    eprintln!("portal seal: {err}");
                    continue;
                }
            }
        } else if job.message_type == "request" {
            let parsed: Value = serde_json::from_str(&job.payload).unwrap_or(Value::Null);
            match session.seal_request(
                &group,
                parsed["requestType"].as_str().unwrap_or("appointment"),
                parsed["requestId"].as_str().unwrap_or(""),
                parsed["requestSequenceNumber"].as_i64().unwrap_or(0),
                &parsed["command"],
            ) {
                Ok(sealed) => sealed,
                Err(err) => {
                    eprintln!("portal seal: {err}");
                    continue;
                }
            }
        } else {
            match session.seal_text(&group, &job.payload) {
                Ok(sealed) => sealed,
                Err(err) => {
                    eprintln!("portal seal: {err}");
                    continue;
                }
            }
        };
        let posted = relay.post_message(&sealed.group, identity, sealed.epoch, &sealed.message).await?;
        let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        let metadata = crate::messages::MetadataRow {
            group_id: job.group_id.clone(),
            sequence_number: posted.sequence_number,
            epoch: posted.epoch as i64,
            server_received_at: posted.server_received_at,
            received_at: unix_millis() as i64,
            send_at: job.created_at,
            sender_id: hex_key(&posted.sender),
            message_type: job.message_type.clone(),
        };
        if job.message_type == "acknowledgement" {
            let parsed: Value = serde_json::from_str(&job.payload).unwrap_or(Value::Null);
            locked.messages.save_acknowledgement(
                &metadata,
                parsed["acknowledgedFrom"].as_i64().unwrap_or(0),
                parsed["acknowledgedUntil"].as_i64().unwrap_or(0),
                &locked.user_id,
                parsed["status"].as_str().unwrap_or("processed"),
            )?;
        } else if job.message_type == "request" {
            let parsed: Value = serde_json::from_str(&job.payload).unwrap_or(Value::Null);
            locked.messages.save_metadata(&metadata)?;
            locked.appointments.save_request_message(&crate::appointments::RequestMessageRow {
                group_id: job.group_id.clone(),
                sequence_number: posted.sequence_number,
                request_type: parsed["requestType"].as_str().unwrap_or("appointment").to_string(),
                request_id: parsed["requestId"].as_str().unwrap_or("").to_string(),
                request_sequence_number: parsed["requestSequenceNumber"].as_i64().unwrap_or(0),
                command: parsed["command"].clone(),
                received_at: metadata.received_at,
                sender_id: metadata.sender_id.clone(),
            })?;
        } else {
            locked.messages.save_text(&metadata, &job.payload)?;
        }
        locked.messages.delete_pending(&job.id)?;
    }
    Ok(())
}

async fn collect_incoming(
    store: &Arc<Mutex<Store>>,
    session: &mut crate::PracticeSession,
    relay: &crate::relay_http::RelayHttp,
    identity: &crate::RelayIdentity,
) -> Result<(), String> {
    let cursor = {
        let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        locked.messages.relay_cursor()?
    };
    let items = relay.messages(&identity.device_id, cursor).await?;
    if items.is_empty() {
        return Ok(());
    }
    let mut next = cursor;
    for item in items {
        next = item.id;
        let group = hex_key(&item.group);
        let sender = hex_key(&item.sender);
        let received_at = unix_millis() as i64;
        match session.read_application(&item.group, &item.message) {
            Ok(ee2e_message_relay::ApplicationMessage::Text { text, send_at }) => {
                let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
                locked.messages.save_text(
                    &crate::messages::MetadataRow {
                        group_id: group.clone(),
                        sequence_number: item.sequence_number,
                        epoch: item.epoch as i64,
                        server_received_at: item.server_received_at,
                        received_at,
                        send_at: send_at as i64,
                        sender_id: sender,
                        message_type: "text".to_string(),
                    },
                    &text,
                )?;
                locked.note_incoming_preview(&group, &text);
                locked.processed_since_ack = locked.processed_since_ack.saturating_add(1);
                locked.records.save(&locked.raw)?;
            }
            Ok(ee2e_message_relay::ApplicationMessage::Request {
                request_type,
                request_id,
                request_sequence_number,
                command,
                send_at,
            }) => {
                let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
                locked.messages.save_metadata(&crate::messages::MetadataRow {
                    group_id: group.clone(),
                    sequence_number: item.sequence_number,
                    epoch: item.epoch as i64,
                    server_received_at: item.server_received_at,
                    received_at,
                    send_at: send_at as i64,
                    sender_id: sender.clone(),
                    message_type: "request".to_string(),
                })?;
                let preview = command.get("t").and_then(serde_json::Value::as_str).unwrap_or("request").to_string();
                locked.appointments.save_request_message(&crate::appointments::RequestMessageRow {
                    group_id: group.clone(),
                    sequence_number: item.sequence_number,
                    request_type,
                    request_id,
                    request_sequence_number,
                    command,
                    received_at,
                    sender_id: sender,
                })?;
                locked.note_incoming_preview(&group, &preview);
                locked.processed_since_ack = locked.processed_since_ack.saturating_add(1);
                locked.records.save(&locked.raw)?;
            }
            Ok(ee2e_message_relay::ApplicationMessage::Acknowledgement {
                acknowledged_from,
                acknowledged_until,
                status,
                send_at,
            }) => {
                let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
                locked.messages.save_acknowledgement(
                    &crate::messages::MetadataRow {
                        group_id: group,
                        sequence_number: item.sequence_number,
                        epoch: item.epoch as i64,
                        server_received_at: item.server_received_at,
                        received_at,
                        send_at: send_at as i64,
                        sender_id: sender.clone(),
                        message_type: "acknowledgement".to_string(),
                    },
                    acknowledged_from,
                    acknowledged_until,
                    &sender,
                    &status,
                )?;
                locked.processed_since_ack = locked.processed_since_ack.saturating_add(1);
            }
            Err(err) => {
                eprintln!("portal message: {err}");
                let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
                locked.messages.save_failed(&crate::messages::MetadataRow {
                    group_id: group,
                    sequence_number: item.sequence_number,
                    epoch: item.epoch as i64,
                    server_received_at: item.server_received_at,
                    received_at,
                    send_at: received_at,
                    sender_id: sender,
                    message_type: "text".to_string(),
                })?;
                drop(locked);
                let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
                locked.processed_since_ack = locked.processed_since_ack.saturating_add(1);
            }
        }
    }
    let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
    locked.messages.save_relay_cursor(next)?;
    Ok(())
}

async fn process_appointments(store: &Arc<Mutex<Store>>) -> Result<(), String> {
    let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
    locked.process_pending_appointments()?;
    locked.run_appointment_timers()?;
    Ok(())
}

async fn send_due_acknowledgements(store: &Arc<Mutex<Store>>) -> Result<(), String> {
    let due = {
        let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        let elapsed = unix_millis().saturating_sub(locked.last_ack_check);
        locked.processed_since_ack >= 100 || elapsed >= 60_000
    };
    if !due {
        return Ok(());
    }
    let groups = {
        let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        locked
            .conversations()
            .iter()
            .filter_map(|conversation| conversation["id"].as_str().map(str::to_string))
            .collect::<Vec<_>>()
    };
    for group_id in groups {
        let range = {
            let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
            let pending_ack = locked
                .messages
                .pending_for_group(&group_id)?
                .iter()
                .any(|row| row.message_type == "acknowledgement");
            if pending_ack {
                None
            } else {
                locked.messages.unacked_range(&group_id, &locked.user_id)?
            }
        };
        let Some((from, until, status)) = range else {
            continue;
        };
        let locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
        locked.messages.insert_pending(&crate::messages::OutgoingRow {
            id: format!("{:020}-ack-{}", unix_millis(), group_id),
            group_id,
            message_type: "acknowledgement".to_string(),
            payload: json!({
                "acknowledgedFrom": from,
                "acknowledgedUntil": until,
                "status": status,
            })
            .to_string(),
            cipher: String::new(),
            created_at: unix_millis() as i64,
            state: "pending".to_string(),
        })?;
    }
    let mut locked = store.lock().map_err(|_| "portal is unavailable".to_string())?;
    locked.processed_since_ack = 0;
    locked.last_ack_check = unix_millis();
    Ok(())
}

fn decode_hex(value: &str) -> Result<Vec<u8>, ()> {
    if value.len() % 2 != 0 {
        return Err(());
    }
    (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).map_err(|_| ()))
        .collect()
}

async fn health() -> &'static str {
    "ok"
}

async fn not_found() -> Response {
    json_response(StatusCode::NOT_FOUND, json!({ "error": "not found" }))
}

async fn call(State(state): State<AppState>, body: String) -> Response {
    let parsed = serde_json::from_str::<Value>(&body);
    let Ok(parsed) = parsed else {
        return json_response(StatusCode::BAD_REQUEST, json!({ "error": "invalid json" }));
    };
    let method = parsed.get("method").and_then(Value::as_str);
    let args = parsed.get("args").and_then(Value::as_array);
    let (Some(method), Some(args)) = (method, args) else {
        return json_response(StatusCode::BAD_REQUEST, json!({ "error": "unknown method" }));
    };
    let method = method.to_string();
    let args = args.clone();
    let sync_store = state.store.clone();
    let sync_method = method.clone();
    let joined = tokio::task::spawn_blocking(move || {
        let mut store = state
            .store
            .lock()
            .map_err(|_| CallError::Unavailable("portal is unavailable".to_string()))?;
        store.handle(&method, &args)
    })
    .await;
    if matches!(joined, Ok(Ok(_))) && matches!(sync_method.as_str(), "updateDoctorsOffice" | "completePracticeOnboarding") {
        tokio::spawn(sync_directory_profile(sync_store));
    }
    match joined {
        Ok(Ok(data)) => json_response(StatusCode::OK, json!({ "data": data })),
        Ok(Err(CallError::Rejected(message))) => json_response(StatusCode::BAD_REQUEST, json!({ "error": message })),
        Ok(Err(CallError::Unavailable(message))) => {
            json_response(StatusCode::INTERNAL_SERVER_ERROR, json!({ "error": message }))
        }
        Err(_) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "portal is unavailable" }),
        ),
    }
}

impl Store {
    fn handle(&mut self, method: &str, args: &[Value]) -> Result<Value, CallError> {
        let before = self.raw.clone();
        match self.dispatch(method, args) {
            Ok(data) => {
                if self.raw != before {
                    if let Err(message) = self.records.save(&self.raw) {
                        self.raw = before;
                        return Err(CallError::Unavailable(message));
                    }
                }
                Ok(data)
            }
            Err(message) => {
                self.raw = before;
                Err(CallError::Rejected(message))
            }
        }
    }

    fn dispatch(&mut self, method: &str, args: &[Value]) -> Result<Value, String> {
        self.refresh_today();
        match method {
            "fetchPracticePatients" => Ok(Value::Array(
                self.patients()
                    .iter()
                    .map(crate::identification::with_patient_identification)
                    .collect(),
            )),
            "createPracticePatient" => self.create_patient(object_arg(args, 0)?),
            "createPatientIdentificationCode" => self.create_patient_identification_code(object_arg(args, 0)?),
            "deletePracticePatient" => self.delete_patient(string_arg(args, 0)?),
            "setPracticePatientBlocked" => self.set_blocked(object_arg(args, 0)?),
            "fetchPracticeOverview" => self.overview(object_arg(args, 0)?),
            "fetchPracticeRequests" => self.practice_requests(object_arg(args, 0)?),
            "fetchPracticeRequest" => self.practice_request(object_arg(args, 0)?),
            "updatePatientRequestStatus" => self.update_request_status(object_arg(args, 0)?),
            "fetchDoctorsOffice" => self.doctors_office(object_arg(args, 0)?),
            "updateDoctorsOffice" => self.update_office(object_arg(args, 0)?),
            "fetchSpecializations" => self.specializations(object_arg(args, 0)?),
            "fetchPracticeOnboardingStatus" => Ok(json!({
                "hasDoctorsOffice": self.raw["onboarding"]["hasDoctorsOffice"].as_bool().unwrap_or(false),
            })),
            "fetchPracticeMyData" => self.my_data(),
            "completePracticeOnboarding" => self.complete_onboarding(object_arg(args, 0)?),
            "rolloverPracticeInboxKey" => self.rollover_inbox_key(),
            "fetchPracticeConversations" => Ok(Value::Array(self.conversations().clone())),
            "fetchPracticeConversation" => self.conversation(object_arg(args, 0)?),
            "fetchPracticeMessages" => self.messages(object_arg(args, 0)?),
            "markPracticeConversationRead" => self.mark_read(string_arg(args, 0)?),
            "sendPracticeMessage" => self.send_message(string_arg(args, 0)?, string_arg(args, 1)?),
            "applyAppointmentCommand" => self.apply_appointment_command(object_arg(args, 0)?),
            _ => Err("unknown method".to_string()),
        }
    }

    fn patients(&self) -> &Vec<Value> {
        self.raw["patients"].as_array().expect("patients")
    }

    fn conversations(&self) -> &Vec<Value> {
        self.raw["conversations"].as_array().expect("conversations")
    }

    fn create_patient(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let first_name = text(input, "firstName").trim().to_string();
        let last_name = text(input, "lastName").trim().to_string();
        let birth = text(input, "dateOfBirth").trim().to_string();
        if first_name.is_empty() || last_name.is_empty() || birth.is_empty() {
            return Err("Bitte Vorname, Nachname und Geburtsdatum angeben.".to_string());
        }
        let date_of_birth = tagged_iso_date(&birth)
            .ok_or_else(|| "Bitte Vorname, Nachname und Geburtsdatum angeben.".to_string())?;
        let count = self.patients().len();
        let insurance_number = (5_124_732 + count).to_string();
        let email = format!("{first_name}.{last_name}@mail.de")
            .to_lowercase()
            .replace(' ', "");
        let id = format!("patient-{}", unix_millis());
        let visit = tagged_local_parts(2025, 4, 24, 8, 33);
        let patient = json!({
            "id": id,
            "firstName": first_name,
            "lastName": last_name,
            "dateOfBirth": date_of_birth,
            "email": email,
            "phone": "",
            "insurance": {
                "insuranceProviderId": "techniker-krankenkasse",
                "insuranceNumber": insurance_number,
            },
            "medicationList": [],
            "lastVisit": visit,
            "lastChangedAt": visit,
            "lastChangedBy": "Max Mustermann",
            "insuranceCardCurrent": true,
            "blocked": false,
        });
        let patient = crate::identification::with_patient_identification(&patient);
        let patients = self.raw["patients"].as_array_mut().expect("patients");
        patients.insert(0, patient.clone());
        Ok(patient)
    }

    fn create_patient_identification_code(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let profile_id = text(input, "profileId").trim().to_string();
        let duration = text(input, "duration").trim();
        let seconds = crate::identification::duration_seconds(duration)
            .ok_or_else(|| "Bitte eine gültige Laufzeit wählen.".to_string())?;
        let patient = self
            .patients()
            .iter()
            .find(|patient| patient["id"].as_str() == Some(profile_id.as_str()))
            .cloned()
            .ok_or_else(|| "Profil nicht gefunden.".to_string())?;
        if patient["blocked"].as_bool() == Some(true) {
            return Err("Dieser Patient ist gesperrt.".to_string());
        }
        let doctor_id = self.raw["directoryPracticeId"]
            .as_str()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "Die Praxis ist im Verzeichnis nicht registriert.".to_string())?
            .to_string();
        let mut code = crate::identification::random_code();
        for _ in 0..8 {
            if !self.records.identification_code_exists(&code)? {
                break;
            }
            code = crate::identification::random_code();
        }
        if self.records.identification_code_exists(&code)? {
            return Err("Der Identifikationscode konnte nicht erzeugt werden.".to_string());
        }
        let expires_at = crate::identification::expires_at(seconds);
        self.records.insert_identification_code(&code, &profile_id, expires_at)?;
        Ok(json!({
            "code": code,
            "expiresAt": { "$date": expires_at.to_rfc3339_opts(SecondsFormat::Millis, true) },
            "doctorId": doctor_id,
        }))
    }

    fn delete_patient(&mut self, profile_id: &str) -> Result<Value, String> {
        let patients = self.raw["patients"].as_array_mut().expect("patients");
        let before = patients.len();
        patients.retain(|patient| patient["id"].as_str() != Some(profile_id));
        if patients.len() == before {
            return Err("Profil nicht gefunden.".to_string());
        }
        Ok(Value::Null)
    }

    fn set_blocked(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let profile_id = text(input, "profileId");
        let blocked = input.get("blocked").and_then(Value::as_bool).unwrap_or(false);
        let patients = self.raw["patients"].as_array_mut().expect("patients");
        let patient = patients
            .iter_mut()
            .find(|patient| patient["id"].as_str() == Some(profile_id));
        let Some(patient) = patient else {
            return Err("Profil nicht gefunden.".to_string());
        };
        patient["blocked"] = json!(blocked);
        Ok(crate::identification::with_patient_identification(patient))
    }

    fn practice_requests(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let office_id = text(input, "officeId");
        self.require_office(office_id)?;
        let kind = optional_text(input, "kind");
        let status = optional_text(input, "status");
        let requests = self
            .listed_requests()?
            .into_iter()
            .filter(|request| request["doctorsOffice"]["id"].as_str() == Some(office_id))
            .filter(|request| kind.is_none() || request["kind"].as_str() == kind)
            .filter(|request| status.is_none() || request["status"].as_str() == status)
            .collect::<Vec<_>>();
        Ok(Value::Array(requests))
    }

    fn practice_request(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let id = text(input, "id");
        self.listed_requests()?
            .into_iter()
            .find(|request| request["id"].as_str() == Some(id))
            .ok_or_else(|| "Anfrage nicht gefunden.".to_string())
    }

    fn update_request_status(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let id = text(input, "id").to_string();
        let kind = text(input, "kind").to_string();
        let status = text(input, "status").to_string();
        let current = self
            .requests()
            .into_iter()
            .find(|request| request["id"].as_str() == Some(id.as_str()))
            .ok_or_else(|| missing_request(&kind))?;
        let from = current["status"].as_str().unwrap_or("").to_string();
        if !can_transition(&kind, &from, &status) {
            return Err("Dieser Statuswechsel ist nicht möglich.".to_string());
        }
        if kind == "chat" && status == "confirmed" {
            self.accept_chat_request(input, &id)?;
        }
        if let Some(requests) = self.raw["requests"].as_array_mut() {
            for request in requests {
                if request["id"].as_str() == Some(id.as_str()) {
                    request["status"] = json!(status);
                }
            }
        }
        self.practice_request(&Map::from_iter([("id".to_string(), json!(id))]))
    }

    fn accept_chat_request(&mut self, input: &Map<String, Value>, request_id: &str) -> Result<(), String> {
        let mut lookup = Map::new();
        lookup.insert("id".to_string(), json!(request_id));
        let current = self.practice_request(&lookup)?;
        let chosen = optional_text(input, "profileId").unwrap_or("");
        let patient = if chosen == "new" {
            self.create_patient_from_chat(&current)?
        } else if chosen.is_empty() {
            crate::identification::unknown_patient(&current["identification"])
        } else {
            self.patients()
                .iter()
                .find(|patient| patient["id"].as_str() == Some(chosen))
                .cloned()
                .ok_or_else(|| "Profil nicht gefunden.".to_string())?
        };
        let preview = current["message"]
            .as_str()
            .filter(|message| !message.trim().is_empty())
            .unwrap_or_else(|| current["title"].as_str().unwrap_or(""))
            .to_string();
        let user_id = current["userId"].as_str().unwrap_or("").to_string();
        let device = current["device"].as_str().unwrap_or("").to_string();
        let key_package = current["keyPackage"].as_str().unwrap_or("").to_string();
        if user_id.len() != 32 || device.len() != 32 || key_package.is_empty() {
            return Err("Das Schlüsselpaket fehlt.".to_string());
        }
        self.attach_request_patient(request_id, &patient);
        self.enqueue_group_job(request_id, &user_id, &device, &key_package, &preview, &patient);
        Ok(())
    }

    fn enqueue_group_job(&mut self, request_id: &str, user_id: &str, device: &str, key_package: &str, preview: &str, patient: &Value) {
        if !self.raw.get("groupJobs").is_some_and(Value::is_array) {
            self.raw["groupJobs"] = json!([]);
        }
        let jobs = self.raw["groupJobs"].as_array_mut().expect("group jobs");
        if jobs.iter().any(|job| job["requestId"].as_str() == Some(request_id)) {
            return;
        }
        jobs.push(json!({
            "requestId": request_id,
            "userId": user_id,
            "device": device,
            "keyPackage": key_package,
            "preview": preview,
            "patient": patient,
            "group": "",
            "epoch": 0,
            "welcome": "",
            "delivered": false,
        }));
    }

    fn create_patient_from_chat(&mut self, request: &Value) -> Result<Value, String> {
        let personal = &request["identification"]["personalInformation"];
        let first_name = personal["firstName"]
            .as_str()
            .or_else(|| request["firstName"].as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let last_name = personal["lastName"]
            .as_str()
            .or_else(|| request["lastName"].as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let date_of_birth = if personal["birthDate"].is_null() {
            request["dateOfBirth"].clone()
        } else {
            personal["birthDate"].clone()
        };
        if first_name.is_empty() || last_name.is_empty() || date_key(&date_of_birth).is_empty() {
            return Err("Bitte Vorname, Nachname und Geburtsdatum angeben.".to_string());
        }
        let count = self.patients().len();
        let insurance_number = (5_124_732 + count).to_string();
        let email = format!("{first_name}.{last_name}@mail.de")
            .to_lowercase()
            .replace(' ', "");
        let id = format!("patient-{}", unix_millis());
        let visit = tagged_now();
        let patient = json!({
            "id": id,
            "firstName": first_name,
            "lastName": last_name,
            "dateOfBirth": date_of_birth,
            "email": email,
            "phone": "",
            "insurance": {
                "insuranceProviderId": "techniker-krankenkasse",
                "insuranceNumber": insurance_number,
            },
            "medicationList": [],
            "lastVisit": visit,
            "lastChangedAt": visit,
            "lastChangedBy": "Max Mustermann",
            "insuranceCardCurrent": true,
            "blocked": false,
        });
        let patient = crate::identification::with_patient_identification(&patient);
        let patients = self.raw["patients"].as_array_mut().expect("patients");
        patients.insert(0, patient.clone());
        Ok(patient)
    }

    fn ensure_conversation(&mut self, patient: &Value, preview: &str, channel: &Value) {
        let profile_id = patient["id"].as_str().unwrap_or("").to_string();
        let conversation_id = channel["group"].as_str().unwrap_or("").to_string();
        if conversation_id.is_empty() {
            return;
        }
        let exists = self.conversations().iter().any(|conversation| {
            conversation["id"].as_str() == Some(conversation_id.as_str())
        });
        if exists {
            return;
        }
        let name = {
            let named = patient_name(patient).trim().to_string();
            if named.is_empty() {
                "Unknown patient".to_string()
            } else {
                named
            }
        };
        let time = tagged_now();
        let message_id = format!("practice-msg-{conversation_id}-open");
        let preview_text = preview.trim().to_string();
        self.raw["conversations"]
            .as_array_mut()
            .expect("conversations")
            .insert(0, json!({
                "id": conversation_id,
                "channel": channel,
                "user": {
                    "id": profile_id,
                    "name": name,
                    "status": "offline",
                },
                "lastMessage": {
                    "id": message_id,
                    "preview": preview_text,
                    "time": time,
                    "direction": "incoming",
                    "status": "received",
                },
                "unreadCount": 1,
            }));
        let welcome = "Willkommen. Sie können jetzt Nachrichten senden.";
        let welcome_id = format!("practice-msg-{conversation_id}-welcome");
        if let Some(conversation) = self
            .raw["conversations"]
            .as_array_mut()
            .and_then(|conversations| conversations.iter_mut().find(|conversation| conversation["id"].as_str() == Some(conversation_id.as_str())))
        {
            conversation["lastMessage"] = json!({
                "id": welcome_id,
                "preview": welcome,
                "time": time,
                "direction": "outgoing",
                "status": "sent",
            });
            conversation["unreadCount"] = json!(1);
        }
        let epoch = channel["epoch"].as_i64().unwrap_or(0);
        let patient_user_id = channel["userId"].as_str().unwrap_or("").to_string();
        let now = unix_millis() as i64;
        let _ = self.messages.save_text(
            &crate::messages::MetadataRow {
                group_id: conversation_id.clone(),
                sequence_number: 0,
                epoch,
                server_received_at: now,
                received_at: now,
                send_at: now,
                sender_id: patient_user_id.clone(),
                message_type: "text".to_string(),
            },
            &preview_text,
        );
        let _ = self.messages.remember_members(
            &conversation_id,
            epoch,
            &[self.user_id.clone(), patient_user_id],
        );
        self.queue_outgoing(&conversation_id, welcome);
    }

    fn attach_request_patient(&mut self, request_id: &str, patient: &Value) {
        let summary = json!({
            "id": patient["id"].clone(),
            "firstName": patient["firstName"].clone(),
            "lastName": patient["lastName"].clone(),
            "dateOfBirth": patient["dateOfBirth"].clone(),
        });
        let profile_id = patient["id"].clone();
        if let Some(requests) = self.raw["requests"].as_array_mut() {
            for request in requests {
                if request["id"].as_str() == Some(request_id) {
                    request["profileId"] = profile_id.clone();
                    request["patient"] = summary.clone();
                }
            }
        }
    }

    fn doctors_office(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let id = text(input, "id");
        self.require_office(id)
    }

    fn update_office(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let office_id = text(input, "officeId").to_string();
        let patch = input
            .get("input")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        self.require_office(&office_id)?;
        self.patch_office(&office_id, &patch);
        self.sync_request_offices();
        self.require_office(&office_id)
    }

    fn patch_office(&mut self, office_id: &str, patch: &Map<String, Value>) {
        let existing_ids = self.raw["offices"]
            .as_array()
            .and_then(|offices| offices.iter().find(|office| office["id"].as_str() == Some(office_id)))
            .and_then(|office| office["specializationIds"].as_array())
            .cloned()
            .unwrap_or_default();
        let next_ids = patch
            .get("specializationIds")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(|id| json!(id))
                    .collect::<Vec<_>>()
            })
            .filter(|ids| !ids.is_empty())
            .unwrap_or(existing_ids);
        let Some(offices) = self.raw["offices"].as_array_mut() else {
            return;
        };
        let Some(office) = offices.iter_mut().find(|office| office["id"].as_str() == Some(office_id)) else {
            return;
        };
        copy_if_present(office, patch, "name");
        copy_if_present(office, patch, "phoneNumber");
        copy_if_present(office, patch, "faxNumber");
        copy_if_present(office, patch, "websiteUrl");
        copy_if_present(office, patch, "address");
        copy_if_present(office, patch, "openingHours");
        if patch.contains_key("imageUri") {
            let image = patch["imageUri"].as_str().unwrap_or("").trim().to_string();
            if image.is_empty() {
                office.as_object_mut().expect("office").remove("imageUri");
            } else {
                office["imageUri"] = json!(image);
            }
        }
        if patch.contains_key("specializationIds") && !next_ids.is_empty() {
            office["specializationIds"] = json!(next_ids);
        }
        if let Some(object) = office.as_object_mut() {
            object.remove("specialization");
        }
        if patch.contains_key("onlineServices") {
            merge_object(office, "onlineServices", &patch["onlineServices"]);
            let orders = office["onlineServices"]["orderPrescriptions"].as_bool().unwrap_or(false);
            if !orders {
                office["onlineServices"]["shipPrescriptionByMail"] = json!(false);
            }
        }
        if patch.contains_key("emailNotifications") {
            merge_object(office, "emailNotifications", &patch["emailNotifications"]);
        }
        if patch.contains_key("openingHoursNote") {
            office["openingHoursNote"] = patch["openingHoursNote"].clone();
        }
        if patch.contains_key("temporaryNotifications") {
            merge_object(office, "temporaryNotifications", &patch["temporaryNotifications"]);
        }
        if patch.contains_key("services") {
            office["services"] = patch["services"].clone();
        }
    }

    fn sync_request_offices(&mut self) {
        let offices = self.raw["offices"].clone();
        let Some(requests) = self.raw["requests"].as_array_mut() else {
            return;
        };
        for request in requests {
            let office_id = request["doctorsOffice"]["id"].as_str().unwrap_or("");
            if let Some(office) = offices.as_array().and_then(|items| {
                items.iter().find(|office| office["id"].as_str() == Some(office_id))
            }) {
                request["doctorsOffice"] = office.clone();
            }
        }
    }

    fn specializations(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let query = optional_text(input, "search")
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let items = self.raw["specializations"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| {
                query.is_empty()
                    || item["id"]
                        .as_str()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&query)
                    || item["label"]
                        .as_str()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&query)
            })
            .collect::<Vec<_>>();
        Ok(Value::Array(items))
    }

    fn my_data(&self) -> Result<Value, String> {
        let office_id = self.raw["defaultOfficeId"].as_str().unwrap_or("office-moser");
        let office = self.require_office(office_id)?;
        Ok(json!({
            "name": office["name"].clone(),
            "address": office["address"].clone(),
            "doctorId": self.raw["directoryPracticeId"].as_str().filter(|value| !value.is_empty()),
        }))
    }

    fn rollover_inbox_key(&mut self) -> Result<Value, String> {
        let (key_id, public_key) = crate::rotate_inbox_key(&self.records, &self.key_store)
            .map_err(|err| err.to_string())?;
        self.inbox_key_id = key_id.clone();
        self.inbox_public = public_key;
        if let Some(id) = self.raw["directoryPracticeId"].as_str().map(str::to_string) {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    if let Err(err) = crate::directory::rollover_practice(&id, &key_id, &public_key).await {
                        eprintln!("portal directory rollover: {err}");
                    }
                });
            }
        }
        Ok(json!({ "keyId": self.inbox_key_id }))
    }

    fn complete_onboarding(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let office_id = self.raw["defaultOfficeId"].as_str().unwrap_or("office-moser").to_string();
        let details = input.get("input").cloned().unwrap_or(Value::Null);
        let mut patch = Map::new();
        if let Some(name) = details.get("name") {
            patch.insert("name".to_string(), name.clone());
        }
        if let Some(address) = details.get("address") {
            patch.insert("address".to_string(), address.clone());
        }
        if let Some(ids) = details.get("specializationIds") {
            patch.insert("specializationIds".to_string(), ids.clone());
        }
        let mut wrapped = Map::new();
        wrapped.insert("officeId".to_string(), json!(office_id));
        wrapped.insert("input".to_string(), Value::Object(patch));
        let office = self.update_office(&wrapped)?;
        self.raw["onboarding"]["hasDoctorsOffice"] = json!(true);
        Ok(office)
    }

    fn conversation(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let conversation_id = text(input, "conversationId");
        self.conversations()
            .iter()
            .find(|conversation| conversation["id"].as_str() == Some(conversation_id))
            .cloned()
            .ok_or_else(|| "Unterhaltung nicht gefunden.".to_string())
    }

    fn messages(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let conversation_id = text(input, "conversationId");
        self.require_conversation(conversation_id)?;
        self.thread_messages(conversation_id)
    }

    fn mark_read(&mut self, conversation_id: &str) -> Result<Value, String> {
        self.require_conversation(conversation_id)?;
        let conversations = self.raw["conversations"].as_array_mut().expect("conversations");
        for conversation in conversations {
            if conversation["id"].as_str() == Some(conversation_id) {
                conversation["unreadCount"] = json!(0);
            }
        }
        self.messages.mark_readable_read(conversation_id, &self.user_id)?;
        Ok(Value::Array(self.conversations().clone()))
    }

    fn send_message(&mut self, conversation_id: &str, body: &str) -> Result<Value, String> {
        self.require_conversation(conversation_id)?;
        let id = format!("practice-msg-local-{}", unix_millis());
        let time = tagged_now();
        self.queue_outgoing(conversation_id, body);
        let sent = self.thread_messages(conversation_id)?;
        let conversations = self.raw["conversations"].as_array_mut().expect("conversations");
        for conversation in conversations {
            if conversation["id"].as_str() == Some(conversation_id) {
                conversation["unreadCount"] = json!(0);
                conversation["lastMessage"] = json!({
                    "id": id,
                    "preview": body,
                    "time": time,
                    "direction": "outgoing",
                    "status": "sent",
                });
            }
        }
        Ok(sent)
    }

    fn overview(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let office_id = text(input, "officeId");
        let office = self.require_office(office_id)?;
        let patients = self.patients().clone();
        let insurers = self.raw["insurers"].clone();
        let requests = self
            .listed_requests()
            .unwrap_or_default()
            .into_iter()
            .filter(|request| request["doctorsOffice"]["id"].as_str() == Some(office_id))
            .collect::<Vec<_>>();
        let open = requests
            .iter()
            .filter(|request| is_open(request["status"].as_str().unwrap_or("")))
            .collect::<Vec<_>>();
        let today = today_string();
        let mut today_appointments_gkv = 0;
        let mut today_appointments_pkv = 0;
        let mut sick_notes = 0;
        let mut open_appointments_without_sick_note = 0;
        let roster = self.raw["todayRoster"].as_array().cloned().unwrap_or_default();
        for item in &roster {
            if item.get("listed").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let profile_id = item["profileId"].as_str().unwrap_or("");
            let insurance_type = patients
                .iter()
                .find(|patient| patient["id"].as_str() == Some(profile_id))
                .map(|patient| insurance_kind(patient, &insurers))
                .unwrap_or("public");
            if insurance_type == "private" {
                today_appointments_pkv += 1;
            } else {
                today_appointments_gkv += 1;
            }
            if item.get("sickNote").and_then(Value::as_str).is_some_and(|note| !note.is_empty()) {
                sick_notes += 1;
            } else {
                open_appointments_without_sick_note += 1;
            }
        }
        let mut today_appointments = requests
            .iter()
            .filter(|request| {
                request["kind"].as_str() == Some("appointment") && request["date"].as_str() == Some(today.as_str())
            })
            .cloned()
            .collect::<Vec<_>>();
        today_appointments.sort_by(|left, right| {
            left["time"].as_str().unwrap_or("").cmp(right["time"].as_str().unwrap_or(""))
        });
        let today_appointments = today_appointments
            .into_iter()
            .map(|request| {
                let profile_id = request["profileId"].as_str().unwrap_or("");
                let patient = patients.iter().find(|patient| patient["id"].as_str() == Some(profile_id));
                json!({
                    "id": request["id"].clone(),
                    "time": request["time"].clone(),
                    "date": request["date"].clone(),
                    "patientName": patient.map(patient_name).unwrap_or_default(),
                    "insuranceLabel": patient.map(|item| insurance_label(item, &insurers)).unwrap_or_default(),
                    "reason": request["note"].clone(),
                })
            })
            .collect::<Vec<_>>();
        let start = start_of_today();
        let unread_chat_count = self.conversations().iter().map(unread_count).sum::<u64>();
        let overdue_message_count = self
            .conversations()
            .iter()
            .filter(|conversation| unread_count(conversation) > 0)
            .filter(|conversation| {
                tagged_time(&conversation["lastMessage"]["time"]).is_some_and(|time| time < start)
            })
            .count();
        let mut recent = self.conversations().clone();
        recent.sort_by(|left, right| {
            let right_time = tagged_time(&right["lastMessage"]["time"]).unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
            let left_time = tagged_time(&left["lastMessage"]["time"]).unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
            right_time.cmp(&left_time)
        });
        let recent_messages = recent
            .into_iter()
            .take(6)
            .map(|conversation| {
                let profile_id = conversation["user"]["id"].as_str().unwrap_or("");
                let patient = patients.iter().find(|patient| patient["id"].as_str() == Some(profile_id));
                json!({
                    "conversationId": conversation["id"].clone(),
                    "patientName": conversation["user"]["name"].clone(),
                    "insuranceLabel": patient.map(|item| insurance_label(item, &insurers)).unwrap_or_default(),
                    "preview": conversation["lastMessage"]["preview"].clone(),
                    "time": conversation["lastMessage"]["time"].clone(),
                })
            })
            .collect::<Vec<_>>();
        let recent_requests = requests.iter().take(5).cloned().collect::<Vec<_>>();
        Ok(json!({
            "office": office,
            "requestCount": requests.len(),
            "openAppointments": open.iter().filter(|request| request["kind"].as_str() == Some("appointment")).count(),
            "openPrescriptions": open.iter().filter(|request| request["kind"].as_str() == Some("prescription")).count(),
            "openReferrals": open.iter().filter(|request| request["kind"].as_str() == Some("referral")).count(),
            "patientCount": self.patients().len(),
            "overdueMessageCount": overdue_message_count,
            "unreadChatCount": unread_chat_count,
            "todayAppointmentsGkv": today_appointments_gkv,
            "todayAppointmentsPkv": today_appointments_pkv,
            "requestDistribution": {
                "sickNotes": sick_notes,
                "referrals": open.iter().filter(|request| request["kind"].as_str() == Some("referral")).count(),
                "appointments": open_appointments_without_sick_note,
            },
            "todayAppointments": today_appointments,
            "recentMessages": recent_messages,
            "recentRequests": recent_requests,
        }))
    }

    fn refresh_today(&mut self) {
        let today = today_string();
        let roster_ids = self
            .raw["todayRoster"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| item.get("listed").and_then(Value::as_bool) != Some(false))
            .filter_map(|item| item["id"].as_str().map(ToOwned::to_owned))
            .collect::<Vec<_>>();
        let Some(requests) = self.raw["requests"].as_array_mut() else {
            return;
        };
        for request in requests {
            let id = request["id"].as_str().unwrap_or("");
            if roster_ids.iter().any(|roster_id| roster_id == id) {
                request["date"] = json!(today);
            }
        }
    }

    fn requests(&self) -> Vec<Value> {
        self.raw["requests"].as_array().cloned().unwrap_or_default()
    }

    fn require_office(&self, office_id: &str) -> Result<Value, String> {
        self.raw["offices"]
            .as_array()
            .and_then(|offices| offices.iter().find(|office| office["id"].as_str() == Some(office_id)))
            .cloned()
            .ok_or_else(|| "Arztpraxis nicht gefunden.".to_string())
    }

    fn ingest_pair(&mut self, inbox: &crate::InboxKeys, practice_id: &str, message: &inbox_server::InboxEncryptedMessage) -> bool {
        let Ok(opened) = inbox.open(message) else {
            return false;
        };
        if opened.t != "pair" {
            return false;
        }
        let user_id = hex_key(&opened.user_id);
        let device = hex_key(&opened.device);
        let request_id = hex_key(&opened.id);
        if self.requests().iter().any(|request| request["id"].as_str() == Some(request_id.as_str())) {
            return false;
        }
        if !opened.identification.is_valid() {
            return false;
        }
        let office_id = self.raw["defaultOfficeId"].as_str().unwrap_or("office-moser").to_string();
        let identification = crate::identification::identification_json(&opened.identification);
        let (first_name, last_name, birth) = crate::identification::display_fields(&opened.identification);
        let patient = crate::identification::unknown_patient(&identification);
        let Some(office) = self.raw["offices"]
            .as_array()
            .and_then(|offices| offices.iter().find(|office| office["id"].as_str() == Some(office_id.as_str())))
            .cloned()
        else {
            return false;
        };
        if !self.raw["requests"].is_array() {
            self.raw["requests"] = json!([]);
        }
        self.raw["requests"].as_array_mut().expect("requests").push(json!({
            "id": request_id,
            "kind": "chat",
            "status": "requested",
            "title": "chatRequest",
            "profileId": "",
            "message": opened.text,
            "firstName": first_name,
            "lastName": last_name,
            "dateOfBirth": birth,
            "identification": identification,
            "userId": user_id,
            "device": device,
            "keyPackage": STANDARD.encode(&opened.kp),
            "practiceId": practice_id,
            "doctorsOffice": office,
            "patient": patient,
        }));
        if let Some(code) = opened.identification.patient_code.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
            if let Some(patient_id) = self.usable_identification_patient(code) {
                let mut accept = Map::new();
                accept.insert("profileId".to_string(), json!(patient_id));
                if self.accept_chat_request(&accept, &request_id).is_ok() {
                    let _ = self.records.mark_identification_code_used(code);
                    if let Some(requests) = self.raw["requests"].as_array_mut() {
                        for request in requests {
                            if request["id"].as_str() == Some(request_id.as_str()) {
                                request["status"] = json!("confirmed");
                            }
                        }
                    }
                }
            }
        }
        true
    }

    fn usable_identification_patient(&self, code: &str) -> Option<String> {
        let stored = self.records.identification_code(code).ok().flatten()?;
        if stored.used_at.is_some() || stored.expires_at <= Utc::now() {
            return None;
        }
        let patient = self
            .patients()
            .iter()
            .find(|patient| patient["id"].as_str() == Some(stored.patient_id.as_str()))?;
        if patient["blocked"].as_bool() == Some(true) {
            return None;
        }
        Some(stored.patient_id)
    }

    fn process_pending_appointments(&mut self) -> Result<(), String> {
        let pending = self.appointments.pending_patient_requests(&self.user_id)?;
        for item in pending {
            self.handle_patient_appointment(&item)?;
        }
        Ok(())
    }

    fn handle_patient_appointment(&mut self, item: &crate::appointments::RequestMessageRow) -> Result<(), String> {
        let command = crate::appointments::visible_command(&item.command);
        if item.request_type != "appointment" {
            self.appointments.mark_handled(&item.group_id, item.sequence_number)?;
            return Ok(());
        }
        if !self.sender_is_conversation_patient(&item.group_id, &item.sender_id) {
            self.queue_appointment_event(
                &item.group_id,
                &item.request_id,
                item.request_sequence_number,
                &json!({ "t": "appt.conflict", "reason": "sender is not the conversation patient" }),
            );
            self.appointments.mark_handled(&item.group_id, item.sequence_number)?;
            return Ok(());
        }
        let current = self.appointments.load_case(&item.request_id)?;
        if !crate::appointments::can_send_sequence(current.as_ref(), item.request_sequence_number, &command) {
            self.queue_appointment_event(
                &item.group_id,
                &item.request_id,
                current.as_ref().map(|case| case.request_sequence_number).unwrap_or(0),
                &json!({ "t": "appt.conflict", "reason": "stale request sequence" }),
            );
            self.appointments.mark_handled(&item.group_id, item.sequence_number)?;
            return Ok(());
        }
        let mut case = current.unwrap_or_else(|| crate::appointments::empty_case(&item.request_id, &item.group_id));
        case.group_id = item.group_id.clone();
        let now = unix_millis() as i64;
        let appointments = self.appointments.clone();
        let request_id = item.request_id.clone();
        let applied = crate::appointments::apply_command(
            &case,
            &command,
            crate::appointments::Actor::Patient,
            now,
            &|start, duration| appointments.slot_free(start, duration, &request_id).unwrap_or(false),
        );
        match applied {
            Ok(ok) => {
                self.appointments.save_case(&ok.next)?;
                self.queue_appointment_event(
                    &item.group_id,
                    &item.request_id,
                    ok.next.request_sequence_number,
                    &command,
                );
            }
            Err(reason) => {
                self.queue_appointment_event(
                    &item.group_id,
                    &item.request_id,
                    case.request_sequence_number,
                    &json!({ "t": "appt.conflict", "reason": reason }),
                );
            }
        }
        self.appointments.mark_handled(&item.group_id, item.sequence_number)?;
        Ok(())
    }

    fn apply_appointment_command(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let command = input.get("command").cloned().unwrap_or(Value::Null);
        let request_id = optional_text(input, "id")
            .map(str::to_string)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(new_appointment_id);
        let group_id = optional_text(input, "groupId").unwrap_or("").to_string();
        let current = self.appointments.load_case(&request_id)?;
        let group = if group_id.is_empty() {
            current.as_ref().map(|case| case.group_id.clone()).unwrap_or_default()
        } else {
            group_id
        };
        if group.is_empty() {
            return Err("Die Unterhaltung fehlt.".to_string());
        }
        let sequence = input
            .get("requestSequenceNumber")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| current.as_ref().map(|case| case.request_sequence_number).unwrap_or(0));
        if current.is_none() && sequence != 0 {
            return Err("Der Termin wurde nicht gefunden.".to_string());
        }
        if let Some(case) = current.as_ref() {
            if sequence != 0 && sequence != case.request_sequence_number && crate::appointments::command_type(&command) != "appt.cancel" {
                return Err("Dieser Statuswechsel ist nicht möglich.".to_string());
            }
        }
        let mut case = current.unwrap_or_else(|| crate::appointments::empty_case(&request_id, &group));
        case.group_id = group.clone();
        let now = unix_millis() as i64;
        let appointments = self.appointments.clone();
        let ignore = request_id.clone();
        let applied = crate::appointments::apply_command(
            &case,
            &command,
            crate::appointments::Actor::Practice,
            now,
            &|start, duration| appointments.slot_free(start, duration, &ignore).unwrap_or(false),
        )
        .map_err(|reason| reason)?;
        self.appointments.save_case(&applied.next)?;
        self.queue_appointment_event(&group, &request_id, applied.next.request_sequence_number, &command);
        self.practice_request(&Map::from_iter([("id".to_string(), json!(request_id))]))
    }

    fn run_appointment_timers(&mut self) -> Result<(), String> {
        let now = unix_millis() as i64;
        for case in self.appointments.list_cases()? {
            let Some(command) = crate::appointments::due_timer(&case, now) else {
                continue;
            };
            let appointments = self.appointments.clone();
            let ignore = case.id.clone();
            let applied = crate::appointments::apply_command(
                &case,
                &command,
                crate::appointments::Actor::Timer,
                now,
                &|start, duration| appointments.slot_free(start, duration, &ignore).unwrap_or(false),
            );
            if let Ok(ok) = applied {
                self.appointments.save_case(&ok.next)?;
                self.queue_appointment_event(&case.group_id, &case.id, ok.next.request_sequence_number, &command);
            }
        }
        Ok(())
    }

    fn queue_appointment_event(&mut self, group_id: &str, request_id: &str, sequence: i64, command: &Value) {
        let id = format!("{:020}-{}-{}", unix_millis(), group_id, request_id);
        let payload = json!({
            "requestType": "appointment",
            "requestId": request_id,
            "requestSequenceNumber": sequence,
            "command": command,
        });
        let _ = self.messages.insert_pending(&crate::messages::OutgoingRow {
            id: id.clone(),
            group_id: group_id.to_string(),
            message_type: "request".to_string(),
            payload: payload.to_string(),
            cipher: String::new(),
            created_at: unix_millis() as i64,
            state: "pending".to_string(),
        });
        let preview = command.get("t").and_then(Value::as_str).unwrap_or("request");
        let time = tagged_now();
        if let Some(conversations) = self.raw["conversations"].as_array_mut() {
            for conversation in conversations {
                if conversation["id"].as_str() == Some(group_id) {
                    conversation["lastMessage"] = json!({
                        "id": id,
                        "preview": preview,
                        "time": time,
                        "direction": "outgoing",
                        "status": "sent",
                    });
                }
            }
        }
    }

    fn sender_is_conversation_patient(&self, group_id: &str, sender_id: &str) -> bool {
        self.conversations().iter().any(|conversation| {
            conversation["id"].as_str() == Some(group_id)
                && conversation["channel"]["userId"].as_str() == Some(sender_id)
        })
    }

    fn listed_requests(&self) -> Result<Vec<Value>, String> {
        let mut requests = self
            .requests()
            .into_iter()
            .filter(|request| request["kind"].as_str() != Some("appointment"))
            .map(|request| {
                if request["kind"].as_str() != Some("chat") {
                    return request;
                }
                let mut next = request;
                if next["identification"].is_null() {
                    next["identification"] = json!({
                        "personalInformation": {
                            "firstName": next["firstName"].clone(),
                            "lastName": next["lastName"].clone(),
                            "birthDate": next["dateOfBirth"].clone(),
                        }
                    });
                }
                next
            })
            .collect::<Vec<_>>();
        for case in self.appointments.list_cases()? {
            if let Some(request) = self.appointment_request_json(&case)? {
                requests.push(request);
            }
        }
        Ok(requests)
    }

    fn appointment_request_json(&self, case: &crate::appointments::AppointmentCase) -> Result<Option<Value>, String> {
        let conversation = self
            .conversations()
            .iter()
            .find(|conversation| conversation["id"].as_str() == Some(case.group_id.as_str()))
            .cloned();
        let Some(conversation) = conversation else {
            return Ok(None);
        };
        let profile_id = conversation["user"]["id"].as_str().unwrap_or("").to_string();
        let patient = self
            .patients()
            .iter()
            .find(|patient| patient["id"].as_str() == Some(profile_id.as_str()))
            .cloned()
            .unwrap_or_else(|| json!({
                "id": profile_id,
                "firstName": conversation["user"]["name"].as_str().unwrap_or("Patient"),
                "lastName": "",
                "dateOfBirth": { "$date": "1990-01-01T00:00:00.000Z" },
            }));
        let office_id = self.raw["defaultOfficeId"].as_str().unwrap_or("office-moser");
        let office = self.require_office(office_id)?;
        let events = self.appointments.request_messages_for(&case.id)?;
        let request_command = events.iter().find_map(|event| {
            let command = crate::appointments::visible_command(&event.command);
            if crate::appointments::command_type(&command) == "appt.request" {
                Some(command)
            } else {
                None
            }
        });
        let slot = case
            .appointment_slot_id
            .as_ref()
            .and_then(|id| case.slots.iter().find(|slot| slot.id == *id))
            .or_else(|| case.slots.first());
        let start = slot.map(|item| item.start).unwrap_or(case.last_event_at);
        let local = Local.timestamp_millis_opt(start).single().unwrap_or_else(Local::now);
        let date = local.format("%Y-%m-%d").to_string();
        let time = local.format("%H:%M").to_string();
        let reason = request_command
            .as_ref()
            .and_then(|command| command.get("reason").and_then(Value::as_str))
            .unwrap_or("")
            .to_string();
        let kind = request_command
            .as_ref()
            .and_then(|command| command.get("kind").and_then(Value::as_str))
            .unwrap_or("checkup");
        Ok(Some(json!({
            "id": case.id,
            "kind": "appointment",
            "status": case.status.clone().unwrap_or_else(|| "requested".to_string()),
            "title": "appointmentRequest",
            "profileId": profile_id,
            "date": date,
            "time": time,
            "isEmergency": kind == "emergency",
            "note": reason,
            "groupId": case.group_id,
            "requestSequenceNumber": case.request_sequence_number,
            "appointmentSlotId": case.appointment_slot_id,
            "slots": case.slots.iter().map(|slot| json!({
                "id": slot.id,
                "start": millis_rfc3339_utc(slot.start),
                "duration": slot.duration,
            })).collect::<Vec<_>>(),
            "doctorsOffice": office,
            "patient": {
                "id": patient["id"].clone(),
                "firstName": patient["firstName"].clone(),
                "lastName": patient["lastName"].clone(),
                "dateOfBirth": patient["dateOfBirth"].clone(),
            },
        })))
    }

    fn queue_outgoing(&mut self, conversation_id: &str, body: &str) {
        let id = format!("{:020}-{}", unix_millis(), conversation_id);
        let _ = self.messages.insert_pending(&crate::messages::OutgoingRow {
            id,
            group_id: conversation_id.to_string(),
            message_type: "text".to_string(),
            payload: body.to_string(),
            cipher: String::new(),
            created_at: unix_millis() as i64,
            state: "pending".to_string(),
        });
    }

    fn thread_messages(&self, conversation_id: &str) -> Result<Value, String> {
        let rows = self.messages.last_messages(conversation_id)?;
        let pending = self.messages.pending_for_group(conversation_id)?;
        if rows.is_empty() && pending.is_empty() {
            if let Some(legacy) = self.raw["messages"][conversation_id].as_array() {
                if !legacy.is_empty() {
                    return Ok(Value::Array(legacy.clone()));
                }
            }
        }
        let mut messages = Vec::new();
        for row in rows {
            if row.text.is_none() {
                continue;
            }
            let status = match self.messages.group_status(conversation_id, row.metadata.epoch, row.metadata.sequence_number)? {
                Some(status) if status == "read" => "read",
                Some(status) if status == "processed" || status == "received" => "received",
                _ if row.metadata.sender_id == self.user_id => "sent",
                _ => "received",
            };
            messages.push(crate::messages::chat_json(&row, &self.user_id, status));
        }
        for pending in pending {
            if pending.message_type != "acknowledgement" {
                messages.push(crate::messages::pending_json(&pending));
            }
        }
        Ok(Value::Array(messages))
    }

    fn replace_group_job(&mut self, request_id: &str, job: &Value) {
        let Some(jobs) = self.raw["groupJobs"].as_array_mut() else {
            return;
        };
        for current in jobs {
            if current["requestId"].as_str() == Some(request_id) {
                *current = job.clone();
            }
        }
    }

    fn finish_group_job(&mut self, request_id: &str) {
        let job = self
            .raw["groupJobs"]
            .as_array()
            .and_then(|jobs| jobs.iter().find(|job| job["requestId"].as_str() == Some(request_id)))
            .cloned();
        let Some(job) = job else {
            return;
        };
        if job["delivered"].as_bool() != Some(true) {
            return;
        }
        let preview = job["preview"].as_str().unwrap_or("").to_string();
        let channel = json!({
            "userId": job["userId"].clone(),
            "device": job["device"].clone(),
            "group": job["group"].clone(),
            "epoch": job["epoch"].clone(),
            "welcome": job["welcome"].clone(),
        });
        self.ensure_conversation(&job["patient"], &preview, &channel);
        if let Some(conversation_id) = channel["group"].as_str() {
            if let Some(requests) = self.raw["requests"].as_array_mut() {
                for request in requests {
                    if request["id"].as_str() == Some(request_id) {
                        request["conversationId"] = json!(conversation_id);
                    }
                }
            }
        }
        if let Some(jobs) = self.raw["groupJobs"].as_array_mut() {
            jobs.retain(|job| job["requestId"].as_str() != Some(request_id));
        }
    }

    fn note_incoming_preview(&mut self, group: &str, body: &str) {
        let id = format!("practice-msg-relay-{}", unix_millis());
        let time = tagged_now();
        let conversations = self.raw["conversations"].as_array_mut().expect("conversations");
        for conversation in conversations {
            if conversation["id"].as_str() == Some(group) {
                let unread = conversation["unreadCount"].as_u64().unwrap_or(0) + 1;
                conversation["unreadCount"] = json!(unread);
                conversation["lastMessage"] = json!({
                    "id": id,
                    "preview": body,
                    "time": time,
                    "direction": "incoming",
                    "status": "received",
                });
            }
        }
    }

    fn receive_patient_message(&mut self, group: &str, cipher: &[u8]) -> Result<(), String> {
        let key = self
            .conversations()
            .iter()
            .find(|conversation| conversation["id"].as_str() == Some(group))
            .and_then(|conversation| conversation["channel"]["key"].as_str())
            .ok_or_else(|| "Unterhaltung nicht gefunden.".to_string())?
            .to_string();
        let key = crate::channel::decode_key(&key)?;
        let body = crate::channel::open_text(&key, cipher)?;
        let now = unix_millis() as i64;
        let sequence_number = self.messages.next_sequence(group)?;
        let sender = self
            .conversations()
            .iter()
            .find(|conversation| conversation["id"].as_str() == Some(group))
            .and_then(|conversation| conversation["channel"]["userId"].as_str())
            .unwrap_or("")
            .to_string();
        let epoch = self
            .conversations()
            .iter()
            .find(|conversation| conversation["id"].as_str() == Some(group))
            .and_then(|conversation| conversation["channel"]["epoch"].as_i64())
            .unwrap_or(0);
        self.messages.save_text(
            &crate::messages::MetadataRow {
                group_id: group.to_string(),
                sequence_number,
                epoch,
                server_received_at: now,
                received_at: now,
                send_at: now,
                sender_id: sender,
                message_type: "text".to_string(),
            },
            &body,
        )?;
        self.note_incoming_preview(group, &body);
        Ok(())
    }

    fn outbox(&self, group: &str) -> Vec<Value> {
        self.conversations()
            .iter()
            .find(|conversation| conversation["id"].as_str() == Some(group))
            .and_then(|conversation| conversation["channel"]["outbox"].as_array())
            .cloned()
            .unwrap_or_default()
    }

    fn require_conversation(&self, conversation_id: &str) -> Result<(), String> {
        if self
            .conversations()
            .iter()
            .any(|conversation| conversation["id"].as_str() == Some(conversation_id))
        {
            return Ok(());
        }
        Err("Unterhaltung nicht gefunden.".to_string())
    }
}

fn insurance_kind<'a>(patient: &'a Value, insurers: &'a Value) -> &'a str {
    let provider = patient["insurance"]["insuranceProviderId"].as_str().unwrap_or("");
    insurers[provider]["type"].as_str().unwrap_or("public")
}

fn insurance_label(patient: &Value, insurers: &Value) -> String {
    let provider = patient["insurance"]["insuranceProviderId"].as_str().unwrap_or("");
    let number = patient["insurance"]["insuranceNumber"].as_str().unwrap_or("");
    let short_name = insurers[provider]["shortName"].as_str().unwrap_or(provider);
    format!("{short_name} {number}")
}

fn patient_name(patient: &Value) -> String {
    format!(
        "{} {}",
        patient["firstName"].as_str().unwrap_or(""),
        patient["lastName"].as_str().unwrap_or("")
    )
}

fn unread_count(conversation: &Value) -> u64 {
    conversation["unreadCount"].as_u64().unwrap_or(0)
}

fn is_open(status: &str) -> bool {
    !matches!(status, "completed" | "cancelled" | "declined" | "no_show" | "expired" | "closed")
}

fn millis_rfc3339_utc(millis: i64) -> String {
    Utc.timestamp_millis_opt(millis)
        .single()
        .unwrap_or_else(Utc::now)
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn can_transition(kind: &str, from: &str, to: &str) -> bool {
    let allowed: &[&str] = match (kind, from) {
        ("appointment", "requested") => &["confirmed", "cancelled"],
        ("appointment", "confirmed") => &["completed", "cancelled"],
        ("prescription", "inProgress") => &["ready", "cancelled"],
        ("prescription", "ready") => &["completed", "cancelled"],
        ("referral", "inProgress") => &["completed", "cancelled"],
        ("chat", "requested") => &["confirmed", "cancelled"],
        _ => &[],
    };
    allowed.contains(&to)
}

fn missing_request(kind: &str) -> String {
    match kind {
        "appointment" => "Termin nicht gefunden.".to_string(),
        "prescription" => "Rezept nicht gefunden.".to_string(),
        "chat" => "Anfrage nicht gefunden.".to_string(),
        _ => "Überweisung nicht gefunden.".to_string(),
    }
}

fn date_key(value: &Value) -> String {
    value
        .get("$date")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(10)
        .collect()
}

fn copy_if_present(office: &mut Value, patch: &Map<String, Value>, key: &str) {
    if let Some(value) = patch.get(key) {
        office[key] = value.clone();
    }
}

fn merge_object(office: &mut Value, key: &str, patch: &Value) {
    let Some(patch) = patch.as_object() else {
        return;
    };
    let current = office[key].as_object().cloned().unwrap_or_default();
    let mut merged = current;
    for (name, value) in patch {
        merged.insert(name.clone(), value.clone());
    }
    office[key] = Value::Object(merged);
}

fn text<'a>(input: &'a Map<String, Value>, key: &str) -> &'a str {
    input.get(key).and_then(Value::as_str).unwrap_or("")
}

fn optional_text<'a>(input: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str).filter(|value| !value.is_empty())
}

fn object_arg(args: &[Value], index: usize) -> Result<&Map<String, Value>, String> {
    args.get(index)
        .and_then(Value::as_object)
        .ok_or_else(|| "unknown method".to_string())
}

fn string_arg(args: &[Value], index: usize) -> Result<&str, String> {
    args.get(index)
        .and_then(Value::as_str)
        .ok_or_else(|| "unknown method".to_string())
}

fn tagged_now() -> Value {
    json!({ "$date": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true) })
}

fn tagged_iso_date(value: &str) -> Option<Value> {
    let mut parts = value.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    Some(tagged_local_parts(year, month, day, 0, 0))
}

fn tagged_local_parts(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Value {
    let naive = NaiveDate::from_ymd_opt(year, month, day)
        .and_then(|date| date.and_hms_opt(hour, minute, 0))
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2025, 4, 24).unwrap().and_hms_opt(8, 33, 0).unwrap());
    let local = Local.from_local_datetime(&naive).single().unwrap_or_else(|| {
        Local.from_utc_datetime(&naive)
    });
    json!({ "$date": local.to_rfc3339_opts(SecondsFormat::Millis, true) })
}

fn tagged_time(value: &Value) -> Option<DateTime<Utc>> {
    let text = value.get("$date")?.as_str()?;
    DateTime::parse_from_rfc3339(text).ok().map(|time| time.with_timezone(&Utc))
}

fn today_string() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn start_of_today() -> DateTime<Utc> {
    let local = Local::now();
    let naive = local.date_naive().and_hms_opt(0, 0, 0).unwrap_or_default();
    local
        .timezone()
        .from_local_datetime(&naive)
        .single()
        .unwrap_or_else(|| local.timezone().from_utc_datetime(&naive))
        .with_timezone(&Utc)
}

fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

fn new_appointment_id() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

fn listen_address() -> SocketAddr {
    let configured = env::var("PORTAL_ADDR").unwrap_or_else(|_| "0.0.0.0:7401".to_string());
    configured
        .parse()
        .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 7401)))
}

fn json_response(status: StatusCode, body: Value) -> Response {
    let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}
