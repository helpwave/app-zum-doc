use std::convert::Infallible;
use std::env;
use std::time::Duration;

use async_stream::stream;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::middleware;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};

mod app_env;
use futures_util::Stream;
use inbox_server::{checked_inbox, Inbox, InboxError, InboxMessage, LiveInboxes, PageRequest};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::sync::broadcast;

#[derive(Clone)]
struct AppState {
    inbox: Inbox,
    live: LiveInboxes,
}

#[derive(Deserialize)]
struct PostBody {
    #[serde(rename = "messageCipher")]
    message_cipher: String,
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(rename = "fromId", alias = "from_id")]
    from_id: Option<i64>,
    #[serde(rename = "pageSize", alias = "page_size")]
    page_size: Option<i64>,
}

#[derive(Deserialize)]
struct ReadBody {
    id: i64,
}

#[derive(Deserialize)]
struct SubscribeQuery {
    #[serde(rename = "fromId", alias = "from_id")]
    from_id: Option<i64>,
}

#[derive(serde::Serialize)]
struct Problem {
    error: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app_env = app_env::AppEnv::load();
    app_env::warn_if_development(app_env);
    let address = env::var("INBOX_ADDR").unwrap_or_else(|_| "127.0.0.1:7404".to_string());
    let database_url = env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://inbox:inbox@127.0.0.1:5432/inbox".to_string()
    });
    let state = AppState {
        inbox: Inbox::connect(&database_url)?,
        live: LiveInboxes::new(),
    };
    let mut app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/v1/inboxes/{inbox}/messages", post(post_message).get(list_messages))
        .route("/v1/inboxes/{inbox}/messages/{id}", get(read_message))
        .route("/v1/inboxes/{inbox}/read", post(mark_read))
        .route("/v1/inboxes/{inbox}/subscribe", get(subscribe))
        .with_state(state);
    if app_env.allows_cors() {
        app = app.layer(middleware::from_fn(app_env::development_cors));
    }
    let listener = TcpListener::bind(&address).await?;
    eprintln!("inbox listening on {address}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn post_message(
    State(state): State<AppState>,
    Path(inbox): Path<String>,
    Json(body): Json<PostBody>,
) -> Result<Json<InboxMessage>, (StatusCode, Json<Problem>)> {
    let cipher = body.message_cipher;
    let stored = state.inbox.clone();
    let live = state.live.clone();
    let message = blocking(move || stored.post(&inbox, &cipher)).await?;
    live.publish(message.clone()).await;
    Ok(Json(message))
}

async fn read_message(
    State(state): State<AppState>,
    Path((inbox, id)): Path<(String, i64)>,
) -> Result<Json<InboxMessage>, (StatusCode, Json<Problem>)> {
    match blocking(move || state.inbox.message(&inbox, id)).await? {
        Some(message) => Ok(Json(message)),
        None => Err((
            StatusCode::NOT_FOUND,
            Json(Problem {
                error: "message was not found".to_string(),
            }),
        )),
    }
}

async fn list_messages(
    State(state): State<AppState>,
    Path(inbox): Path<String>,
    Query(query): Query<ListQuery>,
) -> Result<Json<inbox_server::MessagePage>, (StatusCode, Json<Problem>)> {
    let page = PageRequest::parse(query.from_id, query.page_size).map_err(bad_request)?;
    blocking(move || state.inbox.messages(&inbox, page)).await.map(Json)
}

async fn mark_read(
    State(state): State<AppState>,
    Path(inbox): Path<String>,
    Json(body): Json<ReadBody>,
) -> Result<Json<inbox_server::ReadReceipt>, (StatusCode, Json<Problem>)> {
    let id = body.id;
    blocking(move || state.inbox.mark_read(&inbox, id)).await.map(Json)
}

async fn subscribe(
    State(state): State<AppState>,
    Path(inbox): Path<String>,
    Query(query): Query<SubscribeQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, (StatusCode, Json<Problem>)> {
    let inbox_name = checked_inbox(&inbox).map_err(bad_request)?;
    if query.from_id.is_some_and(|from_id| from_id < 0) {
        return Err(bad_request("from id must be at least 0".to_string()));
    }
    let replay_from = query.from_id;
    let messages = state.inbox.clone();
    let mut receiver = state.live.subscribe(&inbox_name).await;
    let events = stream! {
        let mut cursor = replay_from.unwrap_or(0);
        if replay_from.is_some() {
            loop {
                let name = inbox_name.clone();
                let stored = messages.clone();
                let page = match tokio::task::spawn_blocking(move || {
                    stored.messages(&name, PageRequest::parse(Some(cursor), Some(25)).expect("page"))
                })
                .await
                {
                    Ok(Ok(page)) => page,
                    _ => break,
                };
                if page.messages.is_empty() {
                    break;
                }
                for message in page.messages {
                    cursor = message.id;
                    yield Ok(event(message));
                }
            }
        }
        loop {
            match receiver.recv().await {
                Ok(message) if message.id > cursor => {
                    cursor = message.id;
                    yield Ok(event(message));
                }
                Ok(_) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let name = inbox_name.clone();
                    let stored = messages.clone();
                    let cursor_now = cursor;
                    if let Ok(Ok(page)) = tokio::task::spawn_blocking(move || {
                        stored.messages(&name, PageRequest::parse(Some(cursor_now), Some(25)).expect("page"))
                    })
                    .await
                    {
                        for message in page.messages {
                            cursor = message.id;
                            yield Ok(event(message));
                        }
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    Ok(Sse::new(events).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

fn event(message: InboxMessage) -> Event {
    Event::default().event("message").json_data(message).unwrap_or_else(|_| Event::default())
}

async fn blocking<T: Send + 'static>(job: impl FnOnce() -> Result<T, InboxError> + Send + 'static) -> Result<T, (StatusCode, Json<Problem>)> {
    match tokio::task::spawn_blocking(job).await {
        Ok(result) => result.map_err(map_error),
        Err(_) => Err(unavailable("inbox is unavailable".to_string())),
    }
}

fn map_error(error: InboxError) -> (StatusCode, Json<Problem>) {
    match error {
        InboxError::Invalid(message) => bad_request(message),
        InboxError::Unavailable(message) => unavailable(message),
    }
}

fn bad_request(error: String) -> (StatusCode, Json<Problem>) {
    (StatusCode::BAD_REQUEST, Json(Problem { error }))
}

fn unavailable(error: String) -> (StatusCode, Json<Problem>) {
    (StatusCode::INTERNAL_SERVER_ERROR, Json(Problem { error }))
}
