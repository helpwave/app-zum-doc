use std::env;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct AppEnv {
    development: bool,
}

impl AppEnv {
    pub fn load() -> Self {
        match env::var("APP_ENV") {
            Err(env::VarError::NotPresent) => Self { development: false },
            Ok(value) => Self::parse(&value),
            Err(env::VarError::NotUnicode(_)) => misconfigured(),
        }
    }

    pub fn allows_cors(self) -> bool {
        self.development
    }

    fn parse(value: &str) -> Self {
        match value.trim() {
            "" => Self { development: false },
            "development" => Self { development: true },
            "production" => Self { development: false },
            _ => misconfigured(),
        }
    }
}

pub fn warn_if_development(app_env: AppEnv) {
    if app_env.development {
        eprintln!("warning: this server is running in development mode");
    }
}

pub async fn development_cors(request: Request, next: Next) -> Response {
    if request.method() == Method::OPTIONS {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NO_CONTENT;
        apply_cors(response.headers_mut());
        return response;
    }
    let mut response = next.run(request).await;
    apply_cors(response.headers_mut());
    response
}

fn apply_cors(headers: &mut axum::http::HeaderMap) {
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("content-type"),
    );
}

fn misconfigured() -> ! {
    eprintln!("misconfiguration: APP_ENV must be development or production");
    std::process::exit(1);
}
