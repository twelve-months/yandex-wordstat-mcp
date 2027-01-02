// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Structured error types and exit-code mapping for Wordstat CLI and MCP.

use std::fmt::Write as _;

use thiserror::Error;

/// Machine-readable reason codes for configuration errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigReason {
    /// API key or IAM token contains bytes invalid in HTTP headers.
    InvalidApiKey,
    /// Configured API base URL is invalid.
    InvalidUrl,
    /// Budget limit configuration is invalid or inconsistent.
    InvalidBudget,
    /// Numeric or boolean environment variable could not be parsed.
    InvalidEnvValue,
}

impl ConfigReason {
    /// Returns a stable snake_case identifier for diagnostics.
    #[must_use]
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::InvalidApiKey => "invalid_api_key",
            Self::InvalidUrl => "invalid_url",
            Self::InvalidBudget => "invalid_budget",
            Self::InvalidEnvValue => "invalid_env_value",
        }
    }
}

/// Time window for spending caps in the budget ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetPeriod {
    /// Rolling 1-hour window.
    Hour,
    /// Rolling 24-hour window.
    Day,
}

impl BudgetPeriod {
    /// Returns human-readable Russian period label.
    #[must_use]
    pub const fn label_ru(self) -> &'static str {
        match self {
            Self::Hour => "часовой",
            Self::Day => "суточный",
        }
    }
}

/// Unified domain error across HTTP client, SQLite store, CLI, and MCP server.
#[derive(Debug, Error)]
pub enum WordstatError {
    /// Malformed configuration (env vars, URL, budget, key bytes).
    #[error("{message}")]
    Config {
        /// Machine-readable category.
        reason: ConfigReason,
        /// Actionable explanation without leaking secrets.
        message: String,
    },

    /// Missing authentication credentials or folder ID.
    #[error("{0}")]
    Credentials(String),

    /// Invalid user/tool input (phrase syntax, date alignment, region IDs, paths).
    #[error("{0}")]
    Validation(String),

    /// Local hourly rate limiter triggered (avoids sleeping for minutes).
    #[error("{message}")]
    RateLimit {
        /// Explanation with suggested wait time.
        message: String,
        /// Seconds until next slot opens.
        retry_after_secs: u64,
    },

    /// Local budget cap exceeded before dispatching a paid API call.
    #[error(
        "Превышен {} лимит расходов Wordstat: потрачено {:.2} ₽, лимит {:.2} ₽",
        period.label_ru(),
        *spent_kopecks as f64 / 100.0,
        *limit_kopecks as f64 / 100.0
    )]
    BudgetExceeded {
        /// Exceeded rolling window.
        period: BudgetPeriod,
        /// Already committed spend in kopecks.
        spent_kopecks: i64,
        /// Configured cap in kopecks.
        limit_kopecks: i64,
    },

    /// Non-2xx response returned by Yandex Cloud Search API.
    #[error("{}", format_http_error(*status, *api_code, request_id.as_deref(), message))]
    Http {
        /// HTTP status code.
        status: u16,
        /// Optional gRPC/Search API status code from JSON body.
        api_code: Option<i64>,
        /// Optional Yandex Cloud request ID header/field.
        request_id: Option<String>,
        /// Truncated error message.
        message: String,
    },

    /// Network, TLS, or JSON decode failure.
    #[error("Сетевая ошибка или ошибка ответа API: {0}")]
    Transport(String),

    /// Request exceeded configured timeout.
    #[error("Запрос превысил таймаут {0} мс")]
    Timeout(u64),

    /// SQLite cache or budget ledger failure.
    #[error("Ошибка локального хранилища SQLite: {0}")]
    Storage(String),

    /// Local filesystem or stdio I/O failure.
    #[error("Ошибка ввода-вывода: {0}")]
    Io(#[from] std::io::Error),
}

fn format_http_error(
    status: u16,
    api_code: Option<i64>,
    request_id: Option<&str>,
    message: &str,
) -> String {
    let mut out = format!("HTTP {status}");
    if let Some(code) = api_code {
        let _ = write!(out, " [{code}]");
    }
    if let Some(rid) = request_id
        && !rid.is_empty()
    {
        let _ = write!(out, " (requestId={rid})");
    }
    if !message.is_empty() {
        out.push_str(": ");
        out.push_str(message);
    }
    out
}

impl WordstatError {
    /// Returns whether an HTTP status code represents a transient error.
    #[must_use]
    pub const fn is_retryable_status(status: u16) -> bool {
        status == 429 || (status >= 500 && status <= 599)
    }

