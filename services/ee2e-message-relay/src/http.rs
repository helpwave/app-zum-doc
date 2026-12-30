use std::io;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::server::Runtime;
use crate::store::{StoredMessage, StoredWelcome};

pub async fn serve(listener: TcpListener, runtime: Runtime) -> io::Result<()> {
    loop {
        let (socket, _) = listener.accept().await?;
        socket.set_nodelay(true)?;
        let runtime = runtime.clone();
        tokio::spawn(async move {
            if let Err(err) = handle(socket, runtime).await {
                if err.kind() != io::ErrorKind::UnexpectedEof && err.kind() != io::ErrorKind::ConnectionReset {
                    eprintln!("relay http connection: {err}");
                }
            }
        });
    }
}

async fn handle(mut socket: TcpStream, runtime: Runtime) -> io::Result<()> {
    let header = read_header(&mut socket).await?;
    let request = parse_request(&header).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed"))?;
    if request.method == "OPTIONS" {
        let response = format!(
            "HTTP/1.1 204 No Content\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n",
            cors_headers()
        );
        return write_raw(&mut socket, response.as_bytes()).await;
    }
    if request.method == "GET" && request.path == "/health" {
        return write_json(&mut socket, 200, &json!({ "ok": true })).await;
    }
    if request.method == "POST" && request.path == "/users" {
        let body = read_body(&mut socket, request.length).await?;
        let parsed: RegisterUser = match serde_json::from_slice(&body) {
            Ok(parsed) => parsed,
            Err(_) => return write_error(&mut socket, 400, "malformed").await,
        };
        let user_public_key = match STANDARD.decode(parsed.user_public_key.trim()) {
            Ok(key) => key,
            Err(_) => return write_error(&mut socket, 400, "malformed").await,
        };
        let device_public_key = match STANDARD.decode(parsed.device_public_key.trim()) {
            Ok(key) => key,
            Err(_) => return write_error(&mut socket, 400, "malformed").await,
        };
        let grant = match parsed.grant {
            Some(grant) => {
                let id = match decode_hex(&grant.id) {
                    Some(id) => id,
                    None => return write_error(&mut socket, 400, "malformed").await,
                };
                let signature = match STANDARD.decode(grant.signature.trim()) {
                    Ok(signature) => signature,
                    Err(_) => return write_error(&mut socket, 400, "malformed").await,
                };
                Some((id, grant.expires_at, signature))
            }
            None => None,
        };
        return match runtime.register_user(user_public_key, device_public_key, grant).await {
            Ok(identity) => write_json(
                &mut socket,
                200,
                &json!({
                    "userId": encode_hex(&identity.user_id),
                    "deviceId": encode_hex(&identity.device_id),
                }),
            )
            .await,
            Err(code) => write_error(&mut socket, status_of(code), code).await,
        };
    }
    if request.method == "POST" && request.path == "/credentials" {
        let body = read_body(&mut socket, request.length).await?;
        let parsed: CredentialRequest = match serde_json::from_slice(&body) {
            Ok(parsed) => parsed,
            Err(_) => return write_error(&mut socket, 400, "malformed").await,
        };
        let user_id = match decode_hex(&parsed.user_id) {
            Some(user_id) => user_id,
            None => return write_error(&mut socket, 400, "malformed").await,
        };
        let mls_public_key = match STANDARD.decode(parsed.mls_public_key.trim()) {
            Ok(key) => key,
            Err(_) => return write_error(&mut socket, 400, "malformed").await,
        };
        let user_signature = match STANDARD.decode(parsed.user_signature.trim()) {
            Ok(signature) => signature,
            Err(_) => return write_error(&mut socket, 400, "malformed").await,
        };
        return match runtime.issue_credential(user_id, mls_public_key, user_signature).await {
            Ok((leaf, ca)) => write_json(
                &mut socket,
                200,
                &json!({
                    "leaf": STANDARD.encode(leaf),
                    "ca": STANDARD.encode(ca),
                }),
            )
            .await,
            Err(code) => write_error(&mut socket, status_of(code), code).await,
        };
    }
    if request.method == "POST" && request.path == "/groups" {
        let body = read_body(&mut socket, request.length).await?;
        let parsed: CreateGroup = match serde_json::from_slice(&body) {
            Ok(parsed) => parsed,
            Err(_) => return write_error(&mut socket, 400, "malformed").await,
        };
        let owner = match decode_hex(&parsed.owner) {
            Some(owner) => owner,
            None => return write_error(&mut socket, 400, "malformed").await,
        };
        return match runtime.create_group(parsed.epoch, owner).await {
            Ok(group) => write_json(&mut socket, 200, &json!({ "id": encode_hex(&group) })).await,
            Err(code) => write_error(&mut socket, status_of(code), code).await,
        };
    }
    if request.method == "POST" || request.method == "DELETE" {
        if let Some(group_id) = request.path.strip_prefix("/groups/").and_then(|rest| rest.strip_suffix("/members")) {
            let body = read_body(&mut socket, request.length).await?;
            let parsed: MemberBody = match serde_json::from_slice(&body) {
                Ok(parsed) => parsed,
                Err(_) => return write_error(&mut socket, 400, "malformed").await,
            };
            let group = match decode_hex(group_id) {
                Some(group) => group,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            let member = match decode_hex(&parsed.member) {
                Some(member) => member,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            let result = if request.method == "POST" {
                runtime.add_member(group, member, parsed.epoch).await
            } else {
                runtime.remove_member(group, member).await
            };
            return match result {
                Ok(()) => write_json(&mut socket, 200, &json!({ "ok": true })).await,
                Err(code) => write_error(&mut socket, status_of(code), code).await,
            };
        }
    }
    if request.method == "POST" {
        if let Some(group_id) = request.path.strip_prefix("/groups/").and_then(|rest| rest.strip_suffix("/welcomes")) {
            let body = read_body(&mut socket, request.length).await?;
            let parsed: WelcomeBody = match serde_json::from_slice(&body) {
                Ok(parsed) => parsed,
                Err(_) => return write_error(&mut socket, 400, "malformed").await,
            };
            let group = match decode_hex(group_id) {
                Some(group) => group,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            if parsed.welcomes.is_empty() {
                return write_error(&mut socket, 400, "malformed").await;
            }
            for (device_id, welcome_text) in parsed.welcomes {
                let device = match decode_hex(&device_id) {
                    Some(device) => device,
                    None => return write_error(&mut socket, 400, "malformed").await,
                };
                let welcome = match STANDARD.decode(welcome_text.trim()) {
                    Ok(welcome) => welcome,
                    Err(_) => return write_error(&mut socket, 400, "malformed").await,
                };
                if let Err(code) = runtime.submit_welcome(device, group.clone(), parsed.epoch, welcome).await {
                    return write_error(&mut socket, status_of(code), code).await;
                }
            }
            return write_json(&mut socket, 200, &json!({ "ok": true })).await;
        }
        if let Some(group_id) = request.path.strip_prefix("/groups/").and_then(|rest| rest.strip_suffix("/message")) {
            let body = read_body(&mut socket, request.length).await?;
            let parsed: MessageBody = match serde_json::from_slice(&body) {
                Ok(parsed) => parsed,
                Err(_) => return write_error(&mut socket, 400, "malformed").await,
            };
            let group = match decode_hex(group_id) {
                Some(group) => group,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            let user_id = match decode_hex(&parsed.user_id) {
                Some(user_id) => user_id,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            let device_id = match decode_hex(&parsed.device_id) {
                Some(device_id) => device_id,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            let user_signature = match STANDARD.decode(parsed.user_signature.trim()) {
                Ok(signature) => signature,
                Err(_) => return write_error(&mut socket, 400, "malformed").await,
            };
            let device_signature = match STANDARD.decode(parsed.device_signature.trim()) {
                Ok(signature) => signature,
                Err(_) => return write_error(&mut socket, 400, "malformed").await,
            };
            let message = match STANDARD.decode(parsed.message.trim()) {
                Ok(message) => message,
                Err(_) => return write_error(&mut socket, 400, "malformed").await,
            };
            return match runtime
                .post_message(user_id, device_id, user_signature, device_signature, group, parsed.epoch, message)
                .await
            {
                Ok(stored) => write_json(
                    &mut socket,
                    200,
                    &json!({
                        "ok": true,
                        "sequenceNumber": stored.sequence_number,
                        "epoch": stored.epoch,
                        "sender": encode_hex(&stored.sender),
                        "serverReceivedAt": stored.server_received_at,
                    }),
                )
                .await,
                Err(code) => write_error(&mut socket, status_of(code), code).await,
            };
        }
    }
    if request.method == "DELETE" {
        if let Some(rest) = request.path.strip_prefix("/devices/") {
            if let Some((device_id, group_id)) = rest.split_once("/welcomes/") {
                let device = match decode_hex(device_id) {
                    Some(device) => device,
                    None => return write_error(&mut socket, 400, "malformed").await,
                };
                let group = match decode_hex(group_id) {
                    Some(group) => group,
                    None => return write_error(&mut socket, 400, "malformed").await,
                };
                return match runtime.delete_welcome(device, group).await {
                    Ok(()) => write_json(&mut socket, 200, &json!({ "ok": true })).await,
                    Err(code) => write_error(&mut socket, status_of(code), code).await,
                };
            }
        }
    }
    if request.method == "GET" {
        if let Some(device_id) = request
            .path
            .strip_prefix("/devices/")
            .and_then(|rest| rest.strip_suffix("/messages/subscribe"))
        {
            let device = match decode_hex(device_id) {
                Some(device) => device,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            if request.websocket {
                let Some(key) = request.websocket_key.as_deref() else {
                    return write_error(&mut socket, 400, "malformed").await;
                };
                let stream = crate::websocket::accept(socket, key).await?;
                return runtime.subscribe(stream, device).await;
            }
            write_raw(
                &mut socket,
                b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\r\n",
            )
            .await?;
            return runtime.subscribe(socket, device).await;
        }
        if let Some(device_id) = request.path.strip_prefix("/devices/").and_then(|rest| rest.strip_suffix("/welcomes")) {
            let device = match decode_hex(device_id) {
                Some(device) => device,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            return match runtime.welcomes(device).await {
                Ok(welcomes) => write_json(&mut socket, 200, &json!({ "items": welcome_items(&welcomes) })).await,
                Err(code) => write_error(&mut socket, status_of(code), code).await,
            };
        }
        if let Some(device_id) = request.path.strip_prefix("/devices/").and_then(|rest| rest.strip_suffix("/messages")) {
            let device = match decode_hex(device_id) {
                Some(device) => device,
                None => return write_error(&mut socket, 400, "malformed").await,
            };
            let after = query_after(&request.query);
            return match runtime.messages(device, after).await {
                Ok(messages) => write_json(&mut socket, 200, &json!({ "items": message_items(&messages) })).await,
                Err(code) => write_error(&mut socket, status_of(code), code).await,
            };
        }
    }
    write_error(&mut socket, 404, "not_found").await
}

struct RequestLine {
    method: String,
    path: String,
    query: String,
    length: usize,
    websocket: bool,
    websocket_key: Option<String>,
}

fn parse_request(header: &str) -> Option<RequestLine> {
    let (start, rest) = header.split_once("\r\n")?;
    let mut parts = start.split(' ');
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    if parts.next()? != "HTTP/1.1" {
        return None;
    }
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    if !path.starts_with('/') || path.contains("..") {
        return None;
    }
    let mut length = 0usize;
    let mut upgrade = false;
    let mut connection_upgrade = false;
    let mut websocket_key = None;
    for line in rest.split("\r\n") {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().ok()?;
        }
        if name.eq_ignore_ascii_case("upgrade") && value.trim().eq_ignore_ascii_case("websocket") {
            upgrade = true;
        }
        if name.eq_ignore_ascii_case("connection")
            && value
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("upgrade"))
        {
            connection_upgrade = true;
        }
        if name.eq_ignore_ascii_case("sec-websocket-key") {
            websocket_key = Some(value.trim().to_string());
        }
    }
    if length > 1_048_576 {
        return None;
    }
    Some(RequestLine {
        method,
        path: path.to_string(),
        query: query.to_string(),
        length,
        websocket: upgrade && connection_upgrade,
        websocket_key,
    })
}

fn query_after(query: &str) -> i64 {
    for part in query.split('&') {
        let Some((name, value)) = part.split_once('=') else {
            continue;
        };
        if name == "after" {
            return value.parse().unwrap_or(0);
        }
    }
    0
}

fn welcome_items(welcomes: &[StoredWelcome]) -> Vec<Value> {
    welcomes
        .iter()
        .map(|welcome| {
            json!({
                "group": encode_hex(&welcome.group_id),
                "epoch": welcome.epoch,
                "welcome": STANDARD.encode(&welcome.welcome),
            })
        })
        .collect()
}

fn message_items(messages: &[StoredMessage]) -> Vec<Value> {
    messages
        .iter()
        .map(|message| {
            json!({
                "id": message.id,
                "group": encode_hex(&message.group_id),
                "epoch": message.epoch,
                "sequenceNumber": message.sequence_number,
                "sender": encode_hex(&message.sender),
                "serverReceivedAt": message.server_received_at,
                "message": STANDARD.encode(&message.message_cipher),
            })
        })
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterUser {
    user_public_key: String,
    device_public_key: String,
    grant: Option<GrantToken>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GrantToken {
    id: String,
    expires_at: u64,
    signature: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialRequest {
    user_id: String,
    mls_public_key: String,
    user_signature: String,
}

#[derive(Deserialize)]
struct CreateGroup {
    epoch: u64,
    owner: String,
}

#[derive(Deserialize)]
struct MemberBody {
    member: String,
    epoch: Option<u64>,
}

#[derive(Deserialize)]
struct WelcomeBody {
    epoch: u64,
    welcomes: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessageBody {
    user_id: String,
    device_id: String,
    user_signature: String,
    device_signature: String,
    epoch: u64,
    message: String,
}

async fn read_header(socket: &mut TcpStream) -> io::Result<String> {
    let mut bytes = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        socket.read_exact(&mut byte).await?;
        bytes.push(byte[0]);
        if bytes.ends_with(b"\r\n\r\n") {
            break;
        }
        if bytes.len() > 8_192 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "malformed"));
        }
    }
    String::from_utf8(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "malformed"))
}

async fn read_body(socket: &mut TcpStream, length: usize) -> io::Result<Vec<u8>> {
    let mut body = vec![0u8; length];
    if length > 0 {
        socket.read_exact(&mut body).await?;
    }
    Ok(body)
}

async fn write_error(socket: &mut TcpStream, status: u16, code: &str) -> io::Result<()> {
    write_json(socket, status, &json!({ "error": code })).await
}

async fn write_json(socket: &mut TcpStream, status: u16, body: &Value) -> io::Result<()> {
    let payload = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let reason = reason_of(status);
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n",
        payload.len(),
        cors_headers()
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(&payload).await?;
    socket.flush().await?;
    Ok(())
}

async fn write_raw(socket: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
    socket.write_all(bytes).await?;
    socket.flush().await?;
    Ok(())
}

fn cors_headers() -> String {
    if std::env::var("APP_ENV").ok().as_deref() != Some("development") {
        return String::new();
    }
    "Access-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\nAccess-Control-Allow-Headers: content-type\r\n".to_string()
}

fn status_of(code: &str) -> u16 {
    match code {
        "malformed" => 400,
        "not_found" => 404,
        "stale_epoch" | "conflict" => 409,
        "not_member" | "invalid_signature" => 403,
        _ => 503,
    }
}

fn reason_of(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        403 => "Forbidden",
        409 => "Conflict",
        _ => "Service Unavailable",
    }
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() != 32 || value.len() % 2 != 0 {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).ok())
        .collect()
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
