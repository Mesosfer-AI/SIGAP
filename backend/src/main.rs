use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Load .env via AppConfig before tracing so RUST_LOG in .env takes effect.
    let config = backend::config::AppConfig::from_env();
    init_tracing();

    let magma_credentials_configured = config.has_magma_credentials();
    let postgres_enabled = config.database_url.is_some();
    let redis_enabled = config.redis_url.is_some();

    tracing::info!(
        magma_credentials_configured,
        postgres_enabled,
        redis_enabled,
        bind_addr = %config.bind_addr,
        "starting SIGAP-Rute BFF"
    );

    let state = backend::core::state::AppState::init(config.clone()).await?;

    if let Err(err) = state.sync_all_regions().await {
        tracing::warn!(
            error = %err,
            "initial snapshot sync failed; serving cached/on-demand data"
        );
    }

    let listener = tokio::net::TcpListener::bind(&config.bind_addr).await?;
    let local_addr = listener.local_addr()?;

    let poller_handle = backend::services::scheduler::spawn_background_poller(state.clone());

    let swagger_ui_url = if local_addr.ip().is_unspecified() {
        format!("http://localhost:{}/swagger-ui", local_addr.port())
    } else {
        format!("http://{local_addr}/swagger-ui")
    };

    tracing::info!(
        bind_addr = %local_addr,
        swagger_ui = %swagger_ui_url,
        "listening for HTTP requests"
    );

    let serve_result = axum::serve(listener, backend::build_app(state))
        .with_graceful_shutdown(shutdown_signal())
        .await;

    poller_handle.abort();
    let _ = poller_handle.await;
    tracing::info!("SIGAP-Rute BFF stopped");

    serve_result?;
    Ok(())
}

fn init_tracing() {
    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "backend=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %err, "failed to listen for Ctrl+C signal");
            std::future::pending::<()>().await;
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to listen for SIGTERM signal");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {
            tracing::info!("Ctrl+C received; draining active connections");
        }
        () = terminate => {
            tracing::info!("SIGTERM received; draining active connections");
        }
    }
}
