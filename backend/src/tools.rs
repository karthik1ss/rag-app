use anyhow::anyhow;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::llm::ToolSpec;
use crate::state::AppState;

pub fn builtin_tools(state: &AppState, drive_connected: bool) -> Vec<ToolSpec> {
    let mut tools = vec![
        ToolSpec {
            name: "web_search".into(),
            description: "Search the public web for current information.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        },
        ToolSpec {
            name: "rag_search".into(),
            description: "Search the current project's uploaded documents with hybrid retrieval.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        },
    ];
    if state.config.google_search_enabled() {
        tools.push(ToolSpec {
            name: "google_search".into(),
            description: "Search Google via Custom Search JSON API.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        });
    }
    if drive_connected {
        tools.push(ToolSpec {
            name: "google_drive_search".into(),
            description: "Search the signed-in user's Google Drive files.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }),
        });
        tools.push(ToolSpec {
            name: "google_drive_read".into(),
            description: "Read a Google Drive file by id.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "file_id": { "type": "string" } },
                "required": ["file_id"]
            }),
        });
    }
    tools
}

pub async fn run_tool(
    state: &AppState,
    user: &AuthUser,
    project_id: Uuid,
    name: &str,
    args: &Value,
) -> anyhow::Result<String> {
    match name {
        "web_search" => web_search(state, arg_str(args, "query")?).await,
        "google_search" => google_search(state, arg_str(args, "query")?).await,
        "google_drive_search" => drive_search(state, user.id, arg_str(args, "query")?).await,
        "google_drive_read" => drive_read(state, user.id, arg_str(args, "file_id")?).await,
        "rag_search" => {
            let hits = crate::rag::hybrid_search(state, project_id, arg_str(args, "query")?, 5).await?;
            Ok(serde_json::to_string_pretty(&hits)?)
        }
        other if other.starts_with("mcp__") => state.mcp.call_tool(user.id, other, args).await,
        _ => Err(anyhow!("unknown tool {name}")),
    }
}

fn arg_str<'a>(args: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("missing argument {key}"))
}

async fn web_search(state: &AppState, query: &str) -> anyhow::Result<String> {
    let url = format!(
        "https://api.duckduckgo.com/?q={}&format=json&no_html=1&skip_disambig=1",
        urlencoding(query)
    );
    let body: Value = state.http.get(url).send().await?.json().await.unwrap_or(json!({}));
    let mut lines = Vec::new();
    if let Some(abs) = body.get("AbstractText").and_then(|v| v.as_str()) {
        if !abs.is_empty() {
            lines.push(abs.to_string());
        }
    }
    if let Some(topics) = body.get("RelatedTopics").and_then(|v| v.as_array()) {
        for topic in topics.iter().take(5) {
            if let Some(text) = topic.get("Text").and_then(|v| v.as_str()) {
                lines.push(text.to_string());
            }
        }
    }
    if lines.is_empty() {
        lines.push(format!("No instant answer found for '{query}'. Try a more specific query."));
    }
    Ok(lines.join("\n"))
}

async fn google_search(state: &AppState, query: &str) -> anyhow::Result<String> {
    let key = state
        .config
        .google_cse_api_key
        .as_ref()
        .ok_or_else(|| anyhow!("Google Search is disabled until GOOGLE_CSE_API_KEY is set"))?;
    let cx = state
        .config
        .google_cse_cx
        .as_ref()
        .ok_or_else(|| anyhow!("Google Search is disabled until GOOGLE_CSE_CX is set"))?;
    let url = format!(
        "https://www.googleapis.com/customsearch/v1?key={key}&cx={cx}&q={}",
        urlencoding(query)
    );
    let body: Value = state.http.get(url).send().await?.json().await?;
    let items = body.get("items").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let lines: Vec<String> = items
        .iter()
        .take(5)
        .map(|item| {
            format!(
                "- {} ({})\n  {}",
                item.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                item.get("link").and_then(|v| v.as_str()).unwrap_or(""),
                item.get("snippet").and_then(|v| v.as_str()).unwrap_or("")
            )
        })
        .collect();
    Ok(if lines.is_empty() {
        "No Google results.".into()
    } else {
        lines.join("\n")
    })
}

async fn drive_token(state: &AppState, user_id: Uuid) -> anyhow::Result<String> {
    let token: Option<String> = sqlx::query_scalar("SELECT drive_access_token FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await?;
    token.filter(|t| !t.is_empty()).ok_or_else(|| anyhow!("Google Drive is not connected"))
}

async fn drive_search(state: &AppState, user_id: Uuid, query: &str) -> anyhow::Result<String> {
    let token = drive_token(state, user_id).await?;
    let url = format!(
        "https://www.googleapis.com/drive/v3/files?pageSize=8&fields=files(id,name,mimeType)&q={}",
        urlencoding(&format!("name contains '{query}'"))
    );
    let body: Value = state
        .http
        .get(url)
        .bearer_auth(token)
        .send()
        .await?
        .json()
        .await?;
    Ok(serde_json::to_string_pretty(&body)?)
}

async fn drive_read(state: &AppState, user_id: Uuid, file_id: &str) -> anyhow::Result<String> {
    let token = drive_token(state, user_id).await?;
    let meta: Value = state
        .http
        .get(format!(
            "https://www.googleapis.com/drive/v3/files/{file_id}?fields=id,name,mimeType"
        ))
        .bearer_auth(&token)
        .send()
        .await?
        .json()
        .await?;
    let mime = meta.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
    let url = if mime.starts_with("application/vnd.google-apps") {
        format!("https://www.googleapis.com/drive/v3/files/{file_id}/export?mimeType=text/plain")
    } else {
        format!("https://www.googleapis.com/drive/v3/files/{file_id}?alt=media")
    };
    let text = state.http.get(url).bearer_auth(token).send().await?.text().await?;
    Ok(text.chars().take(8000).collect())
}

fn urlencoding(input: &str) -> String {
    input
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
