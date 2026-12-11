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
use rand::RngCore;
use serde::Deserialize;
use chrono::{DateTime, Local, NaiveDate, SecondsFormat, TimeZone, Utc};
use serde_json::{json, Map, Value};

use crate::records::PortalRecords;

#[derive(Clone)]
struct AppState {
    store: Arc<Mutex<Store>>,
}

struct Store {
    records: PortalRecords,
    raw: Value,
}

enum CallError {
    Rejected(String),
    Unavailable(String),
}

pub async fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let app_env = crate::app_env::AppEnv::load();
    crate::app_env::warn_if_development(app_env);
    let practice_id = crate::required_practice_id()?;
    let inbox = crate::load_inbox_key(&crate::inbox_key_path()?)?;
    let inbox_pk = hex_key(&inbox.public_key());
    let database_url = env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://portal:portal@127.0.0.1:5432/portal".to_string());
    let records = PortalRecords::connect(&database_url)?;
    let raw = records.load()?;
    register_with_directory(&raw, practice_id.clone(), inbox_pk);
    let state = AppState {
        store: Arc::new(Mutex::new(Store { records, raw })),
    };
    let watched = state.store.clone();
    tokio::spawn(async move {
        watch_inbox(watched, practice_id, inbox).await;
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

fn register_with_directory(raw: &Value, practice: String, inbox_pk: String) {
    let directory_url = env::var("DIRECTORY_URL").unwrap_or_else(|_| "http://127.0.0.1:7402".to_string());
    let (profile_name, profile_address) = practice_profile(raw);
    let name = env::var("PRACTICE_NAME").unwrap_or(profile_name);
    let address = env::var("PRACTICE_ADDRESS").unwrap_or(profile_address);
    tokio::spawn(async move {
        let client = reqwest::Client::new();
        let endpoint = format!("{}/v1/practices", directory_url.trim_end_matches('/'));
        let body = json!({
            "practice": practice,
            "name": name,
            "address": address,
            "inboxPk": inbox_pk,
        });
        loop {
            match client.post(&endpoint).json(&body).send().await {
                Ok(response) if response.status().is_success() => {
                    eprintln!("portal registered {practice} with the directory");
                    return;
                }
                Ok(response) => {
                    eprintln!("portal directory returned {}", response.status());
                }
                Err(err) => eprintln!("portal waiting for directory: {err}"),
            }
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        }
    });
}

fn practice_profile(raw: &Value) -> (String, String) {
    let office = raw["offices"]["de-DE"]
        .as_array()
        .and_then(|offices| offices.first());
    let Some(office) = office else {
        return (
            "Doctor's office".to_string(),
            "Friedrichstrasse 100, Berlin".to_string(),
        );
    };
    let name = office["name"].as_str().unwrap_or("Doctor's office").to_string();
    let address = &office["address"];
    let street = address["street"].as_str().unwrap_or("");
    let number = address["streetNumber"].as_u64().unwrap_or(0);
    let postal = address["postalCode"].as_str().unwrap_or("");
    let city = address["city"].as_str().unwrap_or("");
    let formatted = format!("{street} {number}, {postal} {city}").trim().to_string();
    if formatted.is_empty() {
        (name, "Friedrichstrasse 100, Berlin".to_string())
    } else {
        (name, formatted)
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
    inbox: ee2e_message_relay::InboxKey,
) {
    let client = crate::InboxClient::from_env();
    let mut cursor = 0i64;
    loop {
        match client.messages(&practice_id, cursor).await {
            Ok(messages) => {
                for message in messages {
                    cursor = message.id.max(cursor);
                    if let Ok(mut locked) = store.lock() {
                        if locked.ingest_pair(&inbox, &practice_id, &message.cipher) {
                            let _ = locked.records.save(&locked.raw);
                        }
                    }
                    let _ = client.mark_read(&practice_id, message.id).await;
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
    for locale in ["de-DE", "en-US"] {
        for request in store.requests_for(locale) {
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

fn publish_welcome(channel: &Value) {
    let channel = channel.clone();
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            deliver_welcome(channel).await;
        });
    }
}

async fn deliver_welcome(channel: Value) {
    let Some(device) = channel["device"].as_str() else {
        return;
    };
    let Some(group) = channel["group"].as_str() else {
        return;
    };
    let Some(welcome) = channel["welcome"].as_str() else {
        return;
    };
    let Ok(device) = decode_hex(device) else {
        return;
    };
    let Ok(group) = decode_hex(group) else {
        return;
    };
    let Ok(welcome) = STANDARD.decode(welcome) else {
        return;
    };
    let relay_addr = env::var("RELAY_ADDR").unwrap_or_else(|_| "127.0.0.1:7400".to_string());
    let mut portal_id = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut portal_id);
    let Ok((relay, _items, _welcomes)) = ee2e_message_relay::RelayClient::connect(
        &relay_addr,
        ee2e_message_relay::Role::Portal,
        portal_id.to_vec(),
    )
    .await else {
        return;
    };
    if relay.register_group(group.clone(), 0, vec![device.clone()]).await.is_err() {
        return;
    }
    let _ = relay.grant(device, group, 0, welcome).await;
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
    let joined = tokio::task::spawn_blocking(move || {
        let mut store = state
            .store
            .lock()
            .map_err(|_| CallError::Unavailable("portal is unavailable".to_string()))?;
        store.handle(&method, &args)
    })
    .await;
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
            "fetchPracticePatients" => Ok(Value::Array(self.patients().clone())),
            "createPracticePatient" => self.create_patient(object_arg(args, 0)?),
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
                "hasPublicKey": !self.raw["onboarding"]["publicKey"].is_null(),
            })),
            "fetchPracticeEncryptionData" => Ok(json!({
                "publicKey": self.raw["onboarding"]["publicKey"].clone(),
            })),
            "fetchPracticeMyData" => self.my_data(),
            "uploadPracticePublicKey" => self.upload_public_key(string_arg(args, 0)?),
            "completePracticeOnboarding" => self.complete_onboarding(object_arg(args, 0)?),
            "fetchPracticeConversations" => Ok(Value::Array(self.conversations().clone())),
            "fetchPracticeConversation" => self.conversation(object_arg(args, 0)?),
            "fetchPracticeMessages" => self.messages(object_arg(args, 0)?),
            "markPracticeConversationRead" => self.mark_read(string_arg(args, 0)?),
            "sendPracticeMessage" => self.send_message(string_arg(args, 0)?, string_arg(args, 1)?),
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
        let patients = self.raw["patients"].as_array_mut().expect("patients");
        patients.insert(0, patient.clone());
        Ok(patient)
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
        Ok(patient.clone())
    }

    fn practice_requests(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let locale = locale_of(input);
        let office_id = text(input, "officeId");
        self.require_office(&locale, office_id)?;
        let kind = optional_text(input, "kind");
        let status = optional_text(input, "status");
        let requests = self
            .requests_for(&locale)
            .into_iter()
            .filter(|request| request["doctorsOffice"]["id"].as_str() == Some(office_id))
            .filter(|request| kind.is_none() || request["kind"].as_str() == kind)
            .filter(|request| status.is_none() || request["status"].as_str() == status)
            .collect::<Vec<_>>();
        Ok(Value::Array(requests))
    }

    fn practice_request(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let locale = locale_of(input);
        let id = text(input, "id");
        self.requests_for(&locale)
            .into_iter()
            .find(|request| request["id"].as_str() == Some(id))
            .ok_or_else(|| "Anfrage nicht gefunden.".to_string())
    }

    fn update_request_status(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let id = text(input, "id").to_string();
        let kind = text(input, "kind").to_string();
        let status = text(input, "status").to_string();
        let locale = locale_of(input);
        let current = self
            .requests_for(&locale)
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
        for locale_key in ["de-DE", "en-US"] {
            let Some(requests) = self.raw["requests"][locale_key].as_array_mut() else {
                continue;
            };
            for request in requests {
                if request["id"].as_str() == Some(id.as_str()) {
                    request["status"] = json!(status);
                }
            }
        }
        self.practice_request(&Map::from_iter([
            ("id".to_string(), json!(id)),
            ("locale".to_string(), json!(locale)),
        ]))
    }

    fn accept_chat_request(&mut self, input: &Map<String, Value>, request_id: &str) -> Result<(), String> {
        let locale = locale_of(input);
        let mut lookup = Map::new();
        lookup.insert("id".to_string(), json!(request_id));
        lookup.insert("locale".to_string(), json!(locale));
        let current = self.practice_request(&lookup)?;
        let chosen = optional_text(input, "profileId").unwrap_or("new");
        let patient = if chosen != "new" {
            self.patients()
                .iter()
                .find(|patient| patient["id"].as_str() == Some(chosen))
                .cloned()
                .ok_or_else(|| "Profil nicht gefunden.".to_string())?
        } else {
            self.create_patient_from_chat(&current)?
        };
        let preview = current["message"]
            .as_str()
            .filter(|message| !message.trim().is_empty())
            .unwrap_or_else(|| current["title"].as_str().unwrap_or(""))
            .to_string();
        let device = current["device"].as_str().unwrap_or("").to_string();
        let opened = crate::channel::open_channel(&device);
        self.store_channel(request_id, &opened);
        self.ensure_conversation(&patient, &preview, &opened);
        self.attach_request_patient(request_id, &patient);
        let _ = publish_welcome(&opened);
        Ok(())
    }

    fn create_patient_from_chat(&mut self, request: &Value) -> Result<Value, String> {
        let first_name = request["firstName"].as_str().unwrap_or("").trim().to_string();
        let last_name = request["lastName"].as_str().unwrap_or("").trim().to_string();
        let date_of_birth = request["dateOfBirth"].clone();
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
        let patients = self.raw["patients"].as_array_mut().expect("patients");
        patients.insert(0, patient.clone());
        Ok(patient)
    }

    fn store_channel(&mut self, request_id: &str, channel: &Value) {
        for locale_key in ["de-DE", "en-US"] {
            let Some(requests) = self.raw["requests"][locale_key].as_array_mut() else {
                continue;
            };
            for request in requests {
                if request["id"].as_str() == Some(request_id) {
                    request["channel"] = channel.clone();
                }
            }
        }
    }

    fn ensure_conversation(&mut self, patient: &Value, preview: &str, channel: &Value) {
        let profile_id = patient["id"].as_str().unwrap_or("").to_string();
        if profile_id.is_empty() {
            return;
        }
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
        let name = patient_name(patient);
        let time = tagged_now();
        let message_id = format!("practice-msg-{profile_id}-open");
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
        let welcome_id = format!("practice-msg-{profile_id}-welcome");
        self.raw["messages"][&conversation_id] = json!([{
            "id": message_id,
            "type": "text",
            "direction": "incoming",
            "status": "received",
            "body": preview_text,
            "time": time,
        }, {
            "id": welcome_id,
            "type": "text",
            "direction": "outgoing",
            "status": "sent",
            "body": welcome,
            "time": time,
        }]);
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
        for locale_key in ["de-DE", "en-US"] {
            let Some(requests) = self.raw["requests"][locale_key].as_array_mut() else {
                continue;
            };
            for request in requests {
                if request["id"].as_str() == Some(request_id) {
                    request["profileId"] = profile_id.clone();
                    request["patient"] = summary.clone();
                }
            }
        }
    }

    fn doctors_office(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let locale = locale_of(input);
        let id = text(input, "id");
        self.require_office(&locale, id)
    }

    fn update_office(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let locale = locale_of(input);
        let office_id = text(input, "officeId").to_string();
        let patch = input
            .get("input")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        self.require_office(&locale, &office_id)?;
        for locale_key in ["de-DE", "en-US"] {
            self.patch_office(locale_key, &office_id, &patch, locale_key == locale);
        }
        self.sync_request_offices();
        self.require_office(&locale, &office_id)
    }

    fn patch_office(&mut self, locale: &str, office_id: &str, patch: &Map<String, Value>, active_locale: bool) {
        let existing_ids = self.raw["offices"][locale]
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
        let label = specialization_label(&self.raw, locale, &next_ids);
        let Some(offices) = self.raw["offices"][locale].as_array_mut() else {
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
        if !label.is_empty() {
            office["specialization"] = json!(label);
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
        if active_locale {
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
    }

    fn sync_request_offices(&mut self) {
        for locale in ["de-DE", "en-US"] {
            let offices = self.raw["offices"][locale].clone();
            let Some(requests) = self.raw["requests"][locale].as_array_mut() else {
                continue;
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
    }

    fn specializations(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let locale = locale_of(input);
        let query = optional_text(input, "search")
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let items = self.raw["specializations"][&locale]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|item| {
                query.is_empty()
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
        let office = self.require_office("de-DE", office_id)?;
        Ok(json!({
            "name": office["name"].clone(),
            "address": office["address"].clone(),
        }))
    }

    fn upload_public_key(&mut self, public_key: &str) -> Result<Value, String> {
        let Some(normalized) = normalize_public_key(public_key) else {
            return Err("Ungültiger öffentlicher Schlüssel.".to_string());
        };
        self.raw["onboarding"]["publicKey"] = json!(normalized);
        Ok(json!({
            "hasDoctorsOffice": self.raw["onboarding"]["hasDoctorsOffice"].as_bool().unwrap_or(false),
            "hasPublicKey": true,
        }))
    }

    fn complete_onboarding(&mut self, input: &Map<String, Value>) -> Result<Value, String> {
        let locale = locale_of(input);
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
        wrapped.insert("locale".to_string(), json!(locale));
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
        Ok(self.raw["messages"][conversation_id].clone())
    }

    fn mark_read(&mut self, conversation_id: &str) -> Result<Value, String> {
        self.require_conversation(conversation_id)?;
        let conversations = self.raw["conversations"].as_array_mut().expect("conversations");
        for conversation in conversations {
            if conversation["id"].as_str() == Some(conversation_id) {
                conversation["unreadCount"] = json!(0);
            }
        }
        Ok(Value::Array(self.conversations().clone()))
    }

    fn send_message(&mut self, conversation_id: &str, body: &str) -> Result<Value, String> {
        self.require_conversation(conversation_id)?;
        let id = format!("practice-msg-local-{}", unix_millis());
        let time = tagged_now();
        let message = json!({
            "id": id,
            "type": "text",
            "direction": "outgoing",
            "status": "sent",
            "body": body,
            "time": time,
        });
        let messages = self.raw["messages"][conversation_id]
            .as_array_mut()
            .ok_or_else(|| "Unterhaltung nicht gefunden.".to_string())?;
        messages.push(message.clone());
        let sent = messages.clone();
        self.queue_outgoing(conversation_id, body);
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
        Ok(Value::Array(sent))
    }

    fn overview(&self, input: &Map<String, Value>) -> Result<Value, String> {
        let locale = locale_of(input);
        let office_id = text(input, "officeId");
        let office = self.require_office(&locale, office_id)?;
        let patients = self.patients().clone();
        let insurers = self.raw["insurers"].clone();
        let requests = self
            .requests_for(&locale)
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
        for locale in ["de-DE", "en-US"] {
            let Some(requests) = self.raw["requests"][locale].as_array_mut() else {
                continue;
            };
            for request in requests {
                let id = request["id"].as_str().unwrap_or("");
                if roster_ids.iter().any(|roster_id| roster_id == id) {
                    request["date"] = json!(today);
                }
            }
        }
    }

    fn requests_for(&self, locale: &str) -> Vec<Value> {
        self.raw["requests"][locale].as_array().cloned().unwrap_or_default()
    }

    fn require_office(&self, locale: &str, office_id: &str) -> Result<Value, String> {
        self.raw["offices"][locale]
            .as_array()
            .and_then(|offices| offices.iter().find(|office| office["id"].as_str() == Some(office_id)))
            .cloned()
            .ok_or_else(|| "Arztpraxis nicht gefunden.".to_string())
    }

    fn ingest_pair(&mut self, inbox: &ee2e_message_relay::InboxKey, practice_id: &str, cipher: &[u8]) -> bool {
        let Ok(opened) = inbox.open(practice_id, cipher) else {
            return false;
        };
        if opened.t != "pair" {
            return false;
        }
        let device = hex_key(&opened.device);
        let request_id = hex_key(&opened.id);
        if self.requests_for("de-DE").iter().any(|request| request["id"].as_str() == Some(request_id.as_str())) {
            return false;
        }
        let office_id = self.raw["defaultOfficeId"].as_str().unwrap_or("office-moser").to_string();
        let time = tagged_now();
        let birth = json!({ "$date": "1990-01-01T00:00:00.000Z" });
        let patient = json!({
            "id": "",
            "firstName": "Patient",
            "lastName": "Anfrage",
            "dateOfBirth": birth,
        });
        for locale in ["de-DE", "en-US"] {
            let Some(office) = self.raw["offices"][locale]
                .as_array()
                .and_then(|offices| offices.iter().find(|office| office["id"].as_str() == Some(office_id.as_str())))
                .cloned()
            else {
                continue;
            };
            if !self.raw.get("requests").is_some_and(Value::is_object) {
                self.raw["requests"] = json!({});
            }
            if !self.raw["requests"][locale].is_array() {
                self.raw["requests"][locale] = json!([]);
            }
            let title = if locale == "de-DE" { "Kommunikationsanfrage" } else { "Communication request" };
            self.raw["requests"][locale].as_array_mut().expect("requests").push(json!({
                "id": request_id,
                "kind": "chat",
                "status": "requested",
                "title": title,
                "profileId": "",
                "message": opened.text,
                "firstName": "Patient",
                "lastName": "Anfrage",
                "dateOfBirth": birth,
                "device": device,
                "practiceId": practice_id,
                "doctorsOffice": office,
                "patient": patient,
            }));
            let _ = time;
        }
        true
    }

    fn queue_outgoing(&mut self, conversation_id: &str, body: &str) {
        let key = self
            .conversations()
            .iter()
            .find(|conversation| conversation["id"].as_str() == Some(conversation_id))
            .and_then(|conversation| conversation["channel"]["key"].as_str())
            .and_then(|encoded| crate::channel::decode_key(encoded).ok());
        let Some(key) = key else {
            return;
        };
        let Ok(cipher) = crate::channel::seal_text(&key, body) else {
            return;
        };
        let conversations = self.raw["conversations"].as_array_mut().expect("conversations");
        let Some(conversation) = conversations.iter_mut().find(|conversation| conversation["id"].as_str() == Some(conversation_id)) else {
            return;
        };
        if !conversation["channel"]["outbox"].is_array() {
            conversation["channel"]["outbox"] = json!([]);
        }
        let outbox = conversation["channel"]["outbox"].as_array_mut().expect("outbox");
        let id = format!("{:020}-{:04}", unix_millis(), outbox.len());
        outbox.push(json!({
            "id": id,
            "cipher": STANDARD.encode(cipher),
        }));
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
        let id = format!("practice-msg-patient-{}", unix_millis());
        let time = tagged_now();
        let messages = self.raw["messages"][group]
            .as_array_mut()
            .ok_or_else(|| "Unterhaltung nicht gefunden.".to_string())?;
        messages.push(json!({
            "id": id,
            "type": "text",
            "direction": "incoming",
            "status": "received",
            "body": body,
            "time": time,
        }));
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

fn specialization_label(raw: &Value, locale: &str, ids: &[Value]) -> String {
    ids.iter()
        .filter_map(|id| id.as_str())
        .filter_map(|id| {
            raw["specializations"][locale].as_array().and_then(|items| {
                items.iter().find(|item| item["id"].as_str() == Some(id))
            })
        })
        .filter_map(|item| item["label"].as_str())
        .collect::<Vec<_>>()
        .join(" - ")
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
    status != "completed" && status != "cancelled"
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

fn locale_of(input: &Map<String, Value>) -> String {
    let locale = text(input, "locale");
    if locale == "en-US" {
        "en-US".to_string()
    } else {
        "de-DE".to_string()
    }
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

fn normalize_public_key(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(start) = trimmed.find("-----BEGIN PUBLIC KEY-----") {
        let rest = &trimmed[start + "-----BEGIN PUBLIC KEY-----".len()..];
        let end = rest.find("-----END PUBLIC KEY-----")?;
        let body: String = rest[..end].chars().filter(|character| !character.is_whitespace()).collect();
        if body.is_empty() {
            return None;
        }
        return Some(body);
    }
    let compact: String = trimmed.chars().filter(|character| !character.is_whitespace()).collect();
    if compact.is_empty() || !compact.bytes().all(is_base64_byte) {
        return None;
    }
    Some(compact)
}

fn is_base64_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/' || byte == b'='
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
