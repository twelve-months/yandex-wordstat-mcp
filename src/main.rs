#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
//! Entrypoint for the `wordstat` CLI and MCP binary.

#[tokio::main]
async fn main() {
    let code = yandex_wordstat_mcp::cli::run_cli().await;
    std::process::exit(code);
}
