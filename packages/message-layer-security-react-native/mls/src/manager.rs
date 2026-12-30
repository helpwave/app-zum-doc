use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::Engine;
use ed25519_dalek::{Signer, SigningKey};

const DEVICE_SECRET_KEY: &str = "device";
const IDENTITY_KEY: &str = "relay-identity";
const SIGNER_KEY: &str = "mls-signer";
const SECRET_PREFIX: &str = "group/";
const ACK_COUNT: u32 = 100;
const ACK_WAIT_MS: u64 = 60_000;

static MANAGERS: Mutex<Vec<Option<Runtime>>> = Mutex::new(Vec::new());

#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    group: Vec<u8>,
    practice: String,
    name: String,
    address: String,
    epoch: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct DeviceSecret {
    device: Vec<u8>,
    #[serde(rename = "userId")]
    user_id: Vec<u8>,
    credential: Vec<u8>,
    #[serde(rename = "keyPackage")]
    key_package: Vec<u8>,
    mls: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredIdentity {
    #[serde(rename = "userId")]
    user_id: Option<Vec<u8>>,
    #[serde(rename = "deviceId")]
    device_id: Option<Vec<u8>>,
    #[serde(rename = "userSecret")]
    user_secret: Vec<u8>,
    #[serde(rename = "deviceSecret")]
    device_secret: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct GroupSecret {
    welcome: Vec<u8>,
    epoch: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct PendingRequest {
    practice: Practice,
    text: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Practice {
    id: String,
    name: String,
    address: String,
}

#[derive(Clone)]
struct IncomingItem {
    id: String,
    group: Vec<u8>,
    message: Vec<u8>,
    epoch: u64,
    sequence_number: u64,
    sender: Vec<u8>,
    server_received_at: u64,
}

#[derive(Clone)]
struct IncomingWelcome {
    group: Vec<u8>,
    epoch: u64,
    welcome: Vec<u8>,
}

#[derive(Clone, Serialize, Deserialize)]
struct ChatMessage {
    id: String,
    #[serde(rename = "groupId")]
    group_id: String,
    #[serde(rename = "sequenceNumber")]
    sequence_number: u64,
    epoch: u64,
    #[serde(rename = "sendAt")]
    send_at: u64,
    #[serde(rename = "receivedAt")]
    received_at: u64,
    #[serde(rename = "senderId")]
    sender_id: String,
    #[serde(rename = "type")]
    kind: String,
    text: String,
    direction: String,
    status: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct ConversationSummary {
    group: String,
    practice: String,
    name: String,
    address: String,
    #[serde(rename = "lastMessage")]
    last_message: Option<ChatMessage>,
    #[serde(rename = "unreadCount")]
    unread_count: u64,
    #[serde(rename = "receivedAt")]
    received_at: u64,
}

#[derive(Clone, Deserialize)]
struct StoredConversation {
    #[serde(rename = "groupId")]
    group_id: String,
    #[serde(rename = "lastMessage")]
    last_message: Option<ChatMessage>,
    #[serde(rename = "unreadCount")]
    unread_count: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Outgoing {
    id: String,
    #[serde(rename = "groupId")]
    group_id: String,
    #[serde(rename = "type")]
    kind: String,
    payload: String,
    #[serde(rename = "createdAt")]
    created_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Missing {
    sequences: Vec<u64>,
    failed: Vec<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Unacked {
    from: u64,
    until: u64,
    status: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Posted {
    #[serde(rename = "sequenceNumber")]
    sequence_number: u64,
    epoch: u64,
    sender: Vec<u8>,
    #[serde(rename = "serverReceivedAt")]
    server_received_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Pulled {
    id: String,
    group: Vec<u8>,
    epoch: u64,
    message: Vec<u8>,
    #[serde(rename = "sequenceNumber")]
    sequence_number: u64,
    sender: Vec<u8>,
    #[serde(rename = "serverReceivedAt")]
    server_received_at: u64,
}

pub struct MessageGroup {
    group_id: String,
    messages: Vec<ChatMessage>,
}

impl MessageGroup {
    fn new(group_id: String) -> Self {
        Self {
            group_id,
            messages: Vec::new(),
        }
    }

    pub fn messages(&self) -> &[ChatMessage] {
        &self.messages
    }
}

pub struct ConversationList {
    summaries: Vec<ConversationSummary>,
}

impl ConversationList {
    fn new() -> Self {
        Self {
            summaries: Vec::new(),
        }
    }
}

enum Work {
    Idle,
    Restore(Restore),
    Start,
    Incoming,
    Welcome,
    Send { group_id: String, text: String, request: Option<Value> },
    Load { group_id: String },
    Conversations,
    MarkRead { group_id: String },
    KeyPackage,
    Groups,
    Closed,
    Retry { group_id: String },
    Prepare { practice: Practice, text: String },
}

struct Restore {
    secrets: Vec<String>,
    secret_index: usize,
    identity: Option<StoredIdentity>,
    register_attempt: u8,
    signer: Vec<u8>,
    mls_public: Vec<u8>,
    credential: Vec<u8>,
}

struct Runtime {
    engine: Option<Engine>,
    device: Vec<u8>,
    user_id: Vec<u8>,
    user_secret: Vec<u8>,
    device_secret: Vec<u8>,
    credential: Vec<u8>,
    key_package: Vec<u8>,
    profiles: HashMap<String, Profile>,
    groups: HashMap<String, MessageGroup>,
    conversations: ConversationList,
    queue: VecDeque<IncomingItem>,
    welcomes: VecDeque<IncomingWelcome>,
    abandoned: HashSet<(String, u64)>,
    retried: HashSet<(String, u64)>,
    pending: Option<PendingRequest>,
    cursor: String,
    processed_since_ack: u32,
    last_ack_check: u64,
    work: Work,
    stage: usize,
    scratch: Value,
    changed: Vec<String>,
    result: Value,
    error: String,
}

impl Runtime {
    fn new() -> Self {
        Self {
            engine: None,
            device: Vec::new(),
            user_id: Vec::new(),
            user_secret: Vec::new(),
            device_secret: Vec::new(),
            credential: Vec::new(),
            key_package: Vec::new(),
            profiles: HashMap::new(),
            groups: HashMap::new(),
            conversations: ConversationList::new(),
            queue: VecDeque::new(),
            welcomes: VecDeque::new(),
            abandoned: HashSet::new(),
            retried: HashSet::new(),
            pending: None,
            cursor: "0".to_string(),
            processed_since_ack: 0,
            last_ack_check: 0,
            work: Work::Idle,
            stage: 0,
            scratch: Value::Null,
            changed: Vec::new(),
            result: Value::Null,
            error: String::new(),
        }
    }
}

#[derive(Deserialize)]
struct ManagerRequest {
    action: String,
    #[serde(default)]
    id: Option<u32>,
    #[serde(default)]
    device: Option<Vec<u8>>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    item: Option<Value>,
    #[serde(default)]
    welcome: Option<Value>,
    #[serde(default)]
    practice: Option<Practice>,
    #[serde(default)]
    result: Option<Value>,
}

pub fn call(bytes: &[u8]) -> Vec<u8> {
    let request: ManagerRequest = match serde_json::from_slice(bytes) {
        Ok(request) => request,
        Err(err) => return encode_step(step_error(&err.to_string())),
    };
    let mut managers = MANAGERS.lock().unwrap_or_else(|err| err.into_inner());
    match request.action.as_str() {
        "create" => {
            let runtime = Runtime::new();
            let id = managers.len() as u32;
            managers.push(Some(runtime));
            encode_step(json!({ "kind": "done", "id": id, "result": { "id": id } }))
        }
        "begin" => {
            let Some(runtime) = manager_mut(&mut managers, request.id) else {
                return encode_step(step_error("unknown manager"));
            };
            begin(runtime, &request);
            encode_step(advance(runtime, None))
        }
        "resume" => {
            let Some(runtime) = manager_mut(&mut managers, request.id) else {
                return encode_step(step_error("unknown manager"));
            };
            encode_step(advance(runtime, request.result))
        }
        "groupMessages" => {
            let Some(runtime) = manager_mut(&mut managers, request.id) else {
                return encode_step(step_error("unknown manager"));
            };
            let group_id = request.group.unwrap_or_default();
            let messages = runtime
                .groups
                .get(&group_id)
                .map(|group| group.messages().to_vec())
                .unwrap_or_default();
            encode_step(json!({ "kind": "done", "result": messages }))
        }
        _ => encode_step(step_error("unknown manager action")),
    }
}

fn manager_mut(managers: &mut [Option<Runtime>], id: Option<u32>) -> Option<&mut Runtime> {
    let index = id? as usize;
    managers.get_mut(index)?.as_mut()
}

fn begin(runtime: &mut Runtime, request: &ManagerRequest) {
    runtime.error.clear();
    runtime.result = Value::Null;
    runtime.changed.clear();
    runtime.stage = 0;
    runtime.scratch = Value::Null;
    runtime.work = match request.action_event() {
        Event::Restore => Work::Restore(Restore {
            secrets: Vec::new(),
            secret_index: 0,
            identity: None,
            register_attempt: 0,
            signer: Vec::new(),
            mls_public: Vec::new(),
            credential: Vec::new(),
        }),
        Event::Start => Work::Start,
        Event::Item(item) => {
            runtime.queue.push_back(item);
            Work::Incoming
        }
        Event::Welcome(welcome) => {
            runtime.welcomes.push_back(welcome);
            Work::Welcome
        }
        Event::Send { group_id, text, request } => Work::Send { group_id, text, request },
        Event::Load { group_id } => {
            runtime.groups.entry(group_id.clone()).or_insert_with(|| MessageGroup::new(group_id.clone()));
            Work::Load { group_id }
        }
        Event::Conversations => Work::Conversations,
        Event::MarkRead { group_id } => Work::MarkRead { group_id },
        Event::KeyPackage => Work::KeyPackage,
        Event::Groups => Work::Groups,
        Event::Closed => Work::Closed,
        Event::Retry { group_id } => Work::Retry { group_id },
        Event::Prepare { practice, text } => Work::Prepare { practice, text },
        Event::Unknown => {
            runtime.error = "unknown manager event".to_string();
            Work::Idle
        }
    };
}

impl ManagerRequest {
    fn action_event(&self) -> Event {
        match self.text.as_deref() {
            Some("restore") => Event::Restore,
            Some("start") => Event::Start,
            Some("item") => Event::Item(item_of(self.item.clone().unwrap_or(Value::Null))),
            Some("welcome") => Event::Welcome(welcome_of(self.welcome.clone().unwrap_or(Value::Null))),
            Some("send") => Event::Send {
                group_id: self.group.clone().unwrap_or_default(),
                text: self.practice_text(),
                request: None,
            },
            Some("sendRequest") => Event::Send {
                group_id: self.group.clone().unwrap_or_default(),
                text: String::new(),
                request: self.item.clone(),
            },
            Some("load") => Event::Load {
                group_id: self.group.clone().unwrap_or_default(),
            },
            Some("conversations") => Event::Conversations,
            Some("markRead") => Event::MarkRead {
                group_id: self.group.clone().unwrap_or_default(),
            },
            Some("keyPackage") => Event::KeyPackage,
            Some("groups") => Event::Groups,
            Some("closed") => Event::Closed,
            Some("retry") => Event::Retry {
                group_id: self.group.clone().unwrap_or_default(),
            },
            Some("prepare") => Event::Prepare {
                practice: self.practice.clone().unwrap_or(Practice {
                    id: String::new(),
                    name: String::new(),
                    address: String::new(),
                }),
                text: self.practice_text(),
            },
            _ => Event::Unknown,
        }
    }

    fn practice_text(&self) -> String {
        self.item
            .as_ref()
            .and_then(|value| value.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }
}

enum Event {
    Restore,
    Start,
    Item(IncomingItem),
    Welcome(IncomingWelcome),
    Send { group_id: String, text: String, request: Option<Value> },
    Load { group_id: String },
    Conversations,
    MarkRead { group_id: String },
    KeyPackage,
    Groups,
    Closed,
    Retry { group_id: String },
    Prepare { practice: Practice, text: String },
    Unknown,
}

fn advance(runtime: &mut Runtime, host_result: Option<Value>) -> Value {
    if !runtime.error.is_empty() {
        return step_error(&runtime.error);
    }
    if let Some(result) = host_result {
        if let Err(err) = apply_host(runtime, result) {
            runtime.work = Work::Idle;
            return step_error(&err);
        }
    }
    loop {
        match step(runtime) {
            Ok(Step::Host(op)) => return json!({ "kind": "host", "op": op }),
            Ok(Step::Continue) => {}
            Ok(Step::Done) => {
                return json!({
                    "kind": "done",
                    "result": runtime.result,
                    "changed": runtime.changed,
                });
            }
            Err(err) => {
                runtime.work = Work::Idle;
                return step_error(&err);
            }
        }
    }
}

enum Step {
    Host(Value),
    Continue,
    Done,
}

fn step(runtime: &mut Runtime) -> Result<Step, String> {
    match &runtime.work {
        Work::Idle => Ok(Step::Done),
        Work::Restore(_) => restore_step(runtime),
        Work::Start => start_step(runtime),
        Work::Incoming => incoming_step(runtime),
        Work::Welcome => welcome_step(runtime),
        Work::Send { .. } => send_step(runtime),
        Work::Load { .. } => load_step(runtime),
        Work::Conversations => conversations_step(runtime),
        Work::MarkRead { .. } => mark_read_step(runtime),
        Work::KeyPackage => key_package_step(runtime),
        Work::Groups => groups_step(runtime),
        Work::Closed => closed_step(runtime),
        Work::Retry { .. } => retry_step(runtime),
        Work::Prepare { .. } => prepare_step(runtime),
    }
}

fn restore_step(runtime: &mut Runtime) -> Result<Step, String> {
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            Ok(host("secrets.get", json!({ "key": IDENTITY_KEY })))
        }
        1 => {
            let complete = identity_complete(runtime);
            if complete {
                runtime.stage = 2;
                Ok(host("relay.deviceKnown", json!({ "deviceId": runtime.device })))
            } else {
                runtime.stage = 3;
                Ok(Step::Continue)
            }
        }
        2 => {
            runtime.stage = 16;
            Ok(host("storage.listProfiles", json!({})))
        }
        3 => begin_registration(runtime),
        13 => {
            runtime.stage = 14;
            Ok(host("secrets.put", json!({
                "key": IDENTITY_KEY,
                "value": identity_bytes(runtime)?,
            })))
        }
        14 => {
            runtime.stage = 16;
            Ok(host("storage.listProfiles", json!({})))
        }
        16 => {
            runtime.stage = 5;
            Ok(host("secrets.get", json!({ "key": DEVICE_SECRET_KEY })))
        }
        5 => {
            runtime.stage = 6;
            Ok(host("storage.getCursor", json!({})))
        }
        6 => {
            runtime.stage = 7;
            Ok(host("storage.getPendingRequest", json!({})))
        }
        7 => {
            runtime.stage = 8;
            Ok(host("secrets.list", json!({ "prefix": SECRET_PREFIX })))
        }
        8 => {
            if runtime.engine.is_some() {
                runtime.stage = 23;
                return Ok(Step::Continue);
            }
            runtime.stage = 9;
            Ok(host("secrets.get", json!({ "key": SIGNER_KEY })))
        }
        9 => {
            if runtime.scratch["signer"].as_array().is_some() {
                runtime.stage = 20;
                return Ok(Step::Continue);
            }
            let (signer, public_key) = Engine::new_signer()?;
            runtime.scratch["signer"] = json!(signer);
            runtime.scratch["mlsPublic"] = json!(public_key);
            runtime.stage = 10;
            Ok(host("secrets.put", json!({ "key": SIGNER_KEY, "value": signer })))
        }
        10 => {
            runtime.stage = 20;
            Ok(Step::Continue)
        }
        20 => {
            if !runtime.credential.is_empty() {
                runtime.stage = 21;
                return Ok(Step::Continue);
            }
            let mls_public = bytes_field(&runtime.scratch, "mlsPublic");
            let signature = sign_credential(runtime, &mls_public)?;
            runtime.stage = 21;
            Ok(host(
                "relay.issueCredential",
                json!({
                    "userId": runtime.user_id,
                    "mlsPublicKey": mls_public,
                    "userSignature": signature,
                }),
            ))
        }
        21 => {
            if runtime.engine.is_none() {
                let signer = bytes_field(&runtime.scratch, "signer");
                let engine = Engine::create_from_stored_signer(
                    runtime.device.clone(),
                    runtime.user_id.clone(),
                    &signer,
                    runtime.credential.clone(),
                )?;
                runtime.key_package = engine.key_package_bytes().to_vec();
                runtime.engine = Some(engine);
            }
            runtime.stage = 22;
            save_device(runtime)
        }
        22 => {
            runtime.stage = 23;
            Ok(Step::Continue)
        }
        23 => {
            runtime.stage = 24;
            Ok(host("storage.setUserId", json!({ "userId": hex(&runtime.user_id) })))
        }
        24 => finish_restore(runtime),
        _ => Ok(Step::Done),
    }
}

fn finish_restore(runtime: &mut Runtime) -> Result<Step, String> {
    runtime.work = Work::Idle;
    runtime.result = json!({
        "device": hex(&runtime.device),
        "userId": hex(&runtime.user_id),
        "identity": {
            "userId": runtime.user_id,
            "deviceId": runtime.device,
        },
    });
    Ok(Step::Done)
}

fn identity_complete(runtime: &Runtime) -> bool {
    runtime.user_id.len() == 16
        && runtime.device.len() == 16
        && runtime.user_secret.len() == 32
        && runtime.device_secret.len() == 32
}

fn begin_registration(runtime: &mut Runtime) -> Result<Step, String> {
    let Work::Restore(restore) = &mut runtime.work else {
        return Err("restore is missing".to_string());
    };
    if restore.register_attempt >= 8 {
        return Err("relay identity registration failed".to_string());
    }
    restore.register_attempt += 1;
    runtime.user_secret = random_bytes(32)?;
    runtime.device_secret = random_bytes(32)?;
    runtime.user_id.clear();
    runtime.device.clear();
    let user_public = public_key(&runtime.user_secret)?;
    let device_public = public_key(&runtime.device_secret)?;
    runtime.stage = 15;
    Ok(host(
        "relay.registerUser",
        json!({
            "userPublicKey": user_public,
            "devicePublicKey": device_public,
        }),
    ))
}

fn identity_bytes(runtime: &Runtime) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&StoredIdentity {
        user_id: Some(runtime.user_id.clone()),
        device_id: Some(runtime.device.clone()),
        user_secret: runtime.user_secret.clone(),
        device_secret: runtime.device_secret.clone(),
    })
    .map_err(|err| err.to_string())
}

fn sign_credential(runtime: &Runtime, mls_public_key: &[u8]) -> Result<Vec<u8>, String> {
    let bytes = ee2e_message_relay::credential_request_bytes(&runtime.user_id, mls_public_key);
    sign_secret(&runtime.user_secret, &bytes)
}

fn sign_secret(secret: &[u8], bytes: &[u8]) -> Result<Vec<u8>, String> {
    let secret: [u8; 32] = secret
        .try_into()
        .map_err(|_| "relay identity secret is invalid".to_string())?;
    Ok(SigningKey::from_bytes(&secret).sign(bytes).to_bytes().to_vec())
}

fn sign_message(runtime: &Runtime, group: &[u8], epoch: u64, message: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let bytes = ee2e_message_relay::signed_message_bytes(group, epoch, &runtime.user_id, &runtime.device, message);
    Ok((
        sign_secret(&runtime.user_secret, &bytes)?,
        sign_secret(&runtime.device_secret, &bytes)?,
    ))
}

fn relay_send(runtime: &Runtime, group: Value, epoch: Value, message: Value) -> Result<Step, String> {
    let group_bytes = value_bytes(&group)?;
    let epoch_number = epoch.as_u64().ok_or_else(|| "epoch is missing".to_string())?;
    let message_bytes = value_bytes(&message)?;
    let (user_signature, device_signature) = sign_message(runtime, &group_bytes, epoch_number, &message_bytes)?;
    Ok(host(
        "relay.send",
        json!({
            "group": group,
            "epoch": epoch,
            "message": message,
            "userId": runtime.user_id,
            "deviceId": runtime.device,
            "userSignature": user_signature,
            "deviceSignature": device_signature,
        }),
    ))
}

fn value_bytes(value: &Value) -> Result<Vec<u8>, String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_u64().map(|byte| byte as u8))
                .collect()
        })
        .ok_or_else(|| "relay message is missing".to_string())
}

fn public_key(secret: &[u8]) -> Result<Vec<u8>, String> {
    let secret: [u8; 32] = secret
        .try_into()
        .map_err(|_| "relay identity secret is invalid".to_string())?;
    Ok(SigningKey::from_bytes(&secret).verifying_key().as_bytes().to_vec())
}

fn random_bytes(len: usize) -> Result<Vec<u8>, String> {
    let mut bytes = vec![0u8; len];
    fill_random(&mut bytes)?;
    Ok(bytes)
}

fn fill_random(dest: &mut [u8]) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        getrandom_02::getrandom(dest).map_err(|err| err.to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rand::RngCore;
        rand::rngs::OsRng.fill_bytes(dest);
        Ok(())
    }
}

fn start_step(runtime: &mut Runtime) -> Result<Step, String> {
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            Ok(host("relay.start", json!({ "device": runtime.device })))
        }
        1 => {
            runtime.stage = 2;
            Ok(host("relay.pullWelcomes", json!({})))
        }
        2 => {
            runtime.work = Work::Welcome;
            runtime.stage = 0;
            runtime.scratch["started"] = json!(true);
            Ok(Step::Continue)
        }
        _ => Ok(Step::Done),
    }
}

