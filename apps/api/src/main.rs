#![forbid(unsafe_code)]

use std::process::ExitCode;

use actix_web::{HttpServer, web};
use api::create_app_factory;
use api::state::AppState;
use db_config::AppConfig;
use db_db::Database;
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
    let state = web::Data::new(AppState::from_config(config, db)?);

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
