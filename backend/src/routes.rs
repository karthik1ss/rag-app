use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::stream::{self, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::convert::Infallible;
use tokio::fs;
use uuid::Uuid;

use crate::auth::{self, AuthUser};
use crate::error::{AppError, AppResult};
use crate::llm::{self, ChatMessage};
use crate::mcp::McpServerConfig;
use crate::state::AppState;
use crate::tools;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/auth/status", get(auth_status))
        .route("/auth/dev", post(dev_login))
        .route("/auth/google", post(google_login))
        .route("/me", get(me))
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/{id}", get(get_project).delete(delete_project))
        .route("/projects/{id}/chats", get(list_chats).post(create_chat))
        .route("/projects/{id}/documents", get(list_documents).post(upload_documents))
        .route("/chats/{id}", get(get_chat))
        .route("/chats/{id}/messages", get(list_messages).post(send_message))
        .route("/connectors", get(list_connectors).post(create_connector))
        .route("/connectors/{id}", axum::routing::delete(delete_connector))
        .route("/tools", get(list_tools))
}

async fn health() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn auth_status(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "google_oauth": state.config.google_oauth_enabled(),
        "google_search": state.config.google_search_enabled(),
        "dev_bypass": state.config.auth_dev_bypass,
        "chat_provider": state.config.chat_provider,
        "embed_provider": state.config.embed_provider,
        "chat_model": state.config.chat_model,
        "embed_model": state.config.embed_model
    }))
}

#[derive(Deserialize)]
struct DevLogin {
    email: Option<String>,
    name: Option<String>,
}

async fn dev_login(State(state): State<AppState>, Json(body): Json<DevLogin>) -> AppResult<Json<Value>> {
    if !state.config.auth_dev_bypass {
        return Err(AppError::Forbidden("dev login is disabled".into()));
    }
    let email = body.email.unwrap_or_else(|| "local@rag.local".into());
    let name = body.name.unwrap_or_else(|| "Local User".into());
    let user_id = upsert_user(&state, None, &email, &name, None, None).await?;
    let token = auth::issue_token(&state.config.auth_secret, user_id, &email, &name)?;
    Ok(Json(json!({ "token": token, "user": { "id": user_id, "email": email, "name": name } })))
}

#[derive(Deserialize)]
struct GoogleLogin {
    access_token: String,
}

async fn google_login(State(state): State<AppState>, Json(body): Json<GoogleLogin>) -> AppResult<Json<Value>> {
    if !state.config.google_oauth_enabled() {
        return Err(AppError::Forbidden("Google OAuth is disabled until credentials are set".into()));
    }
    let profile: Value = state
        .http
        .get("https://www.googleapis.com/oauth2/v3/userinfo")
        .bearer_auth(&body.access_token)
        .send()
        .await
        .map_err(|e| AppError::Anyhow(e.into()))?
        .json()
        .await
        .map_err(|e| AppError::Anyhow(e.into()))?;
    let email = profile
        .get("email")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::Unauthorized("google profile missing email".into()))?;
    let name = profile.get("name").and_then(|v| v.as_str()).unwrap_or(email);
    let sub = profile.get("sub").and_then(|v| v.as_str());
    let user_id = upsert_user(&state, sub, email, name, Some(&body.access_token), None).await?;
    let token = auth::issue_token(&state.config.auth_secret, user_id, email, name)?;
    Ok(Json(json!({ "token": token, "user": { "id": user_id, "email": email, "name": name } })))
}

async fn upsert_user(
    state: &AppState,
    google_sub: Option<&str>,
    email: &str,
    name: &str,
    drive_access: Option<&str>,
    drive_refresh: Option<&str>,
) -> AppResult<Uuid> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (google_sub, email, name, drive_access_token, drive_refresh_token)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (email) DO UPDATE SET
            name = EXCLUDED.name,
            google_sub = COALESCE(EXCLUDED.google_sub, users.google_sub),
            drive_access_token = COALESCE(EXCLUDED.drive_access_token, users.drive_access_token),
            drive_refresh_token = COALESCE(EXCLUDED.drive_refresh_token, users.drive_refresh_token)
         RETURNING id",
    )
    .bind(google_sub)
    .bind(email)
    .bind(name)
    .bind(drive_access)
    .bind(drive_refresh)
    .fetch_one(&state.pool)
    .await?;
    Ok(id)
}