fn incoming_step(runtime: &mut Runtime) -> Result<Step, String> {
    if runtime.stage == 0 && runtime.queue.is_empty() {
        runtime.work = Work::Idle;
        runtime.result = json!({ "changed": runtime.changed });
        return Ok(Step::Done);
    }
    let item = if runtime.stage == 0 {
        let item = runtime.queue.front().cloned().ok_or_else(|| "missing item".to_string())?;
        runtime.scratch = json!({ "item": item_json(&item) });
        item
    } else {
        item_of(runtime.scratch["item"].clone())
    };
    let group_id = hex(&item.group);
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            runtime.scratch = json!({ "item": item_json(&item) });
            let engine = runtime.engine.as_mut().ok_or_else(|| "session is missing".to_string())?;
            match engine.decrypt(&item.group, &item.message) {
                Ok(text) => {
                    runtime.scratch["plain"] = json!(text);
                    runtime.scratch["failed"] = json!(false);
                }
                Err(_) => {
                    runtime.scratch["failed"] = json!(true);
                }
            }
            Ok(host("now", json!({})))
        }
        1 => {
            runtime.stage = 2;
            Ok(host(
                "storage.rememberMembers",
                json!({
                    "groupId": group_id,
                    "epoch": item.epoch,
                    "members": [hex(&runtime.user_id), hex(&item.sender)],
                }),
            ))
        }
        2 => {
            let now = runtime.scratch["now"].as_u64().unwrap_or(0);
            if runtime.scratch["failed"].as_bool().unwrap_or(false) {
                runtime.stage = 3;
                return Ok(host(
                    "storage.storeFailed",
                    json!({
                        "groupId": group_id,
                        "sequenceNumber": item.sequence_number,
                        "epoch": item.epoch,
                        "serverReceivedAt": item.server_received_at,
                        "receivedAt": now,
                        "sendAt": now,
                        "senderId": hex(&item.sender),
                    }),
                ));
            }
            let payload = parse_application(runtime.scratch["plain"].as_str().unwrap_or(""));
            runtime.scratch["payload"] = payload.clone();
            runtime.stage = 3;
            if payload["type"] == "acknowledgement" {
                Ok(host(
                    "storage.storeAcknowledgement",
                    json!({
                        "groupId": group_id,
                        "sequenceNumber": item.sequence_number,
                        "epoch": item.epoch,
                        "serverReceivedAt": item.server_received_at,
                        "receivedAt": now,
                        "sendAt": payload["sendAt"],
                        "senderId": hex(&item.sender),
                        "payload": payload,
                    }),
                ))
            } else {
                Ok(host(
                    "storage.storeIncoming",
                    json!({
                        "groupId": group_id,
                        "sequenceNumber": item.sequence_number,
                        "epoch": item.epoch,
                        "serverReceivedAt": item.server_received_at,
                        "receivedAt": now,
                        "sendAt": payload["sendAt"],
                        "senderId": hex(&item.sender),
                        "payload": payload,
                    }),
                ))
            }
        }
        3 => {
            runtime.processed_since_ack += 1;
            runtime.queue.pop_front();
            if !runtime.changed.iter().any(|item| item == &group_id) {
                runtime.changed.push(group_id.clone());
            }
            runtime.stage = 4;
            Ok(host("storage.getMissing", json!({ "groupId": group_id })))
        }
        4 => {
            runtime.stage = 5;
            Ok(host("now", json!({})))
        }
        5 => {
            let now = runtime.scratch["now"].as_u64().unwrap_or(0);
            let due = runtime.processed_since_ack >= ACK_COUNT
                || (runtime.last_ack_check > 0 && now.saturating_sub(runtime.last_ack_check) >= ACK_WAIT_MS);
            if due {
                runtime.stage = 6;
                return Ok(host(
                    "storage.unackedRange",
                    json!({ "groupId": group_id }),
                ));
            }
            runtime.stage = 0;
            Ok(Step::Continue)
        }
        6 => {
            if runtime.scratch["unacked"].is_null() {
                runtime.processed_since_ack = 0;
                runtime.last_ack_check = runtime.scratch["now"].as_u64().unwrap_or(0);
                runtime.stage = 0;
                return Ok(Step::Continue);
            }
            runtime.stage = 7;
            send_ack(runtime, &group_id)
        }
        7 => {
            runtime.stage = 8;
            relay_send(
                runtime,
                runtime.scratch["ack"]["group"].clone(),
                runtime.scratch["ack"]["epoch"].clone(),
                runtime.scratch["ack"]["message"].clone(),
            )
        }
        8 => {
            runtime.processed_since_ack = 0;
            runtime.last_ack_check = runtime.scratch["now"].as_u64().unwrap_or(0);
            runtime.stage = 0;
            Ok(Step::Continue)
        }
        _ => Ok(Step::Done),
    }
}

