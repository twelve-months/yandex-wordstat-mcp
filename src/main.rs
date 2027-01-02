// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
//! Entrypoint for the `wordstat` CLI and MCP binary.

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let code = Box::pin(yandex_wordstat_mcp::cli::run_cli()).await;
    std::process::exit(code);
}
