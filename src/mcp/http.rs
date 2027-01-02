// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Optional loopback-only Streamable HTTP transport (`POST /mcp`, `GET /healthz`).

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use url::Url;

use crate::client::WordstatClient;
use crate::error::WordstatError;
use crate::mcp::server::McpServer;

const MAX_HEADER_BYTES: usize = 16_384;
const MAX_BODY_BYTES: usize = 1_048_576;
const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// Configuration options for local Streamable HTTP MCP serving.
#[derive(Debug, Clone)]
pub struct McpHttpOptions {
    /// Host address to bind (`127.0.0.1` by default).
    pub host: String,
    /// TCP port to bind (`8787` by default, or `0` for OS ephemeral port).
    pub port: u16,
    /// Explicit override allowing non-loopback bind addresses.
    pub allow_non_loopback: bool,
}

impl Default for McpHttpOptions {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_owned(),
            port: 8787,
            allow_non_loopback: false,
        }
    }
}

/// Returns `true` when `host` resolves to a standard loopback interface name or address.
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if trimmed == "127.0.0.1" || trimmed == "localhost" || trimmed == "::1" {
        return true;
    }
    trimmed.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Validates HTTP `Origin` header to prevent cross-origin browser requests from accessing local MCP.
#[must_use]
pub fn is_allowed_origin(origin: &str) -> bool {
    let Ok(parsed) = Url::parse(origin.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    parsed.host_str().is_some_and(is_loopback_host)
}

/// Starts the local Streamable HTTP MCP server using [`McpHttpOptions`].
pub async fn serve_http(
    client: Arc<WordstatClient>,
    opts: McpHttpOptions,
) -> Result<(), WordstatError> {
    if !opts.allow_non_loopback && !is_loopback_host(&opts.host) {
        return Err(WordstatError::Validation(format!(
            "Отказ привязки HTTP MCP к не-loopback адресу '{}': используйте 127.0.0.1/localhost/::1 или передайте --allow-non-loopback",
            opts.host
        )));
    }
    let bind_addr = format!("{}:{}", opts.host.trim(), opts.port);
    let listener = TcpListener::bind(&bind_addr).await?;
    if let Ok(local) = listener.local_addr() {
        eprintln!("[wordstat] MCP HTTP ready at http://{local}/mcp (health: /healthz)");
    }
    serve_on_listener(listener, client).await
}

/// Accepts and serves HTTP/1.1 MCP requests on an already-bound [`TcpListener`].
pub async fn serve_on_listener(
    listener: TcpListener,
    client: Arc<WordstatClient>,
) -> Result<(), WordstatError> {
    let server = Arc::new(Mutex::new(McpServer::new(client)));
    loop {
        let (stream, _) = listener.accept().await?;
        let srv = server.clone();
        tokio::spawn(async move {
            let _ = handle_connection(stream, srv).await;
        });
    }
}

async fn handle_connection(mut stream: TcpStream, server: Arc<Mutex<McpServer>>) -> Result<(), ()> {
    let parsed = match tokio::time::timeout(IO_TIMEOUT, read_http_request(&mut stream)).await {
        Ok(Ok(req)) => req,
        Ok(Err((status, msg))) => {
            let body = json!({ "error": msg }).to_string();
            let _ = write_response(&mut stream, status, &body, None, None).await;
            return Err(());
        }
        Err(_) => {
            let body = json!({ "error": "Request timeout" }).to_string();
            let _ = write_response(&mut stream, 408, &body, None, None).await;
            return Err(());
        }
    };

    let cors_origin = if let Some(origin) = parsed.origin.as_deref() {
        if !is_allowed_origin(origin) {
            let body = json!({ "error": "Origin forbidden (loopback only)" }).to_string();
            let _ = write_response(&mut stream, 403, &body, None, None).await;
            return Ok(());
        }
        Some(origin)
    } else {
        None
    };

    match (parsed.method.as_str(), parsed.path.as_str()) {
        ("GET", "/healthz") => {
            let body = json!({
                "status": "ok",
                "name": "yandex-wordstat-mcp",
                "version": env!("CARGO_PKG_VERSION"),
            })
            .to_string();
            let _ = write_response(&mut stream, 200, &body, cors_origin, None).await;
        }
        ("OPTIONS", "/mcp") => {
            let _ = write_response(&mut stream, 204, "", cors_origin, None).await;
        }
        ("POST", "/mcp") => {
            let trimmed = parsed.body.trim();
            if trimmed.is_empty() {
                let err_body = json!({ "error": "Empty JSON-RPC payload" }).to_string();
                let _ = write_response(&mut stream, 400, &err_body, cors_origin, None).await;
                return Ok(());
            }
            let reply = {
                let mut srv = server.lock().await;
                srv.handle_line(trimmed).await
            };
            if let Some(json_reply) = reply {
                let _ = write_response(&mut stream, 200, &json_reply, cors_origin, None).await;
            } else {
                let _ = write_response(&mut stream, 202, "", cors_origin, None).await;
            }
        }
        (_, "/mcp") => {
            let err_body =
                json!({ "error": "Method not allowed; use POST or OPTIONS" }).to_string();
            let _ = write_response(
                &mut stream,
                405,
                &err_body,
                cors_origin,
                Some("POST, OPTIONS"),
            )
            .await;
        }
        _ => {
            let err_body = json!({ "error": "Not found" }).to_string();
            let _ = write_response(&mut stream, 404, &err_body, cors_origin, None).await;
        }
    }
    Ok(())
}

struct ParsedHttpRequest {
    method: String,
    path: String,
    origin: Option<String>,
    body: String,
}

async fn read_http_request(
    stream: &mut TcpStream,
) -> Result<ParsedHttpRequest, (u16, &'static str)> {
    let mut raw = Vec::with_capacity(2048);
    let mut chunk = [0_u8; 2048];
    let (header_end, sep_len) = loop {
        if let Some(pos) = find_header_end(&raw) {
            break pos;
        }
        if raw.len() >= MAX_HEADER_BYTES {
            return Err((400, "HTTP headers exceed limit"));
        }
        let n = stream
            .read(&mut chunk)
            .await
            .map_err(|_| (400, "Read failure"))?;
        if n == 0 {
            return Err((400, "Unexpected EOF while reading headers"));
        }
        raw.extend_from_slice(&chunk[..n]);
    };

    let head_bytes = &raw[..header_end];
    let head_str = std::str::from_utf8(head_bytes).map_err(|_| (400, "Invalid UTF-8 headers"))?;
    let mut lines = head_str.lines();
    let req_line = lines.next().ok_or((400, "Missing request line"))?;
    let mut parts = req_line.split_whitespace();
    let method = parts
        .next()
        .ok_or((400, "Missing method"))?
        .to_ascii_uppercase();
    let target = parts.next().ok_or((400, "Missing request target"))?;
    let _version = parts.next().ok_or((400, "Missing HTTP version"))?;
    let path = target.split('?').next().unwrap_or(target).to_owned();

    let mut content_length: usize = 0;
    let mut origin: Option<String> = None;
    let mut has_chunked = false;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let name = k.trim();
            let val = v.trim();
            if name.eq_ignore_ascii_case("content-length") {
                content_length = val
                    .parse::<usize>()
                    .map_err(|_| (400, "Invalid Content-Length"))?;
            } else if name.eq_ignore_ascii_case("origin") {
                origin = Some(val.to_owned());
            } else if name.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                has_chunked = true;
            }
        }
    }

    if has_chunked {
        return Err((400, "Chunked Transfer-Encoding is not supported"));
    }
    if content_length > MAX_BODY_BYTES {
        return Err((413, "Request payload exceeds 1 MiB"));
    }

    let body_start = header_end + sep_len;
    let mut body_bytes = Vec::with_capacity(content_length);
    if raw.len() > body_start {
        let already = (raw.len() - body_start).min(content_length);
        body_bytes.extend_from_slice(&raw[body_start..body_start + already]);
    }
    while body_bytes.len() < content_length {
        let remaining = content_length - body_bytes.len();
        let to_read = remaining.min(chunk.len());
        let n = stream
            .read(&mut chunk[..to_read])
            .await
            .map_err(|_| (400, "Incomplete request body"))?;
        if n == 0 {
            return Err((400, "Unexpected EOF while reading body"));
        }
        body_bytes.extend_from_slice(&chunk[..n]);
    }

    let body =
        String::from_utf8(body_bytes).map_err(|_| (400, "Request body must be valid UTF-8"))?;
    Ok(ParsedHttpRequest {
        method,
        path,
        origin,
        body,
    })
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((pos, 4));
    }
    buf.windows(2).position(|w| w == b"\n\n").map(|p| (p, 2))
}