fn send_ack(runtime: &mut Runtime, group_id: &str) -> Result<Step, String> {
    let range = runtime.scratch["unacked"].clone();
    let from = range["from"].as_u64().unwrap_or(0);
    let until = range["until"].as_u64().unwrap_or(0);
    let status = range["status"].as_str().unwrap_or("processed");
    let payload = ee2e_message_relay::encode_acknowledgement(from as i64, until as i64, status)?;
    let payload = String::from_utf8(payload).map_err(|err| err.to_string())?;
    let group = from_hex(group_id)?;
    let engine = runtime.engine.as_mut().ok_or_else(|| "session is missing".to_string())?;
    let (epoch, message) = engine.encrypt_payload(&group, payload.as_bytes())?;
    runtime.scratch["ack"] = json!({
        "payload": payload,
        "epoch": epoch,
        "message": message,
        "group": group,
    });
    Ok(host(
        "storage.storeOutgoing",
        json!({
            "id": format!("{group_id}-ack"),
            "groupId": group_id,
            "type": "acknowledgement",
            "payload": payload,
            "createdAt": runtime.scratch["now"],
        }),
    ))
}

fn welcome_step(runtime: &mut Runtime) -> Result<Step, String> {
    if runtime.welcomes.is_empty() {
        if runtime.scratch["started"].as_bool().unwrap_or(false) {
            runtime.stage = 10;
            runtime.work = Work::Start;
            runtime.scratch["started"] = json!(false);
            return Ok(host("relay.pull", json!({ "after": runtime.cursor })));
        }
        runtime.work = Work::Idle;
        return Ok(Step::Done);
    }
    let welcome = runtime.welcomes.front().cloned().ok_or_else(|| "missing welcome".to_string())?;
    let group_id = hex(&welcome.group);
    match runtime.stage {
        0 => {
            if runtime.profiles.contains_key(&group_id) {
                runtime.stage = 5;
                return Ok(host("relay.removeWelcome", json!({ "group": welcome.group })));
            }
            if runtime.pending.is_none() {
                runtime.welcomes.pop_front();
                return Ok(Step::Continue);
            }
            let engine = runtime.engine.as_mut().ok_or_else(|| "session is missing".to_string())?;
            let (group, epoch) = engine.join(&welcome.welcome)?;
            if group != welcome.group {
                return Err("welcome belongs to another group".to_string());
            }
            runtime.scratch = json!({ "epoch": epoch, "group": group_id });
            runtime.stage = 1;
            Ok(host("now", json!({})))
        }
        1 => {
            let pending = runtime.pending.clone().ok_or_else(|| "pending request is missing".to_string())?;
            let profile = Profile {
                group: welcome.group.clone(),
                practice: pending.practice.id,
                name: pending.practice.name,
                address: pending.practice.address,
                epoch: welcome.epoch,
            };
            runtime.profiles.insert(group_id.clone(), profile.clone());
            runtime.stage = 2;
            Ok(host(
                "storage.putProfile",
                json!({
                    "group": group_id,
                    "practice": profile.practice,
                    "name": profile.name,
                    "address": profile.address,
                    "epoch": profile.epoch,
                }),
            ))
        }
        2 => {
            runtime.stage = 3;
            Ok(host(
                "secrets.put",
                json!({
                    "key": format!("{SECRET_PREFIX}{group_id}"),
                    "value": serde_json::to_vec(&GroupSecret { welcome: welcome.welcome.clone(), epoch: welcome.epoch }).unwrap_or_default(),
                }),
            ))
        }
        3 => {
            runtime.stage = 4;
            save_device(runtime)
        }
        4 => {
            runtime.pending = None;
            runtime.stage = 5;
            Ok(host("storage.deletePendingRequest", json!({})))
        }
        5 => {
            runtime.welcomes.pop_front();
            runtime.stage = 0;
            if runtime.scratch.get("group").is_some() {
                return Ok(host("relay.removeWelcome", json!({ "group": welcome.group })));
            }
            Ok(Step::Continue)
        }
        _ => Ok(Step::Done),
    }
}

