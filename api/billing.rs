//! Billing function. The runtime owns the transport. zpay runs no database
//! migrations; its tables must already be in the schema of the
//! `database_schema` setting (`zpay` in production).
use std::sync::Arc;

use tower::Layer;
use vercel_runtime::{axum::VercelLayer, Error};
use z_billing_service::{create_router, database, AppState, ServiceConfig};
use z_billing_store::PgStore;

#[tokio::main]
async fn main() -> Result<(), Error> {
    init_logging();
    let config = ServiceConfig::from_env();
    let database_url = config
        .database_url
        .as_deref()
        .ok_or("billing function requires DATABASE_URL")?;
    // Every connection works in schema `zpay` of the shared database, on Neon's
    // direct host; missing tables are logged and shown in /health, not fatal.
    let (pool, check) = database::connect(database_url, config.database_schema, 4)
        .await
        .map_err(|error| {
            tracing::error!(%error, "billing function cannot open its database");
            error
        })?;
    let state = AppState::new(Arc::new(PgStore::new(pool)), config).with_database_check(check);
    let billing = create_router(state);

    // The runtime uses Axum 0.8 and billing uses 0.7. Delegate by Tower service
    // without nesting or rebuilding the URI from client-controlled headers.
    let bridge = axum::Router::new().fallback_service(billing);
    vercel_runtime::run(VercelLayer::new().layer(bridge)).await
}

/// Send `tracing` events to stderr, which Vercel collects as function logs.
///
/// `RUST_LOG` overrides the default `info` level. Vercel timestamps each line,
/// and its log viewer shows raw bytes, so time and ANSI colour are left out.
fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // try_init fails only if a global subscriber is already set; that one wins.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .without_time()
        .try_init();
}