async fn write_response(
    stream: &mut TcpStream,
    status: u16,
    body: &str,
    cors_origin: Option<&str>,
    allow_header: Option<&str>,
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    };

    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        body.len()
    );
    if !body.is_empty() {
        head.push_str("Content-Type: application/json; charset=utf-8\r\n");
    }
    if let Some(allow) = allow_header {
        head.push_str("Allow: ");
        head.push_str(allow);
        head.push_str("\r\n");
    }
    if let Some(orig) = cors_origin {
        head.push_str("Access-Control-Allow-Origin: ");
        head.push_str(orig);
        head.push_str("\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nVary: Origin\r\n");
    }
    head.push_str("\r\n");

    stream.write_all(head.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body.as_bytes()).await?;
    }
    stream.flush().await?;
    let _ = stream.shutdown().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::config::Config;
    use crate::rate_limit::{SlidingWindowLimiter, SystemClock};
    use crate::store::StateStore;

    fn test_client() -> Arc<WordstatClient> {
        let cfg = Config::load_or_degraded(&HashMap::new());
        let clock = Arc::new(SystemClock);
        let store = Arc::new(StateStore::open_in_memory(clock.clone()).expect("mem"));
        let limiter = Arc::new(SlidingWindowLimiter::new(10, 100, clock.clone()));
        Arc::new(WordstatClient::with_parts(cfg, store, limiter, clock).expect("client"))
    }

    async fn send_raw(addr: std::net::SocketAddr, req: &str) -> String {
        let mut s = TcpStream::connect(addr).await.expect("connect");
        s.write_all(req.as_bytes()).await.expect("write");
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.expect("read");
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn validates_loopback_origins_and_serves_http_mcp_routes() {
        let def_opts = McpHttpOptions::default();
        assert_eq!(def_opts.host, "127.0.0.1");
        assert_eq!(def_opts.port, 8787);
        assert!(!def_opts.allow_non_loopback);

        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("[::1]"));
        assert!(!is_loopback_host("0.0.0.0"));

        assert!(is_allowed_origin("http://localhost:3000"));
        assert!(is_allowed_origin("http://127.0.0.1"));
        assert!(is_allowed_origin("https://[::1]:8443"));
        assert!(!is_allowed_origin("ftp://localhost"));
        assert!(!is_allowed_origin("https://evil.example"));
        assert!(!is_allowed_origin("http://localhost.evil.com"));
        assert!(!is_allowed_origin("not-a-url"));

        let err = serve_http(
            test_client(),
            McpHttpOptions {
                host: "0.0.0.0".into(),
                port: 0,
                allow_non_loopback: false,
            },
        )
        .await
        .expect_err("must refuse non-loopback");
        assert!(err.to_string().contains("loopback"));

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let client = test_client();
        let task = tokio::spawn(async move {
            let _ = serve_on_listener(listener, client).await;
        });

        let health = send_raw(
            addr,
            "GET /healthz HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(health.starts_with("HTTP/1.1 200 OK"));
        assert!(health.contains("yandex-wordstat-mcp"));

        let opt = send_raw(
            addr,
            "OPTIONS /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://localhost:5173\r\n\r\n",
        )
        .await;
        assert!(opt.starts_with("HTTP/1.1 204 No Content"));
        assert!(opt.contains("Access-Control-Allow-Origin: http://localhost:5173"));

        let forbidden = send_raw(
            addr,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.com\r\nContent-Length: 2\r\n\r\n{}",
        )
        .await;
        assert!(forbidden.starts_with("HTTP/1.1 403 Forbidden"));

        let init_body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}"#;
        let init_req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            init_body.len(),
            init_body
        );
        let init_resp = send_raw(addr, &init_req).await;
        assert!(init_resp.starts_with("HTTP/1.1 200 OK"));
        assert!(init_resp.contains("Yandex Wordstat MCP"));

        let notif_body = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        let notif_req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n{}",
            notif_body.len(),
            notif_body
        );
        let notif_resp = send_raw(addr, &notif_req).await;
        assert!(notif_resp.starts_with("HTTP/1.1 202 Accepted"));

        let empty_post = send_raw(
            addr,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n",
        )
        .await;
        assert!(empty_post.starts_with("HTTP/1.1 400 Bad Request"));

        let bad_cl = send_raw(
            addr,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: nope\r\n\r\n",
        )
        .await;
        assert!(bad_cl.starts_with("HTTP/1.1 400 Bad Request"));

        let chunked = send_raw(
            addr,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        )
        .await;
        assert!(chunked.starts_with("HTTP/1.1 400 Bad Request"));

        let method_err = send_raw(addr, "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(method_err.starts_with("HTTP/1.1 405 Method Not Allowed"));

        let not_found = send_raw(addr, "GET /unknown HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await;
        assert!(not_found.starts_with("HTTP/1.1 404 Not Found"));

        let too_large = send_raw(
            addr,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 99999999\r\n\r\n",
        )
        .await;
        assert!(too_large.starts_with("HTTP/1.1 413 Payload Too Large"));

        // Truncated header & truncated body EOF handling
        let mut s1 = TcpStream::connect(addr).await.expect("c1");
        s1.write_all(b"GET /healthz HTTP/1.1\r\n")
            .await
            .expect("w1");
        s1.shutdown().await.expect("sd1");

        let mut s2 = TcpStream::connect(addr).await.expect("c2");
        s2.write_all(b"POST /mcp HTTP/1.1\r\nContent-Length: 100\r\n\r\nabc")
            .await
            .expect("w2");
        s2.shutdown().await.expect("sd2");

        // Split header + body write exercises the streaming body read loop
        let split_body = r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#;
        let split_head = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
            split_body.len()
        );
        let mut s3 = TcpStream::connect(addr).await.expect("c3");
        s3.write_all(split_head.as_bytes()).await.expect("w3h");
        s3.flush().await.expect("f3");
        tokio::time::sleep(Duration::from_millis(10)).await;
        s3.write_all(split_body.as_bytes()).await.expect("w3b");
        s3.flush().await.expect("f3b");
        let mut split_resp = Vec::new();
        s3.read_to_end(&mut split_resp).await.expect("r3");
        assert!(String::from_utf8_lossy(&split_resp).starts_with("HTTP/1.1 200 OK"));

        // Oversized header (>= 16 KiB without \r\n\r\n) returns 400 Bad Request
        let prefix = "POST /mcp HTTP/1.1\r\nX-Pad: ";
        let huge = format!("{prefix}{}", "a".repeat(MAX_HEADER_BYTES - prefix.len()));
        assert_eq!(huge.len(), MAX_HEADER_BYTES);
        let mut s4 = TcpStream::connect(addr).await.expect("c4");
        s4.write_all(huge.as_bytes()).await.expect("w4");
        s4.flush().await.expect("f4");
        let mut huge_resp = Vec::new();
        s4.read_to_end(&mut huge_resp).await.expect("r4");
        let huge_text = String::from_utf8_lossy(&huge_resp);
        assert!(
            huge_text.starts_with("HTTP/1.1 400 Bad Request"),
            "expected 400 Bad Request, got: {huge_text:?}"
        );

        let srv_task = tokio::spawn(serve_http(
            test_client(),
            McpHttpOptions {
                host: "127.0.0.1".into(),
                port: 0,
                allow_non_loopback: false,
            },
        ));
        tokio::time::sleep(Duration::from_millis(30)).await;
        srv_task.abort();

        task.abort();
    }
}
