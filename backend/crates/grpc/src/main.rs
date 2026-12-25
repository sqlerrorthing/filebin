#![feature(impl_trait_in_assoc_type)]

use crate::config::{CONFIG, Db, Redis, Storage};
use crate::schema::api::folder::v1::files_service_server::FilesServiceServer;
use crate::schema::api::folder::v1::folder_service_server::FolderServiceServer;
use crate::schema::api::folder::v1::share_service_server::ShareServiceServer;
use crate::v1::files::BasicGrpcFilesService;
use crate::v1::folder::BasicGrpcFolderService;
use crate::v1::share::BasicGrpcShareService;
use ::raw::service::basic::BasicRawService;
use amqprs::connection::Connection;
use auth::service::jwt::JwtTokenService;
use aws_config::{BehaviorVersion, Region};
use aws_sdk_s3::config::Credentials;
use cache::Cache;
use deadpool_redis::Runtime;
use download::service::basic::BasicDownloadService;
use files::service::basic::BasicFilesService;
use files::storage::s3::S3FilesStorage;
use folders::service::FoldersService;
use folders::service::basic::BasicFoldersService;
use id_generator::service::random::RandomIdGeneratorService;
use sea_orm::{Database, DatabaseConnection, DbErr};
use sea_orm_migration::migrator::MigratorTrait;
use secrecy::ExposeSecret;
use share::service::SessionSignal;
use share::service::basic::BasicShareService;
use std::time::Duration;
use tokio::time::{MissedTickBehavior, interval};
use tonic::codegen::http::{HeaderName, Method, header};
use tonic::service::Routes;
use tonic::transport::Server;
use tonic_web::GrpcWebLayer;
use tower_http::cors::CorsLayer;
use tracing::{error, info};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};
use updates::service::FolderUpdate;
use updates::service::basic::BasicUpdatesService;
use upload::service::basic::{BasicUploadService, Limits};
use utils::events::local::LocalEventBus;
use utils::events::rabbitmq::RabbitMQEventBus;
use utils::events::{Event, EventBus};

pub mod config;
pub mod raw;
pub mod schema;
pub mod v1;

const EXPIRED_FOLDERS_CHECK_INTERVAL: Duration = Duration::from_secs(60);

async fn up_db(config: &Db) -> Result<DatabaseConnection, DbErr> {
    info!("Connecting to postgres db");
    let db = Database::connect(&config.postgres_url).await?;

    info!("Db connected. Running migrator");
    migration::Migrator::up(&db, None).await?;

    Ok(db)
}

fn up_redis(config: &Redis) -> color_eyre::Result<deadpool_redis::Pool> {
    Ok(deadpool_redis::Config::from_url(&config.url).create_pool(Some(Runtime::Tokio1))?)
}

async fn up_s3_client(config: &Storage) -> aws_sdk_s3::Client {
    let creds = Credentials::new(
        config.access_key.expose_secret(),
        config.secret_key.expose_secret(),
        None,
        None,
        "config",
    );

    let mut builder = aws_config::defaults(BehaviorVersion::latest())
        .region(Region::new(config.region.clone()))
        .credentials_provider(creds);

    if let Some(url) = &config.endpoint_url {
        builder = builder.endpoint_url(url);
    }

    let loaded = builder.load().await;
    let s3_config_builder = aws_sdk_s3::config::Builder::from(&loaded)
        .force_path_style(config.force_path_style.unwrap_or(true));

    aws_sdk_s3::Client::from_conf(s3_config_builder.build())
}

async fn up_rabbitmq() -> color_eyre::Result<Option<Connection>> {
    let Some(url) = &CONFIG.rabbitmq.url else {
        return Ok(None);
    };

    Ok(Some(Connection::open(&url.as_str().try_into()?).await?))
}

fn tracing() {
    tracing_subscriber::registry()
        .with(fmt::layer())
        .with(EnvFilter::from_default_env())
        .init()
}

/// Services live until the process exits, so they are leaked to be shared by reference
fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