fn send_step(runtime: &mut Runtime) -> Result<Step, String> {
    let (group_id, text, request) = match &runtime.work {
        Work::Send { group_id, text, request } => (group_id.clone(), text.clone(), request.clone()),
        _ => return Err("send is missing".to_string()),
    };
    let message = if request.is_some() {
        serde_json::to_string(&request.clone().unwrap_or(Value::Null)).unwrap_or_default()
    } else {
        checked_message(&text)?
    };
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            Ok(host("now", json!({})))
        }
        1 => {
            let now = runtime.scratch["now"].as_u64().unwrap_or(0);
            let pending = Outgoing {
                id: format!("{group_id}-{now}"),
                group_id: group_id.clone(),
                kind: if request.is_some() { "request".to_string() } else { "text".to_string() },
                payload: message.clone(),
                created_at: now,
            };
            runtime.scratch["pending"] = serde_json::to_value(&pending).unwrap_or(Value::Null);
            runtime.stage = 2;
            Ok(host("storage.storeOutgoing", serde_json::to_value(&pending).unwrap_or(Value::Null)))
        }
        2 => {
            let group = from_hex(&group_id)?;
            let engine = runtime.engine.as_mut().ok_or_else(|| "session is missing".to_string())?;
            let payload = if let Some(request) = request.clone() {
                request_payload(&request, runtime.scratch["now"].as_u64().unwrap_or(0))?
            } else {
                text_payload(&message, runtime.scratch["now"].as_u64().unwrap_or(0))?
            };
            let (epoch, cipher) = engine.encrypt_payload(&group, payload.as_bytes())?;
            runtime.scratch["epoch"] = json!(epoch);
            runtime.scratch["cipher"] = json!(cipher);
            runtime.stage = 3;
            relay_send(runtime, json!(group), json!(epoch), json!(cipher))
        }
        3 => {
            runtime.stage = 4;
            save_device(runtime)
        }
        4 => {
            let pending: Outgoing = serde_json::from_value(runtime.scratch["pending"].clone()).map_err(|err| err.to_string())?;
            let posted: Posted = serde_json::from_value(runtime.scratch["posted"].clone()).unwrap_or(Posted {
                sequence_number: 0,
                epoch: runtime.scratch["epoch"].as_u64().unwrap_or(0),
                sender: runtime.user_id.clone(),
                server_received_at: runtime.scratch["now"].as_u64().unwrap_or(0),
            });
            runtime.stage = 5;
            Ok(host(
                "storage.completeOutgoing",
                json!({
                    "pending": pending,
                    "sequenced": {
                        "groupId": group_id,
                        "sequenceNumber": posted.sequence_number,
                        "epoch": posted.epoch,
                        "serverReceivedAt": posted.server_received_at,
                        "receivedAt": runtime.scratch["now"],
                        "sendAt": pending.created_at,
                        "senderId": hex(&runtime.user_id),
                        "payload": outgoing_payload(&pending),
                    }
                }),
            ))
        }
        5 => {
            runtime.changed.push(group_id);
            runtime.work = Work::Idle;
            runtime.result = json!({ "sent": true });
            Ok(Step::Done)
        }
        _ => Ok(Step::Done),
    }
}

fn load_step(runtime: &mut Runtime) -> Result<Step, String> {
    let group_id = match &runtime.work {
        Work::Load { group_id } => group_id.clone(),
        _ => return Err("group is missing".to_string()),
    };
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            Ok(host("storage.getLastMessages", json!({ "groupId": group_id })))
        }
        1 => {
            let messages: Vec<ChatMessage> = serde_json::from_value(runtime.scratch["messages"].clone()).unwrap_or_default();
            if let Some(group) = runtime.groups.get_mut(&group_id) {
                group.messages = messages.clone();
            }
            runtime.result = serde_json::to_value(messages).unwrap_or(Value::Null);
            runtime.work = Work::Idle;
            Ok(Step::Done)
        }
        _ => Ok(Step::Done),
    }
}

fn conversations_step(runtime: &mut Runtime) -> Result<Step, String> {
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            Ok(host("storage.getConversationSummaries", json!({})))
        }
        1 => {
            let stored: Vec<StoredConversation> = serde_json::from_value(runtime.scratch["summaries"].clone()).unwrap_or_default();
            let mut summaries = summaries_of(runtime, stored);
            summaries.sort_by(|left, right| right.received_at.cmp(&left.received_at));
            runtime.conversations.summaries = summaries.clone();
            runtime.result = serde_json::to_value(summaries).unwrap_or(Value::Null);
            runtime.work = Work::Idle;
            Ok(Step::Done)
        }
        _ => Ok(Step::Done),
    }
}

fn mark_read_step(runtime: &mut Runtime) -> Result<Step, String> {
    let group_id = match &runtime.work {
        Work::MarkRead { group_id } => group_id.clone(),
        _ => return Err("group is missing".to_string()),
    };
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            Ok(host("storage.markRead", json!({ "groupId": group_id })))
        }
        1 => {
            if runtime.scratch["readRange"].is_null() {
                runtime.work = Work::Conversations;
                runtime.stage = 0;
                return Ok(Step::Continue);
            }
            runtime.stage = 2;
            Ok(host("now", json!({})))
        }
        2 => {
            runtime.stage = 3;
            send_read_ack(runtime, &group_id)
        }
        3 => {
            runtime.stage = 4;
            relay_send(
                runtime,
                runtime.scratch["ack"]["group"].clone(),
                runtime.scratch["ack"]["epoch"].clone(),
                runtime.scratch["ack"]["message"].clone(),
            )
        }
        4 => {
            runtime.stage = 5;
            save_device(runtime)
        }
        5 => {
            runtime.stage = 6;
            Ok(host(
                "storage.completeOutgoing",
                json!({
                    "pending": {
                        "id": format!("{group_id}-ack"),
                        "groupId": group_id,
                        "type": "acknowledgement",
                        "payload": runtime.scratch["ack"]["payload"],
                        "createdAt": runtime.scratch["now"],
                    },
                    "sequenced": {
                        "groupId": group_id,
                        "sequenceNumber": runtime.scratch["posted"]["sequenceNumber"],
                        "epoch": runtime.scratch["posted"]["epoch"],
                        "serverReceivedAt": runtime.scratch["posted"]["serverReceivedAt"],
                        "receivedAt": runtime.scratch["now"],
                        "sendAt": runtime.scratch["now"],
                        "senderId": hex(&runtime.user_id),
                        "payload": {
                            "type": "acknowledgement",
                            "acknowledgedFrom": runtime.scratch["readRange"]["from"],
                            "acknowledgedUntil": runtime.scratch["readRange"]["until"],
                            "status": "read",
                            "sendAt": runtime.scratch["now"],
                        },
                    }
                }),
            ))
        }
        6 => {
            if !runtime.changed.iter().any(|item| item == &group_id) {
                runtime.changed.push(group_id);
            }
            runtime.work = Work::Conversations;
            runtime.stage = 0;
            Ok(Step::Continue)
        }
        _ => Ok(Step::Done),
    }
}