async fn me(user: AuthUser) -> Json<Value> {
    Json(json!({ "id": user.id, "email": user.email, "name": user.name }))
}

#[derive(Serialize, sqlx::FromRow)]
struct Project {
    id: Uuid,
    name: String,
    created_at: chrono::DateTime<chrono::Utc>,
}

async fn list_projects(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Vec<Project>>> {
    let rows = sqlx::query_as::<_, Project>(
        "SELECT id, name, created_at FROM projects WHERE user_id = $1 ORDER BY created_at DESC",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct NameBody {
    name: String,
}

async fn create_project(State(state): State<AppState>, user: AuthUser, Json(body): Json<NameBody>) -> AppResult<Json<Project>> {
    if body.name.trim().is_empty() {
        return Err(AppError::BadRequest("project name is required".into()));
    }
    let row = sqlx::query_as::<_, Project>(
        "INSERT INTO projects (user_id, name) VALUES ($1, $2) RETURNING id, name, created_at",
    )
    .bind(user.id)
    .bind(body.name.trim())
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(row))
}

async fn get_project(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Project>> {
    let row = sqlx::query_as::<_, Project>(
        "SELECT id, name, created_at FROM projects WHERE id = $1 AND user_id = $2",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("project not found".into()))?;
    Ok(Json(row))
}

async fn delete_project(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    let result = sqlx::query("DELETE FROM projects WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("project not found".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn require_project(state: &AppState, user_id: Uuid, project_id: Uuid) -> AppResult<()> {
    let exists: Option<Uuid> = sqlx::query_scalar("SELECT id FROM projects WHERE id = $1 AND user_id = $2")
        .bind(project_id)
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?;
    exists.ok_or_else(|| AppError::NotFound("project not found".into()))?;
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
struct Chat {
    id: Uuid,
    project_id: Uuid,
    title: String,
    created_at: chrono::DateTime<chrono::Utc>,
}

async fn list_chats(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Vec<Chat>>> {
    require_project(&state, user.id, id).await?;
    let rows = sqlx::query_as::<_, Chat>(
        "SELECT id, project_id, title, created_at FROM chats WHERE project_id = $1 ORDER BY created_at DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

async fn create_chat(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>, Json(body): Json<NameBody>) -> AppResult<Json<Chat>> {
    require_project(&state, user.id, id).await?;
    let title = if body.name.trim().is_empty() {
        "New chat".to_string()
    } else {
        body.name.trim().to_string()
    };
    let row = sqlx::query_as::<_, Chat>(
        "INSERT INTO chats (project_id, title) VALUES ($1, $2) RETURNING id, project_id, title, created_at",
    )
    .bind(id)
    .bind(title)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(row))
}

async fn get_chat(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Chat>> {
    let row = sqlx::query_as::<_, Chat>(
        "SELECT c.id, c.project_id, c.title, c.created_at
         FROM chats c JOIN projects p ON p.id = c.project_id
         WHERE c.id = $1 AND p.user_id = $2",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("chat not found".into()))?;
    Ok(Json(row))
}

#[derive(Serialize, sqlx::FromRow)]
struct DocumentRow {
    id: Uuid,
    filename: String,
    mime_type: String,
    status: String,
    error: Option<String>,
    created_at: chrono::DateTime<chrono::Utc>,
}

async fn list_documents(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Vec<DocumentRow>>> {
    require_project(&state, user.id, id).await?;
    let rows = sqlx::query_as::<_, DocumentRow>(
        "SELECT id, filename, mime_type, status, error, created_at FROM documents WHERE project_id = $1 ORDER BY created_at DESC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

async fn upload_documents(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    mut multipart: Multipart,
) -> AppResult<Json<Vec<DocumentRow>>> {
    require_project(&state, user.id, id).await?;
    fs::create_dir_all(&state.config.upload_dir)
        .await
        .map_err(|e| AppError::Anyhow(e.into()))?;
    let mut created = Vec::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(e.to_string()))?
    {
        let filename = crate::ingest::safe_filename(field.file_name().unwrap_or("upload.txt"));
        let bytes = field
            .bytes()
            .await
            .map_err(|e| AppError::BadRequest(e.to_string()))?;
        let doc_id = Uuid::new_v4();
        let storage_path = state.config.upload_dir.join(format!("{doc_id}_{filename}"));
        fs::write(&storage_path, &bytes)
            .await
            .map_err(|e| AppError::Anyhow(e.into()))?;
        sqlx::query(
            "INSERT INTO documents (id, project_id, filename, mime_type, storage_path, status)
             VALUES ($1, $2, $3, $4, $5, 'processing')",
        )
        .bind(doc_id)
        .bind(id)
        .bind(&filename)
        .bind(crate::ingest::mime_for(&filename))
        .bind(storage_path.to_string_lossy().as_ref())
        .execute(&state.pool)
        .await?;

        match crate::ingest::extract_text(&filename, &bytes) {
            Ok(text) => {
                if let Err(err) = crate::rag::ingest_document(&state, doc_id, id, &text).await {
                    sqlx::query("UPDATE documents SET status = 'error', error = $2 WHERE id = $1")
                        .bind(doc_id)
                        .bind(err.to_string())
                        .execute(&state.pool)
                        .await?;
                }
            }
            Err(err) => {
                sqlx::query("UPDATE documents SET status = 'error', error = $2 WHERE id = $1")
                    .bind(doc_id)
                    .bind(err.to_string())
                    .execute(&state.pool)
                    .await?;
            }
        }

        let row = sqlx::query_as::<_, DocumentRow>(
            "SELECT id, filename, mime_type, status, error, created_at FROM documents WHERE id = $1",
        )
        .bind(doc_id)
        .fetch_one(&state.pool)
        .await?;
        created.push(row);
    }
    Ok(Json(created))
}

#[derive(Serialize, sqlx::FromRow)]
struct MessageRow {
    id: Uuid,
    role: String,
    content: String,
    citations: Value,
    tool_traces: Value,
    created_at: chrono::DateTime<chrono::Utc>,
}

async fn list_messages(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Vec<MessageRow>>> {
    let _chat = get_chat(State(state.clone()), user, Path(id)).await?;
    let rows = sqlx::query_as::<_, MessageRow>(
        "SELECT id, role, content, citations, tool_traces, created_at FROM messages WHERE chat_id = $1 ORDER BY created_at ASC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct SendBody {
    content: String,
}

async fn send_message(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SendBody>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    if body.content.trim().is_empty() {
        return Err(AppError::BadRequest("message is required".into()));
    }
    let chat = sqlx::query_as::<_, Chat>(
        "SELECT c.id, c.project_id, c.title, c.created_at
         FROM chats c JOIN projects p ON p.id = c.project_id
         WHERE c.id = $1 AND p.user_id = $2",
    )
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::NotFound("chat not found".into()))?;

    sqlx::query("INSERT INTO messages (chat_id, role, content) VALUES ($1, 'user', $2)")
        .bind(id)
        .bind(body.content.trim())
        .execute(&state.pool)
        .await?;

    let history = sqlx::query_as::<_, MessageRow>(
        "SELECT id, role, content, citations, tool_traces, created_at FROM messages WHERE chat_id = $1 ORDER BY created_at ASC",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    let citations = crate::rag::hybrid_search(&state, chat.project_id, body.content.trim(), 5)
        .await
        .unwrap_or_default();
    let drive_connected = drive_connected(&state, user.id).await?;
    let mut tool_specs = tools::builtin_tools(&state, drive_connected);
    let mcp_servers = load_mcp_servers(&state, user.id).await?;
    tool_specs.extend(state.mcp.list_tools(user.id, &mcp_servers).await);

    let context = citations
        .iter()
        .enumerate()
        .map(|(i, c)| format!("[{}] {}:\n{}", i + 1, c.filename, c.content))
        .collect::<Vec<_>>()
        .join("\n\n");

    let mut messages = vec![ChatMessage {
        role: "system".into(),
        content: format!(
            "You are a project research assistant. Use retrieved context and tools when helpful. Cite sources by filename.\n\nRetrieved context:\n{context}"
        ),
        tool_calls: None,
        tool_call_id: None,
    }];
    for msg in history {
        messages.push(ChatMessage {
            role: msg.role,
            content: msg.content,
            tool_calls: None,
            tool_call_id: None,
        });
    }

    let mut traces = Vec::new();
    let mut final_text = String::new();
    for _ in 0..4 {
        let turn = llm::chat(&state.http, &state.config, &messages, &tool_specs)
            .await
            .map_err(AppError::Anyhow)?;
        if turn.tool_calls.is_empty() {
            final_text = turn.content;
            break;
        }
        messages.push(ChatMessage {
            role: "assistant".into(),
            content: turn.content.clone(),
            tool_calls: Some(turn.tool_calls.clone()),
            tool_call_id: None,
        });
        for call in turn.tool_calls {
            let result = tools::run_tool(&state, &user, chat.project_id, &call.name, &call.arguments)
                .await
                .unwrap_or_else(|e| format!("tool error: {e}"));
            traces.push(json!({ "name": call.name, "arguments": call.arguments, "result": result }));
            messages.push(ChatMessage {
                role: "tool".into(),
                content: result,
                tool_calls: None,
                tool_call_id: Some(call.id),
            });
        }
        final_text = turn.content;
    }

    if final_text.trim().is_empty() {
        final_text = "I could not produce an answer.".into();
    }

    sqlx::query("INSERT INTO messages (chat_id, role, content, citations, tool_traces) VALUES ($1, 'assistant', $2, $3, $4)")
        .bind(id)
        .bind(&final_text)
        .bind(json!(citations))
        .bind(json!(traces))
        .execute(&state.pool)
        .await?;

    let events = vec![
        Ok(Event::default().event("citations").data(json!(citations).to_string())),
        Ok(Event::default().event("tools").data(json!(traces).to_string())),
        Ok(Event::default().event("token").data(json!({ "text": final_text }).to_string())),
        Ok(Event::default().event("done").data("{}")),
    ];
    Ok(Sse::new(stream::iter(events)).keep_alive(KeepAlive::default()))
}

async fn drive_connected(state: &AppState, user_id: Uuid) -> AppResult<bool> {
    let token: Option<String> = sqlx::query_scalar("SELECT drive_access_token FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&state.pool)
        .await?;
    Ok(token.filter(|t| !t.is_empty()).is_some())
}

#[derive(Serialize, sqlx::FromRow)]
struct ConnectorRow {
    id: Uuid,
    name: String,
    transport: String,
    command: Option<String>,
    args: Value,
    url: Option<String>,
    enabled: bool,
}

async fn list_connectors(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Vec<ConnectorRow>>> {
    let rows = sqlx::query_as::<_, ConnectorRow>(
        "SELECT id, name, transport, command, args, url, enabled FROM mcp_servers WHERE user_id = $1 ORDER BY created_at DESC",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct ConnectorBody {
    name: String,
    transport: String,
    command: Option<String>,
    args: Option<Vec<String>>,
    url: Option<String>,
}

async fn create_connector(State(state): State<AppState>, user: AuthUser, Json(body): Json<ConnectorBody>) -> AppResult<Json<ConnectorRow>> {
    if body.transport != "stdio" && body.transport != "http" {
        return Err(AppError::BadRequest("transport must be stdio or http".into()));
    }
    let row = sqlx::query_as::<_, ConnectorRow>(
        "INSERT INTO mcp_servers (user_id, name, transport, command, args, url)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING id, name, transport, command, args, url, enabled",
    )
    .bind(user.id)
    .bind(body.name)
    .bind(body.transport)
    .bind(body.command)
    .bind(json!(body.args.unwrap_or_default()))
    .bind(body.url)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(row))
}

async fn delete_connector(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    sqlx::query("DELETE FROM mcp_servers WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_tools(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    let drive = drive_connected(&state, user.id).await?;
    let mut tools = tools::builtin_tools(&state, drive);
    let servers = load_mcp_servers(&state, user.id).await?;
    tools.extend(state.mcp.list_tools(user.id, &servers).await);
    Ok(Json(json!({
        "google_search_enabled": state.config.google_search_enabled(),
        "google_drive_enabled": drive,
        "tools": tools
    })))
}

async fn load_mcp_servers(state: &AppState, user_id: Uuid) -> AppResult<Vec<McpServerConfig>> {
    let rows = sqlx::query_as::<_, ConnectorRow>(
        "SELECT id, name, transport, command, args, url, enabled FROM mcp_servers WHERE user_id = $1 AND enabled = true",
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| McpServerConfig {
            id: r.id,
            name: r.name,
            transport: r.transport,
            command: r.command,
            args: serde_json::from_value(r.args).unwrap_or_default(),
            url: r.url,
        })
        .collect())
}
