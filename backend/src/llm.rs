use anyhow::{Context, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::Config;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct ChatTurn {
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
}

pub async fn embed_texts(http: &reqwest::Client, config: &Config, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
    match config.embed_provider.as_str() {
        "openai" => embed_openai(http, config, texts).await,
        _ => embed_ollama(http, config, texts).await,
    }
}

pub async fn chat(http: &reqwest::Client, config: &Config, messages: &[ChatMessage], tools: &[ToolSpec]) -> anyhow::Result<ChatTurn> {
    match config.chat_provider.as_str() {
        "openai" => chat_openai(http, config, messages, tools).await,
        "anthropic" => chat_anthropic(http, config, messages, tools).await,
        _ => chat_ollama(http, config, messages, tools).await,
    }
}

async fn embed_ollama(http: &reqwest::Client, config: &Config, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
    let prefixed: Vec<String> = texts
        .iter()
        .map(|t| {
            if t.starts_with("search_query:") || t.starts_with("search_document:") {
                t.clone()
            } else {
                format!("search_document: {t}")
            }
        })
        .collect();
    let res = http
        .post(format!("{}/api/embed", config.ollama_base_url))
        .json(&json!({
            "model": config.embed_model,
            "input": prefixed,
        }))
        .send()
        .await
        .context("ollama embed request failed")?;
    if !res.status().is_success() {
        return Err(anyhow!("ollama embed error: {}", res.text().await.unwrap_or_default()));
    }
    let body: Value = res.json().await?;
    let embeddings = body
        .get("embeddings")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("ollama embed response missing embeddings"))?;
    embeddings
        .iter()
        .map(|row| {
            row.as_array()
                .ok_or_else(|| anyhow!("invalid embedding row"))
                .map(|vals| vals.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect())
        })
        .collect()
}

async fn embed_openai(http: &reqwest::Client, config: &Config, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
    let key = config
        .openai_api_key
        .as_ref()
        .ok_or_else(|| anyhow!("OPENAI_API_KEY is required for openai embeddings"))?;
    let res = http
        .post("https://api.openai.com/v1/embeddings")
        .bearer_auth(key)
        .json(&json!({
            "model": "text-embedding-3-small",
            "input": texts,
            "dimensions": 768
        }))
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(anyhow!("openai embed error: {}", res.text().await.unwrap_or_default()));
    }
    let body: Value = res.json().await?;
    let data = body
        .get("data")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("openai embed response missing data"))?;
    data.iter()
        .map(|row| {
            row.get("embedding")
                .and_then(|v| v.as_array())
                .ok_or_else(|| anyhow!("invalid openai embedding"))
                .map(|vals| vals.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect())
        })
        .collect()
}

async fn chat_ollama(
    http: &reqwest::Client,
    config: &Config,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> anyhow::Result<ChatTurn> {
    let ollama_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters
                }
            })
        })
        .collect();
    let mut payload = json!({
        "model": config.chat_model,
        "messages": messages,
        "stream": false
    });
    if !ollama_tools.is_empty() {
        payload["tools"] = json!(ollama_tools);
    }
    let res = http
        .post(format!("{}/api/chat", config.ollama_base_url))
        .json(&payload)
        .send()
        .await
        .context("ollama chat request failed")?;
    if !res.status().is_success() {
        return Err(anyhow!("ollama chat error: {}", res.text().await.unwrap_or_default()));
    }
    let body: Value = res.json().await?;
    let message = body.get("message").cloned().unwrap_or(json!({}));
    let content = message
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let tool_calls = parse_ollama_tool_calls(&message);
    Ok(ChatTurn { content, tool_calls })
}

