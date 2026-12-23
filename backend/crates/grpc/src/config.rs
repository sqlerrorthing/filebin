use byte_unit::Byte;
use config_impl::{ConfigError, FileFormat};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use std::env::var;
use std::sync::LazyLock;
use std::time::Duration;
use tower_http::cors::AllowOrigin;
use wildmatch::WildMatch;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    pub cors: CorsOrigins,
    pub jwt: Jwt,
    pub caches: Caches,
    pub share: Share,
    pub redis: Redis,
    pub rabbitmq: Rabbitmq,
    pub limits: Limits,
    pub storage: Storage,
    pub db: Db,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Jwt {
    #[serde(with = "humantime_serde")]
    pub expires: Duration,
    pub secret: SecretString,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Caches {
    #[serde(with = "humantime_serde")]
    pub folders: Duration,
    #[serde(with = "humantime_serde")]
    pub files: Duration,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Share {
    #[serde(with = "humantime_serde")]
    pub code_ttl: Duration,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Redis {
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rabbitmq {
    pub url: Option<String>,
    pub exchange: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Limits {
    pub max_filesize: Byte,
    pub max_files_per_folder: u32,
    pub max_folder_size: Byte,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Storage {
    pub access_key: SecretString,
    pub secret_key: SecretString,
    pub bucket: String,
    pub region: String,
    pub endpoint_url: Option<String>,
    pub force_path_style: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Db {
    pub postgres_url: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(rename_all = "snake_case", untagged)]
pub enum CorsOrigins {
    Single(String),
    List(Vec<String>),
}

impl From<&CorsOrigins> for AllowOrigin {
    fn from(value: &CorsOrigins) -> Self {
        fn match_origins(origins: &[impl AsRef<str>]) -> AllowOrigin {
            let origins: Vec<&str> = origins.iter().map(AsRef::as_ref).collect();

            if origins.iter().any(|o| o.contains(['?', '*'])) {
                let patterns: Vec<_> = origins.into_iter().map(WildMatch::new).collect();
                AllowOrigin::predicate(move |val, _| {
                    val.to_str()
                        .is_ok_and(|s| patterns.iter().any(|p| p.matches(s)))
                })
            } else {
                AllowOrigin::list(origins.into_iter().map(|o| o.parse().unwrap()))
            }
        }

        match value {
            CorsOrigins::Single(origin) if origin == "*" => AllowOrigin::mirror_request(),
            CorsOrigins::Single(origin) => match_origins(&[origin]),
            CorsOrigins::List(origins) => match_origins(origins),
        }
    }
}

pub static CONFIG: LazyLock<Config> = LazyLock::new(|| validate_config(load_config().unwrap()));

fn validate_config(config: Config) -> Config {
    if config.jwt.secret.expose_secret().len() < 32 {
        panic!("jwt.secret is less than 32 symbols!")
    }

    config
}

fn load_config() -> Result<Config, ConfigError> {
    let mut builder = config_impl::Config::builder();

    if let Ok(cfg) = var("SERVER__CONFIG") {
        builder = builder.add_source(config_impl::File::new(&cfg, FileFormat::Yaml));
    }

    builder
        .add_source(config_impl::Environment::with_prefix("SERVER").separator("__"))
        .build()?
        .try_deserialize()
}
