use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, anyhow};
use parking_lot::Mutex;
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use rmcp::transport::{ConfigureCommandExt, StreamableHttpClientTransport, TokioChildProcess};
use serde_json::{Value, json};
use tokio::process::Command;
use uuid::Uuid;

use crate::llm::ToolSpec;

#[derive(Clone)]
pub struct McpServerConfig {
    pub id: Uuid,
    pub name: String,
    pub transport: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
}

pub struct McpManager {
    sessions: Mutex<HashMap<String, Arc<rmcp::service::RunningService<rmcp::RoleClient, ()>>>>,
}

impl McpManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }

    pub async fn list_tools(&self, user_id: Uuid, servers: &[McpServerConfig]) -> Vec<ToolSpec> {
        let mut tools = Vec::new();
        for server in servers {
            match self.ensure(user_id, server).await {
                Ok(client) => match client.list_all_tools().await {
                    Ok(listed) => {
                        for tool in listed {
                            tools.push(ToolSpec {
                                name: format!("mcp__{}__{}", server.id, tool.name),
                                description: format!(
                                    "[{}] {}",
                                    server.name,
                                    tool.description.unwrap_or_default()
                                ),
                                parameters: serde_json::to_value(tool.input_schema).unwrap_or(json!({
                                    "type": "object",
                                    "properties": {}
                                })),
                            });
                        }
                    }
                    Err(err) => tracing::warn!("mcp list tools failed for {}: {err}", server.name),
                },
                Err(err) => tracing::warn!("mcp connect failed for {}: {err}", server.name),
            }
        }
        tools
    }

    pub async fn call_tool(&self, user_id: Uuid, tool_name: &str, args: &Value) -> anyhow::Result<String> {
        let rest = tool_name
            .strip_prefix("mcp__")
            .ok_or_else(|| anyhow!("invalid mcp tool name"))?;
        let (server_id, name) = rest
            .split_once("__")
            .ok_or_else(|| anyhow!("invalid mcp tool name"))?;
        let key = format!("{user_id}:{server_id}");
        let client = self
            .sessions
            .lock()
            .get(&key)
            .cloned()
            .ok_or_else(|| anyhow!("mcp server is not connected"))?;
        let mut params = CallToolRequestParams::new(name.to_string());
        if let Some(map) = args.as_object() {
            params = params.with_arguments(map.clone());
        }
        let result = client.call_tool(params).await.context("mcp tool call failed")?;
        Ok(serde_json::to_string_pretty(&result)?)
    }

    async fn ensure(
        &self,
        user_id: Uuid,
        server: &McpServerConfig,
    ) -> anyhow::Result<Arc<rmcp::service::RunningService<rmcp::RoleClient, ()>>> {
        let key = format!("{user_id}:{}", server.id);
        if let Some(existing) = self.sessions.lock().get(&key).cloned() {
            return Ok(existing);
        }
        let client = connect(server).await?;
        let client = Arc::new(client);
        self.sessions.lock().insert(key, client.clone());
        Ok(client)
    }
}

async fn connect(server: &McpServerConfig) -> anyhow::Result<rmcp::service::RunningService<rmcp::RoleClient, ()>> {
    match server.transport.as_str() {
        "http" => {
            let url = server
                .url
                .clone()
                .ok_or_else(|| anyhow!("http mcp server missing url"))?;
            let transport = StreamableHttpClientTransport::from_uri(url);
            ().serve(transport).await.context("failed to start http mcp client")
        }
        _ => {
            let command = server
                .command
                .clone()
                .ok_or_else(|| anyhow!("stdio mcp server missing command"))?;
            let args = server.args.clone();
            let transport = TokioChildProcess::new(Command::new(command).configure(move |cmd| {
                cmd.args(args);
            }))?;
            ().serve(transport).await.context("failed to start stdio mcp client")
        }
    }
}