    /// Stable machine-readable error kind.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Config { .. } => "config_error",
            Self::Credentials(_) => "credentials_error",
            Self::Validation(_) => "validation_error",
            Self::RateLimit { .. } => "rate_limit_error",
            Self::BudgetExceeded { .. } => "budget_exceeded",
            Self::Http { .. } => "api_error",
            Self::Transport(_) => "transport_error",
            Self::Timeout(_) => "timeout_error",
            Self::Storage(_) => "storage_error",
            Self::Io(_) => "io_error",
        }
    }

    /// Returns associated HTTP status when applicable.
    #[must_use]
    pub const fn http_status(&self) -> Option<u16> {
        match self {
            Self::Http { status, .. } => Some(*status),
            Self::Validation(_) => Some(400),
            Self::Credentials(_) => Some(401),
            Self::RateLimit { .. } | Self::BudgetExceeded { .. } => Some(429),
            Self::Timeout(_) => Some(504),
            Self::Config { .. } | Self::Transport(_) | Self::Storage(_) | Self::Io(_) => None,
        }
    }

    /// CLI process exit code mapped cleanly by error category.
    #[must_use]
    pub const fn exit_code(&self) -> i32 {
        match self {
            Self::Validation(_) => 2,
            Self::Config { .. } | Self::Credentials(_) => 3,
            Self::RateLimit { .. } | Self::BudgetExceeded { .. } => 4,
            Self::Http { .. }
            | Self::Transport(_)
            | Self::Timeout(_)
            | Self::Storage(_)
            | Self::Io(_) => 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_reason_codes_and_budget_labels() {
        assert_eq!(ConfigReason::InvalidApiKey.as_code(), "invalid_api_key");
        assert_eq!(ConfigReason::InvalidUrl.as_code(), "invalid_url");
        assert_eq!(ConfigReason::InvalidBudget.as_code(), "invalid_budget");
        assert_eq!(ConfigReason::InvalidEnvValue.as_code(), "invalid_env_value");
        assert_eq!(BudgetPeriod::Hour.label_ru(), "часовой");
        assert_eq!(BudgetPeriod::Day.label_ru(), "суточный");
    }

    #[test]
    fn error_variants_metadata_and_exit_codes() {
        let cfg = WordstatError::Config {
            reason: ConfigReason::InvalidApiKey,
            message: "bad".into(),
        };
        assert_eq!(cfg.kind(), "config_error");
        assert_eq!(cfg.exit_code(), 3);
        assert_eq!(cfg.http_status(), None);

        let cred = WordstatError::Credentials("missing".into());
        assert_eq!(cred.kind(), "credentials_error");
        assert_eq!(cred.exit_code(), 3);
        assert_eq!(cred.http_status(), Some(401));

        let val = WordstatError::Validation("bad phrase".into());
        assert_eq!(val.kind(), "validation_error");
        assert_eq!(val.exit_code(), 2);
        assert_eq!(val.http_status(), Some(400));

        let rl = WordstatError::RateLimit {
            message: "wait".into(),
            retry_after_secs: 12,
        };
        assert_eq!(rl.kind(), "rate_limit_error");
        assert_eq!(rl.exit_code(), 4);
        assert_eq!(rl.http_status(), Some(429));

        let b = WordstatError::BudgetExceeded {
            period: BudgetPeriod::Hour,
            spent_kopecks: 150,
            limit_kopecks: 100,
        };
        assert!(b.to_string().contains("1.50 ₽"));
        assert!(b.to_string().contains("1.00 ₽"));
        assert_eq!(b.kind(), "budget_exceeded");
        assert_eq!(b.exit_code(), 4);

        let h = WordstatError::Http {
            status: 403,
            api_code: Some(7),
            request_id: Some("req-1".into()),
            message: "denied".into(),
        };
        assert_eq!(h.to_string(), "HTTP 403 [7] (requestId=req-1): denied");
        assert_eq!(h.kind(), "api_error");
        assert_eq!(h.exit_code(), 5);
        assert_eq!(h.http_status(), Some(403));

        let t = WordstatError::Transport("conn reset".into());
        assert_eq!(t.kind(), "transport_error");
        assert_eq!(t.exit_code(), 5);

        let to = WordstatError::Timeout(30000);
        assert_eq!(to.kind(), "timeout_error");
        assert_eq!(to.http_status(), Some(504));

        let st = WordstatError::Storage("locked".into());
        assert_eq!(st.kind(), "storage_error");
        assert_eq!(st.exit_code(), 5);

        let io = WordstatError::Io(std::io::Error::other("disk"));
        assert_eq!(io.kind(), "io_error");
        assert_eq!(io.exit_code(), 5);

        assert!(WordstatError::is_retryable_status(429));
        assert!(WordstatError::is_retryable_status(500));
        assert!(WordstatError::is_retryable_status(503));
        assert!(!WordstatError::is_retryable_status(400));
        assert!(!WordstatError::is_retryable_status(403));
    }
}
