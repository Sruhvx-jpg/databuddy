#![forbid(unsafe_code)]

use std::process::ExitCode;

use actix_web::{HttpServer, web};
use api::create_app_factory;
use api::state::AppState;
use db_config::{AppConfig, StorageBackend};
use db_db::Database;
use db_storage::{ObjectStoreBackend, S3StoreConfig};
use db_telemetry::{LogFormat, init_telemetry};

#[actix_web::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!(error = %err, "databuddy-api terminated with error");
            eprintln!("databuddy-api fatal error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::from_env()?;

    let log_format = if config.is_production() {
        LogFormat::Json
    } else {
        LogFormat::Pretty
    };
    init_telemetry(log_format, &config.rust_log);

    let bind_addr = config.bind_addr();
    let db = Database::connect(&config.database_url).await?;
    let storage = init_storage(&config)?;
    let state = web::Data::new(AppState::from_config(config, db, storage)?);

    tracing::info!(bind_addr = %bind_addr, "starting databuddy-api server");

    let server = HttpServer::new(move || create_app_factory(state.clone()))
        .disable_signals()
        .shutdown_timeout(30)
        .bind(&bind_addr)?
        .run();

    let server_handle = server.handle();
    let shutdown_task = tokio::spawn(async move {
        wait_for_shutdown_signal().await;
        tracing::info!("shutdown signal received; draining in-flight HTTP requests");
        server_handle.stop(true).await;
    });

    server.await?;
    shutdown_task.abort();
    tracing::info!("databuddy-api shut down cleanly");
    Ok(())
}

fn init_storage(config: &AppConfig) -> Result<ObjectStoreBackend, Box<dyn std::error::Error>> {
    match config.storage_backend {
        StorageBackend::Local => Ok(ObjectStoreBackend::local(&config.storage_local_dir)?),
        StorageBackend::S3 => {
            let endpoint = config
                .s3_endpoint
                .as_deref()
                .ok_or("missing S3_ENDPOINT for s3 storage backend")?;
            let region = config.s3_region.as_deref().unwrap_or("us-east-1");
            let bucket = config
                .s3_bucket
                .as_deref()
                .ok_or("missing S3_BUCKET for s3 storage backend")?;
            let access_key_id = config
                .s3_access_key_id
                .as_ref()
                .map(|s| s.expose())
                .ok_or("missing S3_ACCESS_KEY_ID for s3 storage backend")?;
            let secret_access_key = config
                .s3_secret_access_key
                .as_ref()
                .map(|s| s.expose())
                .ok_or("missing S3_SECRET_ACCESS_KEY for s3 storage backend")?;
            let allow_http = endpoint.starts_with("http://") && !config.is_production();

            let s3_cfg = S3StoreConfig {
                endpoint: endpoint.to_owned(),
                region: region.to_owned(),
                bucket: bucket.to_owned(),
                access_key_id: access_key_id.to_owned(),
                secret_access_key: secret_access_key.to_owned(),
                allow_http,
            };
            Ok(ObjectStoreBackend::s3(&s3_cfg)?)
        }
    }
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut sigterm = match signal(SignalKind::terminate()) {
            Ok(stream) => Some(stream),
            Err(err) => {
                tracing::warn!(error = %err, "failed to install SIGTERM handler; falling back to SIGINT");
                None
            }
        };

        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut stream) = sigterm {
                    let _ = stream.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }

    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
