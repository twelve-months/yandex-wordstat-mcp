// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Async stdio JSON-RPC 2.0 MCP server loop with degraded startup support.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use crate::client::WordstatClient;
use crate::error::WordstatError;
use crate::mcp::prompts::{get_prompt, list_prompts};
use crate::mcp::protocol::{
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, JsonRpcRequest, JsonRpcResponse,
    METHOD_NOT_FOUND, PARSE_ERROR, negotiate_protocol_version,
};
use crate::mcp::resources::{list_resources, read_resource};
use crate::mcp::tools::{call_tool, list_tools};

const BASE_INSTRUCTIONS: &str = "\
Яндекс Вордстат — агрегированная статистика поискового спроса в Яндексе (не Яндекс Директ: кампаний, ставок и кликов нет). \
Только чтение; один платный вызов обрабатывает одну фразу (квота Yandex Cloud Search API: 10 RPS, 100 RPH). \
Повторы и дерево регионов кэшируются в SQLite бесплатно. \
`dynamics` допускает из операторов только `+`, тогда как `top_requests` и `regions` поддерживают все операторы Вордстата. \
При ошибке 401/403 проблема в ключе или `WORDSTAT_FOLDER_ID`; 429/таймаут в платных методах автоматически не дублируются.";

const UNCONFIGURED_PREFIX: &str = "\
ВНИМАНИЕ: Яндекс Вордстат ещё не настроен — не заданы WORDSTAT_API_KEY (или WORDSTAT_IAM_TOKEN) и/или WORDSTAT_FOLDER_ID, \
поэтому платные API-инструменты вернут ошибку. Оператор должен добавить переменные окружения в конфиг MCP-клиента и перезапустить сервер. ";

/// Stateless-per-session MCP server wrapping a shared [`WordstatClient`].
pub struct McpServer {
    client: Arc<WordstatClient>,
    server_version: String,
    initialized: bool,
}

impl McpServer {
    /// Creates a new MCP server using the crate version.
    #[must_use]
    pub fn new(client: Arc<WordstatClient>) -> Self {
        Self {
            client,
            server_version: env!("CARGO_PKG_VERSION").to_owned(),
            initialized: false,
        }
    }

    /// Builds session instructions, prepending actionable diagnostics in degraded mode.
    #[must_use]
    pub fn instructions(&self) -> String {
        let cfg = self.client.config();
        if cfg.is_configured() {
            BASE_INSTRUCTIONS.to_owned()
        } else if let Some((_, msg)) = &cfg.config_problem {
            format!("ВНИМАНИЕ: Ошибка конфигурации Яндекс Вордстат: {msg} {BASE_INSTRUCTIONS}")
        } else {
            format!("{UNCONFIGURED_PREFIX}{BASE_INSTRUCTIONS}")
        }
    }