fn apply_mark_read(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    match runtime.stage {
        1 => {
            runtime.scratch["readRange"] = result;
            Ok(())
        }
        2 => {
            runtime.scratch["now"] = result;
            Ok(())
        }
        4 => {
            runtime.scratch["posted"] = result;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn send_read_ack(runtime: &mut Runtime, group_id: &str) -> Result<Step, String> {
    let from = runtime.scratch["readRange"]["from"].as_u64().unwrap_or(0);
    let until = runtime.scratch["readRange"]["until"].as_u64().unwrap_or(0);
    let payload = ee2e_message_relay::encode_acknowledgement(from as i64, until as i64, "read")?;
    let payload = String::from_utf8(payload).map_err(|err| err.to_string())?;
    let group = from_hex(group_id)?;
    let engine = runtime.engine.as_mut().ok_or_else(|| "session is missing".to_string())?;
    let (epoch, message) = engine.encrypt_payload(&group, payload.as_bytes())?;
    runtime.scratch["ack"] = json!({
        "payload": payload,
        "epoch": epoch,
        "message": message,
        "group": group,
    });
    Ok(host(
        "storage.storeOutgoing",
        json!({
            "id": format!("{group_id}-ack"),
            "groupId": group_id,
            "type": "acknowledgement",
            "payload": payload,
            "createdAt": runtime.scratch["now"],
        }),
    ))
}

fn summaries_of(runtime: &Runtime, stored: Vec<StoredConversation>) -> Vec<ConversationSummary> {
    let mut summaries: Vec<ConversationSummary> = runtime
        .profiles
        .values()
        .map(|profile| {
            let group = hex(&profile.group);
            let found = stored.iter().find(|item| item.group_id == group);
            let last_message = found.and_then(|item| item.last_message.clone());
            ConversationSummary {
                group,
                practice: profile.practice.clone(),
                name: profile.name.clone(),
                address: profile.address.clone(),
                received_at: last_message.as_ref().map(|message| message.received_at).unwrap_or(0),
                last_message,
                unread_count: found.map(|item| item.unread_count).unwrap_or(0),
            }
        })
        .collect();
    for item in stored {
        if summaries.iter().any(|summary| summary.group == item.group_id) {
            continue;
        }
        summaries.push(ConversationSummary {
            group: item.group_id.clone(),
            practice: String::new(),
            name: item.group_id.clone(),
            address: String::new(),
            received_at: item.last_message.as_ref().map(|message| message.received_at).unwrap_or(0),
            last_message: item.last_message,
            unread_count: item.unread_count,
        });
    }
    summaries
}

fn key_package_step(runtime: &mut Runtime) -> Result<Step, String> {
    match runtime.stage {
        0 => {
            if runtime.engine.is_none() {
                return Err("session is missing".to_string());
            }
            let engine = runtime.engine.as_mut().ok_or_else(|| "session is missing".to_string())?;
            if runtime.key_package.is_empty() {
                runtime.key_package = engine.key_package_bytes().to_vec();
            } else {
                runtime.key_package = engine.create_key_package()?;
            }
            runtime.stage = 1;
            save_device(runtime)
        }
        1 => {
            runtime.result = json!({ "keyPackage": runtime.key_package });
            runtime.work = Work::Idle;
            Ok(Step::Done)
        }
        _ => Ok(Step::Done),
    }
}

fn groups_step(runtime: &mut Runtime) -> Result<Step, String> {
    let groups: Vec<Value> = runtime
        .profiles
        .values()
        .map(|profile| {
            json!({
                "group": hex(&profile.group),
                "practice": profile.practice,
                "name": profile.name,
                "address": profile.address,
                "epoch": profile.epoch,
            })
        })
        .collect();
    runtime.result = json!(groups);
    runtime.work = Work::Idle;
    Ok(Step::Done)
}

fn closed_step(runtime: &mut Runtime) -> Result<Step, String> {
    runtime.abandoned.clear();
    runtime.retried.clear();
    runtime.work = Work::Idle;
    Ok(Step::Done)
}

fn retry_step(runtime: &mut Runtime) -> Result<Step, String> {
    let group_id = match &runtime.work {
        Work::Retry { group_id } => group_id.clone(),
        _ => return Err("group is missing".to_string()),
    };
    match runtime.stage {
        0 => {
            runtime.stage = 1;
            Ok(host("storage.getMissing", json!({ "groupId": group_id })))
        }
        1 => {
            runtime.stage = 2;
            Ok(host("relay.pull", json!({ "after": "0" })))
        }
        2 => {
            let missing: Missing = serde_json::from_value(runtime.scratch["missing"].clone()).unwrap_or(Missing {
                sequences: Vec::new(),
                failed: Vec::new(),
            });
            let pulled: Vec<Pulled> = serde_json::from_value(runtime.scratch["pulled"].clone()).unwrap_or_default();
            let needed: HashSet<u64> = missing.sequences.into_iter().chain(missing.failed).collect();
            let mut found = HashSet::new();
            for item in pulled {
                if hex(&item.group) != group_id {
                    continue;
                }
                if needed.contains(&item.sequence_number) && !runtime.abandoned.contains(&(group_id.clone(), item.sequence_number)) {
                    found.insert(item.sequence_number);
                    runtime.retried.insert((group_id.clone(), item.sequence_number));
                    runtime.queue.push_back(IncomingItem {
                        id: item.id,
                        group: item.group,
                        message: item.message,
                        epoch: item.epoch,
                        sequence_number: item.sequence_number,
                        sender: item.sender,
                        server_received_at: item.server_received_at,
                    });
                }
            }
            for sequence in needed {
                if !found.contains(&sequence) {
                    runtime.abandoned.insert((group_id.clone(), sequence));
                }
            }
            runtime.work = Work::Incoming;
            runtime.stage = 0;
            Ok(Step::Continue)
        }
        _ => Ok(Step::Done),
    }
}

fn apply_host(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    match &runtime.work {
        Work::Restore(_) => apply_restore(runtime, result),
        Work::Start => apply_start(runtime, result),
        Work::Incoming => apply_incoming(runtime, result),
        Work::Welcome => apply_welcome(runtime, result),
        Work::Send { .. } => apply_send(runtime, result),
        Work::Load { .. } => {
            runtime.scratch["messages"] = result;
            Ok(())
        }
        Work::Conversations => {
            runtime.scratch["summaries"] = result;
            Ok(())
        }
        Work::MarkRead { .. } => apply_mark_read(runtime, result),
        Work::KeyPackage => Ok(()),
        Work::Retry { .. } => apply_retry(runtime, result),
        Work::Prepare { .. } => Ok(()),
        _ => Ok(()),
    }
}

fn apply_restore(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    match runtime.stage {
        1 => {
            if !result.is_null() {
                let stored: StoredIdentity = decode_store(&result)?;
                runtime.user_secret = stored.user_secret.clone();
                runtime.device_secret = stored.device_secret.clone();
                if let (Some(user_id), Some(device_id)) = (stored.user_id.clone(), stored.device_id.clone()) {
                    runtime.user_id = user_id;
                    runtime.device = device_id;
                }
                let Work::Restore(restore) = &mut runtime.work else {
                    return Ok(());
                };
                restore.identity = Some(stored);
            }
            Ok(())
        }
        2 => {
            if result.as_bool() != Some(true) {
                runtime.stage = 3;
            }
            Ok(())
        }
        16 => {
            let profiles = result.as_array().cloned().unwrap_or_default();
            for value in profiles {
                let group = value["group"].as_str().unwrap_or("").to_string();
                if group.is_empty() {
                    continue;
                }
                let profile = Profile {
                    group: from_hex(&group).unwrap_or_default(),
                    practice: value["practice"].as_str().unwrap_or("").to_string(),
                    name: value["name"].as_str().unwrap_or("").to_string(),
                    address: value["address"].as_str().unwrap_or("").to_string(),
                    epoch: value["epoch"].as_u64().unwrap_or(0),
                };
                runtime.profiles.insert(group, profile);
            }
            Ok(())
        }
        5 => {
            if !result.is_null() {
                let secret: DeviceSecret = decode_store(&result)?;
                runtime.key_package = secret.key_package;
                runtime.credential = secret.credential;
                if !secret.mls.is_empty() {
                    runtime.engine = Some(Engine::open(&secret.mls)?);
                }
            }
            Ok(())
        }
        6 => {
            if let Some(cursor) = result.as_str() {
                if !cursor.is_empty() {
                    runtime.cursor = cursor.to_string();
                }
            }
            Ok(())
        }
        7 => {
            if !result.is_null() {
                runtime.pending = serde_json::from_value(result).ok();
            }
            Ok(())
        }
        8 => {
            let Work::Restore(restore) = &mut runtime.work else {
                return Ok(());
            };
            restore.secrets = result
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect();
            Ok(())
        }
        9 => {
            if !result.is_null() {
                let signer = store_bytes(&result).unwrap_or_default();
                if !signer.is_empty() {
                    let parsed: openmls_basic_credential::SignatureKeyPair =
                        serde_json::from_slice(&signer).map_err(|err| err.to_string())?;
                    runtime.scratch["signer"] = json!(signer);
                    runtime.scratch["mlsPublic"] = json!(parsed.public().to_vec());
                }
            }
            Ok(())
        }
        15 => {
            if result.get("conflict").and_then(Value::as_bool) == Some(true) {
                runtime.stage = 3;
                return Ok(());
            }
            let user_id = bytes_field(&result, "userId");
            let device_id = bytes_field(&result, "deviceId");
            if user_id.len() != 16 || device_id.len() != 16 {
                return Err("the relay did not register the user".to_string());
            }
            runtime.user_id = user_id;
            runtime.device = device_id;
            runtime.stage = 13;
            Ok(())
        }
        21 => {
            let leaf = bytes_field(&result, "leaf");
            let ca = bytes_field(&result, "ca");
            if leaf.is_empty() || ca.is_empty() {
                return Err("the relay did not issue a credential".to_string());
            }
            runtime.credential = ee2e_message_relay::encode_x509_credential(&leaf, &ca);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn apply_start(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    if runtime.stage == 2 {
        let welcomes = result.as_array().cloned().unwrap_or_default();
        for welcome in welcomes {
            runtime.welcomes.push_back(welcome_of(welcome));
        }
    }
    if runtime.stage == 10 {
        let items = result.as_array().cloned().unwrap_or_default();
        for item in items {
            runtime.queue.push_back(pulled_item(item));
        }
        runtime.work = Work::Incoming;
        runtime.stage = 0;
    }
    Ok(())
}

fn apply_incoming(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    match runtime.stage {
        1 => {
            runtime.scratch["now"] = result;
            Ok(())
        }
        4 => {
            runtime.scratch["missing"] = result.clone();
            let missing: Missing = serde_json::from_value(result).unwrap_or(Missing {
                sequences: Vec::new(),
                failed: Vec::new(),
            });
            let group_id = runtime.changed.last().cloned().unwrap_or_default();
            let mut pending = false;
            for sequence in missing.sequences.iter().chain(missing.failed.iter()) {
                let key = (group_id.clone(), *sequence);
                if runtime.abandoned.contains(&key) {
                    continue;
                }
                if runtime.retried.contains(&key) {
                    runtime.abandoned.insert(key);
                    continue;
                }
                pending = true;
            }
            if pending {
                runtime.work = Work::Retry { group_id };
                runtime.stage = 1;
            }
            Ok(())
        }
        5 => {
            runtime.scratch["now"] = result;
            Ok(())
        }
        6 => {
            runtime.scratch["unacked"] = result;
            Ok(())
        }
        7 => Ok(()),
        _ => Ok(()),
    }
}

fn apply_welcome(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    if runtime.stage == 1 {
        runtime.scratch["now"] = result;
    }
    Ok(())
}

fn apply_send(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    match runtime.stage {
        1 => {
            runtime.scratch["now"] = result;
            Ok(())
        }
        3 => {
            runtime.scratch["posted"] = result;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn apply_retry(runtime: &mut Runtime, result: Value) -> Result<(), String> {
    match runtime.stage {
        1 => {
            runtime.scratch["missing"] = result;
            Ok(())
        }
        2 => {
            runtime.scratch["pulled"] = result;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn prepare_step(runtime: &mut Runtime) -> Result<Step, String> {
    let (practice, text) = match &runtime.work {
        Work::Prepare { practice, text } => (practice.clone(), text.clone()),
        _ => return Err("prepare is missing".to_string()),
    };
    match runtime.stage {
        0 => {
            runtime.pending = Some(PendingRequest {
                practice: practice.clone(),
                text: text.clone(),
            });
            runtime.stage = 1;
            Ok(host(
                "storage.putPendingRequest",
                json!({
                    "practice": {
                        "id": practice.id,
                        "name": practice.name,
                        "address": practice.address,
                    },
                    "text": text,
                }),
            ))
        }
        1 => {
            runtime.work = Work::KeyPackage;
            runtime.stage = 0;
            Ok(Step::Continue)
        }
        _ => Ok(Step::Done),
    }
}

fn save_device(runtime: &Runtime) -> Result<Step, String> {
    let engine = runtime.engine.as_ref().ok_or_else(|| "session is missing".to_string())?;
    let secret = DeviceSecret {
        device: runtime.device.clone(),
        user_id: runtime.user_id.clone(),
        credential: engine.credential().to_vec(),
        key_package: runtime.key_package.clone(),
        mls: engine.snapshot()?,
    };
    Ok(host(
        "secrets.put",
        json!({ "key": DEVICE_SECRET_KEY, "value": serde_json::to_vec(&secret).unwrap_or_default() }),
    ))
}

fn host(op: &str, args: Value) -> Step {
    Step::Host(json!({ "name": op, "args": args }))
}

fn step_error(error: &str) -> Value {
    json!({ "kind": "error", "error": error })
}

fn encode_step(value: Value) -> Vec<u8> {
    serde_json::to_vec(&value).unwrap_or_default()
}

fn parse_application(value: &str) -> Value {
    let parsed: Value = serde_json::from_str(value).unwrap_or(Value::Null);
    let send_at = parsed
        .get("sendAt")
        .or_else(|| parsed.get("send_at"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if parsed.get("type").and_then(Value::as_str) == Some("request") {
        return json!({
            "type": "request",
            "requestType": parsed.get("requestType").or_else(|| parsed.get("request_type")).and_then(Value::as_str).unwrap_or(""),
            "requestId": parsed.get("requestId").or_else(|| parsed.get("request_id")).and_then(Value::as_str).unwrap_or(""),
            "requestSequenceNumber": parsed.get("requestSequenceNumber").or_else(|| parsed.get("request_sequence_number")).and_then(Value::as_i64).unwrap_or(0),
            "command": parsed.get("command").cloned().unwrap_or(Value::Null),
            "sendAt": send_at,
        });
    }
    if parsed.get("type").and_then(Value::as_str) == Some("acknowledgement") {
        return json!({
            "type": "acknowledgement",
            "acknowledgedFrom": parsed.get("acknowledgedFrom").or_else(|| parsed.get("acknowledged_from")).and_then(Value::as_u64).unwrap_or(0),
            "acknowledgedUntil": parsed.get("acknowledgedUntil").or_else(|| parsed.get("acknowledged_until")).and_then(Value::as_u64).unwrap_or(0),
            "status": parsed.get("status").and_then(Value::as_str).unwrap_or("processed"),
            "sendAt": send_at,
        });
    }
    json!({
        "type": "text",
        "text": parsed.get("text").and_then(Value::as_str).unwrap_or(value),
        "sendAt": send_at,
    })
}

fn outgoing_payload(pending: &Outgoing) -> Value {
    if pending.kind == "request" {
        let parsed: Value = serde_json::from_str(&pending.payload).unwrap_or(Value::Null);
        return json!({
            "type": "request",
            "requestType": parsed.get("requestType").and_then(Value::as_str).unwrap_or(""),
            "requestId": parsed.get("requestId").and_then(Value::as_str).unwrap_or(""),
            "requestSequenceNumber": parsed.get("requestSequenceNumber").and_then(Value::as_i64).unwrap_or(0),
            "command": parsed.get("command").cloned().unwrap_or(Value::Null),
            "sendAt": pending.created_at,
        });
    }
    json!({ "type": "text", "text": pending.payload, "sendAt": pending.created_at })
}

fn request_payload(request: &Value, send_at: u64) -> Result<String, String> {
    let request_type = request.get("requestType").and_then(Value::as_str).unwrap_or("");
    let request_id = request.get("requestId").and_then(Value::as_str).unwrap_or("");
    let sequence = request.get("requestSequenceNumber").and_then(Value::as_i64).unwrap_or(-1);
    let command = request.get("command").cloned().unwrap_or(Value::Null);
    if request_type.is_empty() || request_id.is_empty() || sequence < 0 || !command.is_object() {
        return Err("request message is invalid".to_string());
    }
    Ok(json!({
        "v": 1,
        "id": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
        "ts": send_at,
        "body": {
            "t": "request",
            "requestType": request_type,
            "requestId": request_id,
            "requestSequenceNumber": sequence,
            "command": command,
        },
    })
    .to_string())
}

fn text_payload(text: &str, send_at: u64) -> Result<String, String> {
    Ok(json!({
        "v": 1,
        "id": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
        "ts": send_at,
        "body": { "t": "note", "text": text },
    })
    .to_string())
}

fn checked_message(text: &str) -> Result<String, String> {
    let message = text.trim().to_string();
    if message.is_empty() || message.chars().count() > 4000 {
        return Err("message must be 1 to 4000 characters".to_string());
    }
    Ok(message)
}

fn item_of(value: Value) -> IncomingItem {
    IncomingItem {
        id: value.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
        group: bytes_field(&value, "group"),
        message: bytes_field(&value, "message"),
        epoch: value.get("epoch").and_then(Value::as_u64).unwrap_or(0),
        sequence_number: value.get("sequenceNumber").and_then(Value::as_u64).unwrap_or(0),
        sender: bytes_field(&value, "sender"),
        server_received_at: value.get("serverReceivedAt").and_then(Value::as_u64).unwrap_or(0),
    }
}

fn welcome_of(value: Value) -> IncomingWelcome {
    IncomingWelcome {
        group: bytes_field(&value, "group"),
        epoch: value.get("epoch").and_then(Value::as_u64).unwrap_or(0),
        welcome: bytes_field(&value, "welcome"),
    }
}

fn pulled_item(value: Value) -> IncomingItem {
    item_of(value)
}

fn item_json(item: &IncomingItem) -> Value {
    json!({
        "id": item.id,
        "group": item.group,
        "message": item.message,
        "epoch": item.epoch,
        "sequenceNumber": item.sequence_number,
        "sender": item.sender,
        "serverReceivedAt": item.server_received_at,
    })
}

fn bytes_field(value: &Value, key: &str) -> Vec<u8> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_u64().map(|byte| byte as u8))
                .collect()
        })
        .unwrap_or_default()
}

fn decode_store<T: for<'de> Deserialize<'de>>(value: &Value) -> Result<T, String> {
    let bytes = store_bytes(value).ok_or_else(|| "stored value is missing".to_string())?;
    serde_json::from_slice(&bytes).map_err(|err| err.to_string())
}

fn store_bytes(value: &Value) -> Option<Vec<u8>> {
    if value.is_null() {
        return None;
    }
    if let Some(items) = value.as_array() {
        return Some(items.iter().filter_map(|item| item.as_u64().map(|byte| byte as u8)).collect());
    }
    None
}

fn hex(value: &[u8]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(value: &str) -> Result<Vec<u8>, String> {
    if value.len() % 2 != 0 {
        return Err("group id must be 16 bytes".to_string());
    }
    let mut out = Vec::new();
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let hex = std::str::from_utf8(&bytes[index..index + 2]).map_err(|err| err.to_string())?;
        out.push(u8::from_str_radix(hex, 16).map_err(|err| err.to_string())?);
        index += 2;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_pki::{issue_chain, patient_engine};
    use crate::join;

    struct Host {
        now: u64,
        secrets: HashMap<String, Vec<u8>>,
        profiles: Vec<Value>,
        cursor: Option<String>,
        pending: Value,
        messages: HashMap<String, Vec<ChatMessage>>,
        outgoing: Vec<Outgoing>,
        stored: Vec<Value>,
        missing: HashMap<String, Missing>,
        pulled: Vec<Pulled>,
        sent: Vec<Value>,
        processed: HashMap<String, u64>,
        summaries: Vec<Value>,
        read_range: Value,
    }

    impl Host {
        fn new() -> Self {
            let identity = serde_json::to_vec(&StoredIdentity {
                user_id: Some(vec![7u8; 16]),
                device_id: Some(vec![8u8; 16]),
                user_secret: vec![1u8; 32],
                device_secret: vec![2u8; 32],
            })
            .unwrap();
            let mut secrets = HashMap::new();
            secrets.insert(IDENTITY_KEY.to_string(), identity);
            Self {
                now: 1_000,
                secrets,
                profiles: Vec::new(),
                cursor: None,
                pending: Value::Null,
                messages: HashMap::new(),
                outgoing: Vec::new(),
                stored: Vec::new(),
                missing: HashMap::new(),
                pulled: Vec::new(),
                sent: Vec::new(),
                processed: HashMap::new(),
                summaries: Vec::new(),
                read_range: Value::Null,
            }
        }

        fn execute(&mut self, op: &Value) -> Value {
            let name = op["name"].as_str().unwrap_or("");
            let args = &op["args"];
            match name {
                "now" => json!(self.now),
                "storage.listProfiles" => json!(self.profiles),
                "storage.putProfile" => {
                    let group = args["group"].as_str().unwrap_or("").to_string();
                    self.profiles.retain(|profile| profile["group"].as_str() != Some(group.as_str()));
                    self.profiles.push(args.clone());
                    Value::Null
                }
                "storage.getCursor" => match &self.cursor {
                    Some(cursor) => json!(cursor),
                    None => Value::Null,
                },
                "storage.setCursor" => {
                    self.cursor = args["cursor"].as_str().map(str::to_string);
                    Value::Null
                }
                "storage.getPendingRequest" => self.pending.clone(),
                "storage.putPendingRequest" => {
                    self.pending = args.clone();
                    Value::Null
                }
                "storage.deletePendingRequest" => {
                    self.pending = Value::Null;
                    Value::Null
                }
                "secrets.get" => store_value(self.secrets.get(args["key"].as_str().unwrap_or(""))),
                "secrets.put" => {
                    self.secrets.insert(
                        args["key"].as_str().unwrap_or("").to_string(),
                        bytes_field(args, "value"),
                    );
                    Value::Null
                }
                "secrets.list" => {
                    let prefix = args["prefix"].as_str().unwrap_or("");
                    json!(self.secrets.keys().filter(|key| key.starts_with(prefix)).cloned().collect::<Vec<_>>())
                }
                "storage.setUserId" => Value::Null,
                "storage.getLastMessages" => {
                    let group = args["groupId"].as_str().unwrap_or("");
                    serde_json::to_value(self.messages.get(group).cloned().unwrap_or_default()).unwrap()
                }
                "storage.storeIncoming" | "storage.storeAcknowledgement" | "storage.storeFailed" => {
                    self.stored.push(args.clone());
                    let group = args["groupId"].as_str().unwrap_or("").to_string();
                    let sequence = args["sequenceNumber"].as_u64().unwrap_or(0);
                    self.processed.insert(group.clone(), sequence);
                    if let Some(missing) = self.missing.get_mut(&group) {
                        missing.sequences.retain(|item| *item != sequence);
                        missing.failed.retain(|item| *item != sequence);
                    }
                    if name == "storage.storeIncoming" {
                        self.messages.entry(group.clone()).or_default().push(ChatMessage {
                            id: format!("{group}-{sequence}"),
                            group_id: group,
                            sequence_number: sequence,
                            epoch: args["epoch"].as_u64().unwrap_or(0),
                            send_at: args["sendAt"].as_u64().unwrap_or(0),
                            received_at: args["receivedAt"].as_u64().unwrap_or(0),
                            sender_id: args["senderId"].as_str().unwrap_or("").to_string(),
                            kind: "text".to_string(),
                            text: args["payload"]["text"].as_str().unwrap_or("").to_string(),
                            direction: "incoming".to_string(),
                            status: "received".to_string(),
                        });
                    }
                    Value::Null
                }
                "storage.storeOutgoing" => {
                    self.outgoing.push(Outgoing {
                        id: args["id"].as_str().unwrap_or("").to_string(),
                        group_id: args["groupId"].as_str().unwrap_or("").to_string(),
                        kind: args["type"].as_str().unwrap_or("text").to_string(),
                        payload: args["payload"].as_str().unwrap_or("").to_string(),
                        created_at: args["createdAt"].as_u64().unwrap_or(0),
                    });
                    Value::Null
                }
                "storage.completeOutgoing" => {
                    let id = args["pending"]["id"].as_str().unwrap_or("");
                    self.outgoing.retain(|item| item.id != id);
                    Value::Null
                }
                "storage.getLastProcessed" => {
                    json!(self.processed.get(args["groupId"].as_str().unwrap_or("")).copied().unwrap_or(0))
                }
                "storage.getMissing" => {
                    serde_json::to_value(self.missing.get(args["groupId"].as_str().unwrap_or("")).cloned().unwrap_or(Missing {
                        sequences: Vec::new(),
                        failed: Vec::new(),
                    }))
                    .unwrap()
                }
                        "storage.unackedRange" => json!({ "from": 1, "until": 1, "status": "processed" }),
                "storage.rememberMembers" => Value::Null,
                "storage.getConversationSummaries" => json!(self.summaries),
                "storage.markRead" => self.read_range.clone(),
                "relay.start" => Value::Null,
                "relay.deviceKnown" => json!(true),
                "relay.registerUser" => json!({
                    "userId": vec![7u8; 16],
                    "deviceId": vec![8u8; 16],
                }),
                "relay.issueCredential" => {
                    let user_id = bytes_field(args, "userId");
                    let mls_public = bytes_field(args, "mlsPublicKey");
                    let chain = issue_chain(ee2e_message_relay::ROLE_PATIENT, &user_id, &mls_public);
                    let (leaf, ca) = ee2e_message_relay::decode_x509_credential(&chain).unwrap();
                    json!({ "leaf": leaf, "ca": ca })
                }
                "relay.send" => {
                    self.sent.push(args.clone());
                    json!({
                        "sequenceNumber": self.sent.len() as u64,
                        "epoch": args["epoch"],
                        "sender": [],
                        "serverReceivedAt": self.now,
                    })
                }
                "relay.pull" => serde_json::to_value(&self.pulled).unwrap(),
                "relay.pullWelcomes" => json!([]),
                "relay.removeWelcome" => Value::Null,
                _ => Value::Null,
            }
        }
    }

    fn store_value(value: Option<&Vec<u8>>) -> Value {
        match value {
            Some(bytes) => json!(bytes),
            None => Value::Null,
        }
    }

    fn drive(id: u32, event: &str, extra: Value, host: &mut Host) -> Value {
        let mut request = json!({
            "op": "manager",
            "action": "begin",
            "id": id,
            "text": event,
        });
        if let Some(object) = extra.as_object() {
            for (key, value) in object {
                request[key] = value.clone();
            }
        }
        let mut step: Value = serde_json::from_slice(&call(&serde_json::to_vec(&request).unwrap())).unwrap();
        loop {
            match step["kind"].as_str() {
                Some("host") => {
                    let result = host.execute(&step["op"]);
                    let resume = json!({ "op": "manager", "action": "resume", "id": id, "result": result });
                    step = serde_json::from_slice(&call(&serde_json::to_vec(&resume).unwrap())).unwrap();
                }
                Some("done") => return step,
                Some("error") => panic!("{}", step["error"].as_str().unwrap_or("manager failed")),
                _ => panic!("unexpected step"),
            }
        }
    }

    fn create_manager() -> u32 {
        let created: Value = serde_json::from_slice(&call(
            &serde_json::to_vec(&json!({
                "op": "manager",
                "action": "create",
            }))
            .unwrap(),
        ))
        .unwrap();
        created["result"]["id"].as_u64().unwrap() as u32
    }

    #[test]
    fn incoming_queue_stores_then_notifies_matching_group() {
        let mut host = Host::new();
        let id = create_manager();
        drive(id, "restore", json!({}), &mut host);
        let engine = patient_engine([8u8; 16], [7u8; 16]);
        let created_snapshot = engine.snapshot().unwrap();
        let created_package = engine.key_package_bytes().to_vec();
        let practice = crate::practice_welcome(&created_package, [3u8; 16]);
        let joined = join(created_snapshot, practice.welcome.clone()).unwrap();
        {
            let mut managers = MANAGERS.lock().unwrap();
            let runtime = managers[id as usize].as_mut().unwrap();
            runtime.engine = Some(Engine::open(&joined.snapshot).unwrap());
            runtime.device = vec![7u8; 16];
        }
        let cipher = practice.encrypt_note("hello");
        let done = drive(
            id,
            "item",
            json!({
                "item": {
                    "id": "1",
                    "group": joined.group,
                    "message": cipher,
                    "epoch": 1,
                    "sequenceNumber": 1,
                    "sender": vec![1u8; 16],
                    "serverReceivedAt": 10,
                }
            }),
            &mut host,
        );
        assert_eq!(done["changed"][0], hex(&joined.group));
        assert_eq!(host.stored.len(), 1);
        let loaded = drive(id, "load", json!({ "group": hex(&joined.group) }), &mut host);
        assert_eq!(loaded["result"][0]["text"], "hello");
        let other = drive(id, "load", json!({ "group": "ffffffffffffffffffffffffffffffff" }), &mut host);
        assert_eq!(other["result"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn send_goes_through_manager_and_retry_rerequests_available_sequence() {
        let mut host = Host::new();
        let id = create_manager();
        drive(id, "restore", json!({}), &mut host);
        let engine = patient_engine([8u8; 16], [7u8; 16]);
        let created_snapshot = engine.snapshot().unwrap();
        let created_package = engine.key_package_bytes().to_vec();
        let practice = crate::practice_welcome(&created_package, [4u8; 16]);
        let joined = join(created_snapshot, practice.welcome.clone()).unwrap();
        {
            let mut managers = MANAGERS.lock().unwrap();
            let runtime = managers[id as usize].as_mut().unwrap();
            runtime.engine = Some(Engine::open(&joined.snapshot).unwrap());
        }
        drive(
            id,
            "send",
            json!({ "group": hex(&joined.group), "item": { "text": "from patient" } }),
            &mut host,
        );
        assert_eq!(host.sent.len(), 1);
        assert_eq!(bytes_field(&host.sent[0], "userSignature").len(), 64);
        assert_eq!(bytes_field(&host.sent[0], "deviceSignature").len(), 64);
        host.missing.insert(
            hex(&joined.group),
            Missing {
                sequences: vec![2],
                failed: Vec::new(),
            },
        );
        host.pulled.push(Pulled {
            id: "2".to_string(),
            group: joined.group.clone(),
            epoch: 1,
            message: practice.encrypt_note("missing"),
            sequence_number: 2,
            sender: vec![1u8; 16],
            server_received_at: 11,
        });
        drive(id, "retry", json!({ "group": hex(&joined.group) }), &mut host);
        assert!(host.stored.iter().any(|item| item["sequenceNumber"] == 2));
        host.pulled.clear();
        host.missing.insert(
            hex(&joined.group),
            Missing {
                sequences: vec![3],
                failed: Vec::new(),
            },
        );
        drive(id, "retry", json!({ "group": hex(&joined.group) }), &mut host);
        let managers = MANAGERS.lock().unwrap();
        let runtime = managers[id as usize].as_ref().unwrap();
        assert!(runtime.abandoned.contains(&(hex(&joined.group), 3)));
        drop(managers);
        drive(id, "closed", json!({}), &mut host);
        let managers = MANAGERS.lock().unwrap();
        let runtime = managers[id as usize].as_ref().unwrap();
        assert!(runtime.abandoned.is_empty());
    }

    #[test]
    fn acknowledgement_is_sent_after_one_hundred_processed_messages() {
        let mut host = Host::new();
        let id = create_manager();
        drive(id, "restore", json!({}), &mut host);
        let engine = patient_engine([8u8; 16], [7u8; 16]);
        let created_snapshot = engine.snapshot().unwrap();
        let created_package = engine.key_package_bytes().to_vec();
        let practice = crate::practice_welcome(&created_package, [6u8; 16]);
        let joined = join(created_snapshot, practice.welcome.clone()).unwrap();
        {
            let mut managers = MANAGERS.lock().unwrap();
            let runtime = managers[id as usize].as_mut().unwrap();
            runtime.engine = Some(Engine::open(&joined.snapshot).unwrap());
            runtime.processed_since_ack = 99;
        }
        drive(
            id,
            "item",
            json!({
                "item": {
                    "id": "1",
                    "group": joined.group,
                    "message": practice.encrypt_note("ack me"),
                    "epoch": 1,
                    "sequenceNumber": 1,
                    "sender": vec![1u8; 16],
                    "serverReceivedAt": 10,
                }
            }),
            &mut host,
        );
        assert!(host.sent.iter().any(|item| item["epoch"].as_u64().is_some()));
        assert!(host.outgoing.iter().any(|item| item.kind == "acknowledgement"));
    }

    #[test]
    fn conversation_list_orders_unread_and_clears_after_mark_read() {
        let mut host = Host::new();
        let id = create_manager();
        drive(id, "restore", json!({}), &mut host);
        let engine = patient_engine([8u8; 16], [7u8; 16]);
        let created_snapshot = engine.snapshot().unwrap();
        let created_package = engine.key_package_bytes().to_vec();
        let first = crate::practice_welcome(&created_package, [8u8; 16]);
        let joined = join(created_snapshot, first.welcome.clone()).unwrap();
        let mut engine = Engine::open(&joined.snapshot).unwrap();
        let next_package = engine.create_key_package().unwrap();
        let second = crate::practice_welcome(&next_package, [9u8; 16]);
        let joined_again = join(engine.snapshot().unwrap(), second.welcome.clone()).unwrap();
        {
            let mut managers = MANAGERS.lock().unwrap();
            let runtime = managers[id as usize].as_mut().unwrap();
            runtime.engine = Some(Engine::open(&joined_again.snapshot).unwrap());
            runtime.profiles.insert(hex(&joined.group), Profile {
                group: joined.group.clone(),
                practice: "one".to_string(),
                name: "One".to_string(),
                address: "A".to_string(),
                epoch: 1,
            });
            runtime.profiles.insert(hex(&second.group), Profile {
                group: second.group.clone(),
                practice: "two".to_string(),
                name: "Two".to_string(),
                address: "B".to_string(),
                epoch: 1,
            });
        }
        host.summaries = vec![
            json!({
                "groupId": hex(&joined.group),
                "unreadCount": 1,
                "lastMessage": {
                    "id": "a",
                    "groupId": hex(&joined.group),
                    "sequenceNumber": 1,
                    "epoch": 1,
                    "sendAt": 10,
                    "receivedAt": 10,
                    "senderId": "practice",
                    "type": "text",
                    "text": "older",
                    "direction": "incoming",
                    "status": "received",
                }
            }),
            json!({
                "groupId": hex(&second.group),
                "unreadCount": 2,
                "lastMessage": {
                    "id": "b",
                    "groupId": hex(&second.group),
                    "sequenceNumber": 2,
                    "epoch": 1,
                    "sendAt": 20,
                    "receivedAt": 20,
                    "senderId": "practice",
                    "type": "text",
                    "text": "newer",
                    "direction": "incoming",
                    "status": "received",
                }
            }),
        ];
        let listed = drive(id, "conversations", json!({}), &mut host);
        assert_eq!(listed["result"][0]["name"], "Two");
        assert_eq!(listed["result"][1]["name"], "One");
        assert_eq!(listed["result"][0]["unreadCount"], 2);
        host.read_range = json!({ "from": 1, "until": 2, "epoch": 1 });
        host.summaries[1]["unreadCount"] = json!(0);
        let marked = drive(id, "markRead", json!({ "group": hex(&second.group) }), &mut host);
        assert_eq!(marked["result"][0]["unreadCount"], 0);
        assert!(host.sent.iter().any(|item| item["epoch"].as_u64().is_some()));
    }

    #[test]
    fn restore_loads_identity_and_issued_credential() {
        let mut host = Host::new();
        let id = create_manager();
        let restored = drive(id, "restore", json!({}), &mut host);
        assert_eq!(restored["result"]["userId"], hex(&[7u8; 16]));
        assert_eq!(restored["result"]["device"], hex(&[8u8; 16]));
        assert!(restored["result"]["identity"]["userSecret"].is_null());
        assert!(restored["result"]["identity"]["deviceSecret"].is_null());
        assert_eq!(bytes_field(&restored["result"]["identity"], "userId"), vec![7u8; 16]);
        assert_eq!(bytes_field(&restored["result"]["identity"], "deviceId"), vec![8u8; 16]);
        let managers = MANAGERS.lock().unwrap();
        let runtime = managers[id as usize].as_ref().unwrap();
        let engine = runtime.engine.as_ref().unwrap();
        assert!(!engine.credential().is_empty());
        assert_eq!(engine.user_id(), &[7u8; 16]);
        assert!(!engine.key_package_bytes().is_empty());
    }
}
