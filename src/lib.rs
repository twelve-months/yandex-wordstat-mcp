// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
//! Fast native CLI and MCP server for Yandex Wordstat via Yandex Cloud Search API v2.

pub mod analytics;
pub mod cli;
pub mod client;
pub mod config;
pub mod dates;
pub mod error;
pub mod format;
pub mod mcp;
pub mod operators;
pub mod rate_limit;
pub mod regions;
pub mod report;
pub mod store;
pub mod types;
