//! `scalarfx_mcpd` — the MCP server daemon binary.
//!
//! Environment:
//!   SCALARFX_URL            scalarfxd base URL (default http://127.0.0.1:1337)
//!   SCALARFX_API_KEY        fallback API key (optional); clients send
//!                           `Authorization: Bearer <key>` per call — unset
//!                           means the header is required
//!   SCALARFX_BROKER_SLOT    default slot when a tool call omits `slot`
//!   SCALARFX_MCP_BIND_ADDR  bind address (default 127.0.0.1:13380)
//!   SCALARFX_MCP_ALLOWED_HOSTS  extra request Host headers accepted (comma-
//!                           separated; localhost always allowed) — needed
//!                           when reverse-proxied under a public domain
//!   RUST_LOG                log filter (default info)

use std::net::SocketAddr;

use anyhow::{Context, Result};
use axum::Router;
use axum::extract::Json;
use axum::routing::get;
use rmcp::transport::StreamableHttpServerConfig;
use rmcp::transport::streamable_http_server::StreamableHttpService;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use scalarfx_mcp::ScalarFxMcp;
use scalarfx_sdk::Client;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::registry()
        .with(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,scalarfx_mcp=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let url = std::env::var("SCALARFX_URL").unwrap_or_else(|_| "http://127.0.0.1:1337".to_string());
    let api_key = std::env::var("SCALARFX_API_KEY").unwrap_or_default();
    let default_slot = match std::env::var("SCALARFX_BROKER_SLOT") {
        Ok(raw) => Some(
            raw.trim()
                .parse::<i32>()
                .with_context(|| format!("SCALARFX_BROKER_SLOT is not an integer: {raw:?}"))?,
        ),
        Err(_) => None,
    };
    let bind: SocketAddr = std::env::var("SCALARFX_MCP_BIND_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:13380".to_string())
        .parse()
        .context("SCALARFX_MCP_BIND_ADDR is not a valid address")?;

    // Hostnames accepted in the request `Host` header (DNS-rebinding guard).
    // The localhost defaults always stay; extra public hostnames come from
    // `SCALARFX_MCP_ALLOWED_HOSTS` (comma-separated).
    let mut config = StreamableHttpServerConfig::default();
    config.allowed_hosts.extend(
        std::env::var("SCALARFX_MCP_ALLOWED_HOSTS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(String::from),
    );

    // The env key is the fallback identity for requests without an
    // `Authorization` header; unset/empty means the header is required.
    let fallback = if api_key.trim().is_empty() {
        None
    } else {
        let mut client = Client::new(&url, api_key.trim())
            .context("building the scalarfx SDK client from SCALARFX_API_KEY")?;
        if let Some(slot) = default_slot {
            client = client.with_slot(slot);
        }
        Some(client)
    };
    if fallback.is_none() {
        tracing::info!("SCALARFX_API_KEY unset — clients must send Authorization: Bearer <key>");
    }

    // The factory hands out one server handle per MCP session; each tool call
    // resolves its SDK client from the request's `Authorization: Bearer`
    // header, falling back to the env-bound key when configured.
    let base_url = url.clone();
    let service = StreamableHttpService::new(
        move || {
            Ok(ScalarFxMcp::new(
                fallback.clone(),
                base_url.clone(),
                default_slot,
            ))
        },
        LocalSessionManager::default().into(),
        config,
    );

    let app = Router::new()
        .route(
            "/health",
            get(|| async { Json(serde_json::json!({ "status": "ok" })) }),
        )
        .nest_service("/mcp", service);

    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .with_context(|| format!("binding {bind}"))?;
    tracing::info!("scalarfx_mcpd listening on http://{bind}/mcp (scalarfx at {url})");

    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c().await.ok();
            tracing::info!("shutdown signal received");
        })
        .await
        .context("MCP server error")?;
    Ok(())
}