fn parse_ollama_tool_calls(message: &Value) -> Vec<ToolCall> {
    message
        .get("tool_calls")
        .and_then(|v| v.as_array())
        .map(|calls| {
            calls
                .iter()
                .enumerate()
                .filter_map(|(i, call)| {
                    let func = call.get("function")?;
                    let name = func.get("name")?.as_str()?.to_string();
                    let arguments = match func.get("arguments") {
                        Some(Value::String(s)) => serde_json::from_str(s).unwrap_or(json!({})),
                        Some(v) => v.clone(),
                        None => json!({}),
                    };
                    Some(ToolCall {
                        id: call
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or(&format!("call_{i}"))
                            .to_string(),
                        name,
                        arguments,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn chat_openai(
    http: &reqwest::Client,
    config: &Config,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> anyhow::Result<ChatTurn> {
    let key = config
        .openai_api_key
        .as_ref()
        .ok_or_else(|| anyhow!("OPENAI_API_KEY is required for openai chat"))?;
    let openai_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters
                }
            })
        })
        .collect();
    let mut payload = json!({
        "model": config.chat_model,
        "messages": messages
    });
    if !openai_tools.is_empty() {
        payload["tools"] = json!(openai_tools);
    }
    let res = http
        .post("https://api.openai.com/v1/chat/completions")
        .bearer_auth(key)
        .json(&payload)
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(anyhow!("openai chat error: {}", res.text().await.unwrap_or_default()));
    }
    let body: Value = res.json().await?;
    let message = body
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(json!({}));
    let content = message
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let tool_calls = parse_openai_tool_calls(&message);
    Ok(ChatTurn { content, tool_calls })
}

fn parse_openai_tool_calls(message: &Value) -> Vec<ToolCall> {
    message
        .get("tool_calls")
        .and_then(|v| v.as_array())
        .map(|calls| {
            calls
                .iter()
                .filter_map(|call| {
                    Some(ToolCall {
                        id: call.get("id")?.as_str()?.to_string(),
                        name: call.pointer("/function/name")?.as_str()?.to_string(),
                        arguments: serde_json::from_str(
                            call.pointer("/function/arguments")
                                .and_then(|v| v.as_str())
                                .unwrap_or("{}"),
                        )
                        .unwrap_or(json!({})),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn chat_anthropic(
    http: &reqwest::Client,
    config: &Config,
    messages: &[ChatMessage],
    tools: &[ToolSpec],
) -> anyhow::Result<ChatTurn> {
    let key = config
        .anthropic_api_key
        .as_ref()
        .ok_or_else(|| anyhow!("ANTHROPIC_API_KEY is required for anthropic chat"))?;
    let system = messages
        .iter()
        .filter(|m| m.role == "system")
        .map(|m| m.content.clone())
        .collect::<Vec<_>>()
        .join("\n");
    let converted: Vec<Value> = messages
        .iter()
        .filter(|m| m.role != "system")
        .map(|m| json!({ "role": m.role, "content": m.content }))
        .collect();
    let anthropic_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.parameters
            })
        })
        .collect();
    let mut payload = json!({
        "model": config.chat_model,
        "max_tokens": 2048,
        "system": system,
        "messages": converted
    });
    if !anthropic_tools.is_empty() {
        payload["tools"] = json!(anthropic_tools);
    }
    let res = http
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&payload)
        .send()
        .await?;
    if !res.status().is_success() {
        return Err(anyhow!("anthropic chat error: {}", res.text().await.unwrap_or_default()));
    }
    let body: Value = res.json().await?;
    let mut content = String::new();
    let mut tool_calls = Vec::new();
    if let Some(blocks) = body.get("content").and_then(|v| v.as_array()) {
        for block in blocks {
            match block.get("type").and_then(|v| v.as_str()) {
                Some("text") => {
                    if let Some(text) = block.get("text").and_then(|v| v.as_str()) {
                        content.push_str(text);
                    }
                }
                Some("tool_use") => {
                    tool_calls.push(ToolCall {
                        id: block
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string(),
                        name: block
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        arguments: block.get("input").cloned().unwrap_or(json!({})),
                    });
                }
                _ => {}
            }
        }
    }
    Ok(ChatTurn { content, tool_calls })
}
