use std::env;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::middleware;
use axum::routing::{get, post};
use axum::{Json, Router};
use ee2e_message_relay::{RelayClient, Role};
use portal::board::{Board, ChatMessage, InboxMessage, Summary};
use portal::{
    inbox_key_store_path, load_inbox_keys, load_or_create_mls_identity, load_or_issue_mls_credential,
    load_or_register_relay_identity, required_practice_id,
    InboxClient, PortalRecords,
    PracticeSession,
};
use rand::RngCore;
use serde::Serialize;
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

struct Portal {
    session: Mutex<PracticeSession>,
    relay: RelayClient,
    identity: portal::RelayIdentity,
    board: Board,
}

#[derive(Serialize)]
struct MessageList<T> {
    messages: Vec<T>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app_env = portal::app_env::AppEnv::load();
    portal::app_env::warn_if_development(app_env);
    let relay_addr = env::var("RELAY_ADDR").unwrap_or_else(|_| "127.0.0.1:7400".to_string());
    let http_addr = env::var("PORTAL_ADDR").unwrap_or_else(|_| "127.0.0.1:7401".to_string());
    let feed_addr = env::var("PORTAL_FEED_ADDR").unwrap_or_else(|_| "127.0.0.1:7403".to_string());
    let practice_id = required_practice_id()?;
    let database_url = env::var("DATABASE_URL").unwrap_or_else(|_| "postgres://portal:portal@127.0.0.1:5432/portal".to_string());
    let records = PortalRecords::connect(&database_url)?;
    let key_store = inbox_key_store_path()?;
    let inbox_key = load_inbox_keys(&records, &key_store)?;
    let identity = load_or_create_mls_identity(&key_store)?;
    let relay_http = portal::relay_http::RelayHttp::from_env();
    let relay_identity = loop {
        match load_or_register_relay_identity(&key_store, &relay_http).await {
            Ok(identity) => break identity,
            Err(err) => {
                eprintln!("portal relay identity: {err}");
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    };
    let credential = loop {
        match load_or_issue_mls_credential(&key_store, &relay_http, &relay_identity, identity.signer.public()).await {
            Ok(credential) => break credential,
            Err(err) => {
                eprintln!("portal mls credential: {err}");
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    };
    let session = PracticeSession::open(practice_id.clone(), inbox_key, identity.signer, credential)?;
    let (relay, mut items, _welcomes) = connect_relay(&relay_addr, relay_identity.user_id).await?;
    let state = Arc::new(Portal {
        session: Mutex::new(session),
        relay,
        identity: relay_identity,
        board: Board::default(),
    });
    let reader = state.clone();
    tokio::spawn(async move {
        while let Some(incoming) = items.recv().await {
            let handled = reader.session.lock().await.handle_application(&incoming.group, &incoming.message);
            match handled {
                Ok(Some(handled)) => {
                    reader.board.add_chat(&incoming.group, "incoming", &handled.text).await;
                    let (user_signature, device_signature) = reader.identity.sign_message(
                        &handled.reply.group,
                        handled.reply.epoch,
                        &handled.reply.message,
                    );
                    if let Err(err) = reader
                        .relay
                        .send_message(
                            handled.reply.group.clone(),
                            handled.reply.epoch,
                            reader.identity.user_id.to_vec(),
                            reader.identity.device_id.to_vec(),
                            user_signature,
                            device_signature,
                            handled.reply.message,
                        )
                        .await
                    {
                        eprintln!("portal echo: {err}");
                        continue;
                    }
                    let reply = format!("{}{}", portal::ECHO_PREFIX, handled.text);
                    reader.board.add_chat(&handled.reply.group, "outgoing", &reply).await;
                }
                Ok(None) => {}
                Err(err) => eprintln!("portal message: {err}"),
            }
        }
        eprintln!("portal relay stream ended");
    });
    let fetcher = state.clone();
    let inbox_practice = practice_id.clone();
    tokio::spawn(async move {
        let inbox = InboxClient::from_env();
        let mut cursor = 0i64;
        loop {
            match inbox.messages(&inbox_practice, cursor).await {
                Ok(messages) if !messages.is_empty() => {
                    for message in messages {
                        accept_inbox(&fetcher, &message.message).await;
                        cursor = message.id;
                    }
                }
                Ok(_) => match inbox.subscribe(&inbox_practice, cursor).await {
                    Ok(mut subscription) => {
                        while let Ok(Some(message)) = subscription.next_message().await {
                            accept_inbox(&fetcher, &message.message).await;
                            cursor = message.id;
                        }
                    }
                    Err(err) => {
                        eprintln!("portal inbox subscribe: {err}");
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                },
                Err(err) => {
                    eprintln!("portal inbox fetch: {err}");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }
    });
    let feed = state.clone();
    let feed_bind = feed_addr.clone();
    tokio::spawn(async move {
        if let Err(err) = serve_feed(&feed_bind, feed).await {
            eprintln!("portal feed: {err}");
        }
    });
    let mut app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/v1/summary", get(summary))
        .route("/v1/inbox", get(inbox))
        .route("/v1/chats", get(chats))
        .route("/v1/chats/seen", post(mark_seen))
        .with_state(state);
    if app_env.allows_cors() {
        app = app.layer(middleware::from_fn(portal::app_env::development_cors));
    }
    let listener = TcpListener::bind(&http_addr).await?;
    eprintln!("portal listening on {http_addr}");
    eprintln!("portal feed listening on {feed_addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn connect_relay(
    addr: &str,
    user_id: [u8; 16],
) -> Result<
    (
        RelayClient,
        tokio::sync::mpsc::Receiver<ee2e_message_relay::Incoming>,
        tokio::sync::mpsc::Receiver<ee2e_message_relay::Welcome>,
    ),
    Box<dyn std::error::Error>,
> {
    loop {
        match RelayClient::connect(addr, Role::Portal, user_id.to_vec()).await {
            Ok(connected) => return Ok(connected),
            Err(err) => {
                eprintln!("portal waiting for message broker: {err}");
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        }
    }
}

async fn accept_inbox(portal: &Portal, message: &inbox_server::InboxEncryptedMessage) {
    let opened = {
        let mut session = portal.session.lock().await;
        let request = match session.open_request(message) {
            Ok(request) => request,
            Err(err) => {
                eprintln!("portal inbox: {err}");
                return;
            }
        };
        let Ok(user_id) = <[u8; 16]>::try_from(request.user_id.as_slice()) else {
            eprintln!("portal inbox: user id must be 16 bytes");
            return;
        };
        let Ok(device) = <[u8; 16]>::try_from(request.device.as_slice()) else {
            eprintln!("portal inbox: device id must be 16 bytes");
            return;
        };
        let text = request.text.clone();
        let id = hex(&request.id);
        let at = request.ts;
        let mut group_id = [0u8; 16];
        rand::rngs::OsRng.fill_bytes(&mut group_id);
        match session.admit(user_id, &request.kp, group_id) {
            Ok(admitted) => (user_id, device, text, id, at, admitted),
            Err(err) => {
                eprintln!("portal inbox: {err}");
                return;
            }
        }
    };
    let (user_id, device, text, id, at, admitted) = opened;
    if let Err(err) = portal
        .relay
        .register_group(admitted.group.clone(), admitted.epoch, vec![user_id.to_vec()])
        .await
    {
        eprintln!("portal group: {err}");
        return;
    }
    if let Err(err) = portal
        .relay
        .grant(device.to_vec(), admitted.group.clone(), admitted.epoch, admitted.welcome)
        .await
    {
        eprintln!("portal welcome: {err}");
        return;
    }
    portal.board.add_inbox(id, text, at).await;
}

async fn summary(State(portal): State<Arc<Portal>>) -> Json<Summary> {
    Json(portal.board.summary().await)
}

async fn inbox(State(portal): State<Arc<Portal>>) -> Json<MessageList<InboxMessage>> {
    Json(MessageList {
        messages: portal.board.inbox().await,
    })
}

async fn chats(State(portal): State<Arc<Portal>>) -> Json<MessageList<ChatMessage>> {
    Json(MessageList {
        messages: portal.board.chats().await,
    })
}

async fn mark_seen(State(portal): State<Arc<Portal>>) -> Json<Summary> {
    Json(portal.board.mark_chats_seen().await)
}

async fn serve_feed(addr: &str, portal: Arc<Portal>) -> Result<(), Box<dyn std::error::Error>> {
    let listener = TcpListener::bind(addr).await?;
    loop {
        let (socket, _) = listener.accept().await?;
        socket.set_nodelay(true)?;
        let portal = portal.clone();
        tokio::spawn(async move {
            if let Err(err) = feed_connection(socket, portal).await {
                eprintln!("portal feed connection: {err}");
            }
        });
    }
}

async fn feed_connection(socket: TcpStream, portal: Arc<Portal>) -> std::io::Result<()> {
    let (snapshot, mut events) = portal.board.subscribe().await;
    let (_read, mut write) = socket.into_split();
    write_line(&mut write, &snapshot).await?;
    while let Some(line) = events.recv().await {
        if write_line(&mut write, &line).await.is_err() {
            break;
        }
    }
    Ok(())
}

async fn write_line<W>(write: &mut W, line: &str) -> std::io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    write.write_all(line.as_bytes()).await?;
    write.write_all(b"\n").await?;
    write.flush().await?;
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}