    /// Serves newline-delimited JSON-RPC 2.0 messages until EOF.
    pub async fn serve<R, W>(&mut self, reader: R, mut writer: W) -> Result<(), WordstatError>
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut lines = reader.lines();
        while let Some(line) = lines.next_line().await? {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(reply) = self.handle_line(trimmed).await {
                writer.write_all(reply.as_bytes()).await?;
                writer.write_all(b"\n").await?;
                writer.flush().await?;
            }
        }
        Ok(())
    }

    /// Handles a single JSON-RPC line; returns `None` for notifications.
    pub async fn handle_line(&mut self, line: &str) -> Option<String> {
        let req: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(r) => r,
            Err(err) => {
                let resp =
                    JsonRpcResponse::err(Value::Null, PARSE_ERROR, format!("Invalid JSON: {err}"));
                return serde_json::to_string(&resp).ok();
            }
        };

        let Some(id) = req.id.clone() else {
            // JSON-RPC notification (e.g. notifications/initialized) — no response sent.
            if req.method == "notifications/initialized" {
                self.initialized = true;
            }
            return None;
        };

        if req.jsonrpc != "2.0" {
            let resp = JsonRpcResponse::err(id, INVALID_REQUEST, "jsonrpc must be '2.0'");
            return serde_json::to_string(&resp).ok();
        }

        let resp = self.dispatch(id, &req.method, req.params).await;
        serde_json::to_string(&resp).ok()
    }

    async fn dispatch(
        &mut self,
        id: Value,
        method: &str,
        params: Option<Value>,
    ) -> JsonRpcResponse {
        match method {
            "initialize" => {
                let requested = params
                    .as_ref()
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(Value::as_str);
                let version = negotiate_protocol_version(requested);
                self.initialized = true;
                JsonRpcResponse::ok(
                    id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": {
                            "tools": { "listChanged": false },
                            "prompts": { "listChanged": false },
                            "resources": { "subscribe": false, "listChanged": false }
                        },
                        "serverInfo": {
                            "name": "yandex-wordstat-mcp",
                            "title": "Yandex Wordstat MCP",
                            "version": self.server_version,
                            "description": "Быстрый нативный CLI и MCP-сервер для Яндекс Вордстата (Search API v2)",
                            "websiteUrl": "https://twelve-months.github.io/yandex-wordstat-mcp/"
                        },
                        "instructions": self.instructions()
                    }),
                )
            }
            "ping" | "logging/setLevel" => JsonRpcResponse::ok(id, json!({})),
            "tools/list" => JsonRpcResponse::ok(id, list_tools()),
            "tools/call" => {
                let Some(p) = params.as_ref().and_then(Value::as_object) else {
                    return JsonRpcResponse::err(id, INVALID_PARAMS, "params must be an object");
                };
                let Some(name) = p.get("name").and_then(Value::as_str) else {
                    return JsonRpcResponse::err(id, INVALID_PARAMS, "tools/call requires name");
                };
                let args = p.get("arguments").cloned().unwrap_or(Value::Null);
                match Box::pin(call_tool(&self.client, name, args)).await {
                    Ok(result) => JsonRpcResponse::ok(id, result),
                    Err(msg) => JsonRpcResponse::err(id, INVALID_PARAMS, msg),
                }
            }
            "prompts/list" => JsonRpcResponse::ok(id, list_prompts()),
            "prompts/get" => {
                let Some(p) = params.as_ref().and_then(Value::as_object) else {
                    return JsonRpcResponse::err(id, INVALID_PARAMS, "params must be an object");
                };
                let Some(name) = p.get("name").and_then(Value::as_str) else {
                    return JsonRpcResponse::err(id, INVALID_PARAMS, "prompts/get requires name");
                };
                let args = p.get("arguments").and_then(Value::as_object);
                match get_prompt(name, args) {
                    Ok(res) => JsonRpcResponse::ok(id, res),
                    Err(err) => JsonRpcResponse::err(id, INVALID_PARAMS, err.to_string()),
                }
            }
            "resources/list" => JsonRpcResponse::ok(id, list_resources()),
            "resources/read" => {
                let Some(p) = params.as_ref().and_then(Value::as_object) else {
                    return JsonRpcResponse::err(id, INVALID_PARAMS, "params must be an object");
                };
                let Some(uri) = p.get("uri").and_then(Value::as_str) else {
                    return JsonRpcResponse::err(id, INVALID_PARAMS, "resources/read requires uri");
                };
                match read_resource(uri) {
                    Ok(res) => JsonRpcResponse::ok(id, res),
                    Err(msg) => JsonRpcResponse::err(id, INVALID_PARAMS, msg),
                }
            }
            other => {
                if other.starts_with("$/") {
                    JsonRpcResponse::err(id, INTERNAL_ERROR, format!("Unsupported request {other}"))
                } else {
                    JsonRpcResponse::err(id, METHOD_NOT_FOUND, format!("Method not found: {other}"))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Cursor;

    use super::*;
    use crate::config::Config;
    use crate::rate_limit::{SlidingWindowLimiter, SystemClock};
    use crate::store::StateStore;

    fn test_server(configured: bool) -> McpServer {
        let mut env = HashMap::new();
        if configured {
            env.insert("WORDSTAT_API_KEY".into(), "test-key".into());
            env.insert("WORDSTAT_FOLDER_ID".into(), "fld-123".into());
        }
        let cfg = Config::load_or_degraded(&env);
        let clock = Arc::new(SystemClock);
        let store = Arc::new(StateStore::open_in_memory(clock.clone()).expect("mem"));
        let limiter = Arc::new(SlidingWindowLimiter::new(10, 100, clock.clone()));
        let client = Arc::new(WordstatClient::with_parts(cfg, store, limiter, clock).expect("cli"));
        McpServer::new(client)
    }

    #[tokio::test]
    async fn handles_initialize_degraded_notifications_and_errors() {
        let mut srv = test_server(false);
        assert!(srv.instructions().contains("ВНИМАНИЕ"));

        let init_line = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
        let notif = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#;
        let status =
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"service_status"}}"#;
        let bad_json = "{not json";
        let unknown_m = r#"{"jsonrpc":"2.0","id":4,"method":"foo/bar"}"#;

        let input = format!("{init_line}\n{notif}\n\n{ping}\n{status}\n{bad_json}\n{unknown_m}\n");
        let reader = Cursor::new(input.into_bytes());
        let mut output = Vec::new();
        srv.serve(reader, &mut output).await.expect("serve");

        let out_str = String::from_utf8(output).expect("utf8");
        let lines: Vec<Value> = out_str
            .lines()
            .map(|l| serde_json::from_str(l).expect("json"))
            .collect();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0]["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(lines[1]["result"], json!({}));
        assert_eq!(
            lines[2]["result"]["structuredContent"]["config"]["configured"],
            false
        );
        assert_eq!(lines[3]["error"]["code"], PARSE_ERROR);
        assert_eq!(lines[4]["error"]["code"], METHOD_NOT_FOUND);
    }
}
