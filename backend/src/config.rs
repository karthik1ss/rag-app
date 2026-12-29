use std::env;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub bind: String,
    pub auth_secret: String,
    pub auth_dev_bypass: bool,
    pub upload_dir: PathBuf,
    pub ollama_base_url: String,
    pub chat_provider: String,
    pub embed_provider: String,
    pub chat_model: String,
    pub embed_model: String,
    pub openai_api_key: Option<String>,
    pub anthropic_api_key: Option<String>,
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub google_cse_api_key: Option<String>,
    pub google_cse_cx: Option<String>,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            database_url: env_or("DATABASE_URL", "postgres://rag:rag@127.0.0.1:5433/rag"),
            bind: env_or("BACKEND_BIND", "127.0.0.1:8080"),
            auth_secret: env_or("AUTH_SECRET", "dev-only-change-me"),
            auth_dev_bypass: env_bool("AUTH_DEV_BYPASS", true),
            upload_dir: PathBuf::from(env_or("UPLOAD_DIR", "./data/uploads")),
            ollama_base_url: env_or("OLLAMA_BASE_URL", "http://127.0.0.1:11434"),
            chat_provider: env_or("CHAT_PROVIDER", "ollama"),
            embed_provider: env_or("EMBED_PROVIDER", "ollama"),
            chat_model: env_or("CHAT_MODEL", "llama3.2"),
            embed_model: env_or("EMBED_MODEL", "nomic-embed-text"),
            openai_api_key: env_opt("OPENAI_API_KEY"),
            anthropic_api_key: env_opt("ANTHROPIC_API_KEY"),
            google_client_id: env_opt("GOOGLE_CLIENT_ID"),
            google_client_secret: env_opt("GOOGLE_CLIENT_SECRET"),
            google_cse_api_key: env_opt("GOOGLE_CSE_API_KEY"),
            google_cse_cx: env_opt("GOOGLE_CSE_CX"),
        })
    }

    pub fn google_oauth_enabled(&self) -> bool {
        self.google_client_id.is_some() && self.google_client_secret.is_some()
    }

    pub fn google_search_enabled(&self) -> bool {
        self.google_cse_api_key.is_some() && self.google_cse_cx.is_some()
    }
}

fn env_or(key: &str, default: &str) -> String {
    env::var(key).unwrap_or_else(|_| default.to_string())
}

fn env_opt(key: &str) -> Option<String> {
    env::var(key).ok().filter(|v| !v.trim().is_empty())
}

fn env_bool(key: &str, default: bool) -> bool {
    env::var(key)
        .ok()
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(default)
}