/// Events go through RabbitMQ if there is more than one instance
fn event_bus<E: Event>(
    rabbitmq: Option<&Connection>,
    routing_prefix: &'static str,
) -> &'static dyn EventBus<E> {
    match rabbitmq {
        Some(connection) => leak(RabbitMQEventBus::new(
            CONFIG.rabbitmq.exchange.clone(),
            connection.clone(),
            routing_prefix,
        )),
        None => leak(LocalEventBus::default()),
    }
}

async fn delete_expired_folders(folders_service: impl FoldersService) {
    let mut interval = interval(EXPIRED_FOLDERS_CHECK_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        interval.tick().await;

        match folders_service.delete_expired_folders().await {
            Ok(0) => {}
            Ok(count) => info!(count, "deleted expired folders"),
            Err(e) => error!(error = %e, "failed to delete expired folders"),
        }
    }
}

fn cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(&CONFIG.cors)
        .allow_methods([Method::POST, Method::GET])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("x-grpc-web"),
            HeaderName::from_static("x-user-agent"),
            HeaderName::from_static("grpc-timeout"),
        ])
        .expose_headers([
            HeaderName::from_static("grpc-status"),
            HeaderName::from_static("grpc-message"),
            HeaderName::from_static("grpc-status-details-bin"),
        ])
}

#[tokio::main]
async fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    tracing();

    let db = leak(up_db(&CONFIG.db).await?);
    let redis = leak(up_redis(&CONFIG.redis)?);
    info!("Redis connected");
    let rabbitmq = up_rabbitmq()
        .await?
        .inspect(|_| info!("RabbitMQ connected"));

    let updates_service = leak(BasicUpdatesService::new(event_bus::<FolderUpdate>(
        rabbitmq.as_ref(),
        "folders",
    )));

    let token_service = leak(JwtTokenService::new(
        CONFIG.jwt.expires,
        CONFIG.jwt.secret.expose_secret(),
    ));

    let files_storage = leak(S3FilesStorage::new(
        up_s3_client(&CONFIG.storage).await,
        CONFIG.storage.bucket.clone(),
    ));

    let files_service = leak(BasicFilesService::new(
        files_storage,
        Cache::new(redis, db, CONFIG.caches.files.as_secs() as _),
        RandomIdGeneratorService,
        updates_service,
    ));

    let folders_service = leak(BasicFoldersService::new(
        Cache::new(redis, db, CONFIG.caches.folders.as_secs() as _),
        files_service,
        RandomIdGeneratorService,
        updates_service,
    ));

    tokio::spawn(delete_expired_folders(folders_service));

    let download_service = BasicDownloadService::new(files_service, folders_service);

    let raw_service = BasicRawService::new(files_service, folders_service);

    let upload_service = BasicUploadService::new(
        files_service,
        folders_service,
        token_service,
        updates_service,
        redis,
        Limits {
            max_filesize: CONFIG.limits.max_filesize.as_u64(),
            max_files_per_folder: CONFIG.limits.max_files_per_folder,
            max_folder_size: CONFIG.limits.max_folder_size.as_u64(),
            max_chunk_size: 6 * 1024 * 1024, // at least 5 MB required by S3
        },
    );

    let share_service = BasicShareService::new(
        redis,
        folders_service,
        CONFIG.share.code_ttl,
        event_bus::<SessionSignal>(rabbitmq.as_ref(), "share"),
    );

    let grpc_routes = Routes::new(FolderServiceServer::new(BasicGrpcFolderService::new(
        folders_service,
        token_service,
        updates_service,
    )))
    .add_service(
        FilesServiceServer::new(BasicGrpcFilesService::new(
            files_service,
            folders_service,
            download_service,
            upload_service,
            token_service,
        ))
        .max_decoding_message_size(16 * 1024 * 1024)
        .max_encoding_message_size(16 * 1024 * 1024),
    )
    .add_service(ShareServiceServer::new(BasicGrpcShareService::new(
        share_service,
    )));

    // The gRPC-Web layer rejects ordinary HTTP/1.1 requests, so it must not wrap raw files
    let routes = grpc_routes
        .into_axum_router()
        .layer(GrpcWebLayer::new())
        .merge(raw::router(raw_service));

    Server::builder()
        .accept_http1(true)
        .layer(cors())
        .add_routes(Routes::from(routes))
        .serve("0.0.0.0:50051".parse()?)
        .await?;

    Ok(())
}
