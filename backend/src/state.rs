use std::sync::Arc;

use parking_lot::Mutex;
use sqlx::PgPool;

use crate::config::Config;
use crate::mcp::McpManager;
use crate::rerank::Reranker;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Config,
    pub http: reqwest::Client,
    pub reranker: Arc<Mutex<Reranker>>,
    pub mcp: Arc<McpManager>,
}
