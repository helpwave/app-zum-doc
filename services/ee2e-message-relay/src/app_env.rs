use std::env;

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

fn misconfigured() -> ! {
    eprintln!("misconfiguration: APP_ENV must be development or production");
    std::process::exit(1);
}
