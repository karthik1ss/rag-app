mod auth;
mod config;
mod error;
mod ingest;
mod llm;
mod mcp;
mod rag;
mod rerank;
mod routes;
mod state;
mod tools;

use std::sync::Arc;

use axum::http::{HeaderValue, Method};
use sqlx::postgres::PgPoolOptions;
use tower_http::cors::{Any, CorsLayer};

use crate::config::Config;
use crate::mcp::McpManager;
use crate::rerank::Reranker;
use crate::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    dotenvy::from_filename("../.env").ok();
    tracing_subscriber::fmt().with_target(false).init();

    let config = Config::from_env()?;
    tokio::fs::create_dir_all(&config.upload_dir).await?;

    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;
    let migration = include_str!("../migrations/001_init.sql");
    sqlx::raw_sql(migration).execute(&pool).await?;

    let state = AppState {
        pool,
        config: config.clone(),
        http: reqwest::Client::new(),
        reranker: Arc::new(parking_lot::Mutex::new(Reranker::new())),
        mcp: Arc::new(McpManager::new()),
    };

    let cors = CorsLayer::new()
        .allow_origin([
            "http://127.0.0.1:3000".parse::<HeaderValue>()?,
            "http://localhost:3000".parse::<HeaderValue>()?,
        ])
        .allow_methods([Method::GET, Method::POST, Method::DELETE, Method::OPTIONS])
        .allow_headers(Any);

    let app = routes::router().layer(cors).with_state(state);
    let listener = tokio::net::TcpListener::bind(&config.bind).await?;
    tracing::info!("backend listening on {}", config.bind);
    axum::serve(listener, app).await?;
    Ok(())
}
