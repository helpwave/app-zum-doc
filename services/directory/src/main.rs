use std::env;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::middleware;
use axum::routing::{get, post, put};
use axum::{Json, Router};

mod app_env;
use directory::{Directory, DirectoryError, PageRequest};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::net::TcpListener;

#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
    specialization: Option<String>,
    page: Option<i64>,
    #[serde(rename = "pageSize", alias = "page_size")]
    page_size: Option<i64>,
}

#[derive(serde::Serialize)]
struct Problem {
    error: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app_env = app_env::AppEnv::load();
    app_env::warn_if_development(app_env);
    let _root_certificate = include_str!("../root.crt");
    let address = env::var("DIRECTORY_ADDR").unwrap_or_else(|_| "127.0.0.1:7402".to_string());
    let database_url = env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://directory:directory@127.0.0.1:5432/directory".to_string()
    });
    let directory = Directory::connect(&database_url)?;
    let mut app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/v1/practices", post(create_practice))
        .route("/v1/practices/{id}/rollover", put(rollover_practice))
        .route("/v1/practices/{id}", get(read_practice).put(update_practice))
        .route("/v1/search", get(search))
        .with_state(directory);
    if app_env.allows_cors() {
        app = app.layer(middleware::from_fn(app_env::development_cors));
    }
    let listener = TcpListener::bind(&address).await?;
    eprintln!("directory listening on {address}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn create_practice(
    State(directory): State<Directory>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Problem>)> {
    let id = blocking(move || directory.create(body)).await?;
    Ok(Json(json!({ "id": id })))
}

async fn update_practice(
    State(directory): State<Directory>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Problem>)> {
    blocking(move || directory.update(&id, body)).await.map(Json)
}

async fn rollover_practice(
    State(directory): State<Directory>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, (StatusCode, Json<Problem>)> {
    blocking(move || directory.rollover(&id, body)).await.map(Json)
}

async fn read_practice(
    State(directory): State<Directory>,
    Path(id): Path<String>,
) -> Result<Json<Value>, (StatusCode, Json<Problem>)> {
    match blocking(move || directory.read(&id)).await? {
        Some(practice) => Ok(Json(practice)),
        None => Err((
            StatusCode::NOT_FOUND,
            Json(Problem {
                error: "practice was not found".to_string(),
            }),
        )),
    }
}

async fn search(
    State(directory): State<Directory>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<directory::SearchPage>, (StatusCode, Json<Problem>)> {
    let page = PageRequest::parse(query.page, query.page_size).map_err(bad_request)?;
    let name = query.q.unwrap_or_default();
    blocking(move || directory.search(&name, query.specialization.as_deref(), page))
        .await
        .map(Json)
}

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, DirectoryError> + Send + 'static,
) -> Result<T, (StatusCode, Json<Problem>)> {
    match tokio::task::spawn_blocking(job).await {
        Ok(result) => result.map_err(map_error),
        Err(_) => Err(unavailable("directory is unavailable".to_string())),
    }
}

fn map_error(error: DirectoryError) -> (StatusCode, Json<Problem>) {
    match error {
        DirectoryError::Invalid(message) => {
            let status = if message == "practice was not found" {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, Json(Problem { error: message }))
        }
        DirectoryError::Unavailable(message) => unavailable(message),
    }
}

fn bad_request(error: String) -> (StatusCode, Json<Problem>) {
    (StatusCode::BAD_REQUEST, Json(Problem { error }))
}

fn unavailable(error: String) -> (StatusCode, Json<Problem>) {
    (StatusCode::INTERNAL_SERVER_ERROR, Json(Problem { error }))
}
