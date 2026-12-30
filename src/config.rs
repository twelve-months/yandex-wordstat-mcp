// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Configuration parsing, credential validation, and secret redaction.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

use serde_json::json;
use url::Url;

use crate::error::{ConfigReason, WordstatError};

/// Default Yandex Cloud Search API host.
pub const DEFAULT_API_BASE: &str = "https://searchapi.api.cloud.yandex.net";

const API_KEY_VARS: &[&str] = &[
    "WORDSTAT_API_KEY",
    "YC_SEARCH_API_KEY",
    "YANDEX_WORDSTAT_API_KEY",
    "YANDEX_SEARCH_API_KEY",
];

const IAM_TOKEN_VARS: &[&str] = &["WORDSTAT_IAM_TOKEN", "YC_IAM_TOKEN", "YANDEX_IAM_TOKEN"];

const FOLDER_ID_VARS: &[&str] = &[
    "WORDSTAT_FOLDER_ID",
    "YC_FOLDER_ID",
    "YANDEX_WORDSTAT_FOLDER_ID",
    "YANDEX_CLOUD_FOLDER_ID",
    "YANDEX_FOLDER_ID",
];

/// Authentication method supported by Yandex Cloud Search API v2.
#[derive(Clone, PartialEq, Eq)]
pub enum AuthKind {
    /// Service-account API key (`Authorization: Api-Key <key>`).
    ApiKey(String),
    /// Short-lived IAM token (`Authorization: Bearer <token>`).
    IamToken(String),
}

impl fmt::Debug for AuthKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ApiKey(_) => f.write_str("AuthKind::ApiKey([REDACTED])"),
            Self::IamToken(_) => f.write_str("AuthKind::IamToken([REDACTED])"),
        }
    }
}

impl AuthKind {
    /// Formats the HTTP `Authorization` header value.
    #[must_use]
    pub fn authorization_header(&self) -> String {
        match self {
            Self::ApiKey(k) => format!("Api-Key {}", k.trim_end_matches([' ', '\t', '\r', '\n'])),
            Self::IamToken(t) => format!("Bearer {}", t.trim_end_matches([' ', '\t', '\r', '\n'])),
        }
    }

    /// Returns a non-secret label for diagnostics.
    #[must_use]
    pub const fn mode_name(&self) -> &'static str {
        match self {
            Self::ApiKey(_) => "api_key",
            Self::IamToken(_) => "iam",
        }
    }
}

/// Rolling hourly and daily spend caps stored in integer kopecks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetConfig {
    /// Maximum allowed spend per rolling 60 minutes, in kopecks.
    pub max_kopecks_per_hour: i64,
    /// Maximum allowed spend per rolling 24 hours, in kopecks.
    pub max_kopecks_per_day: i64,
}

/// Runtime configuration for the Wordstat client, CLI, and MCP server.
#[derive(Clone)]
pub struct Config {
    /// Configured API key or IAM token.
    pub auth: Option<AuthKind>,
    /// Yandex Cloud folder ID injected into every Wordstat request body.
    pub folder_id: Option<String>,
    /// Base URL for Yandex Cloud Search API v2.
    pub api_base: Url,
    /// Value of `Accept-Language` header.
    pub lang: String,
    /// HTTP timeout per request attempt in milliseconds.
    pub timeout_ms: u64,
    /// Retry attempts for free endpoints and HTTP 429 responses.
    pub max_retries: u32,
    /// Whether to automatically retry 5xx/transport failures on billed endpoints.
    pub retry_billed: bool,
    /// Local rate limit: max requests per second.
    pub rps: u32,
    /// Local rate limit: max requests per rolling hour.
    pub rph: u32,
    /// Max concurrent upstream requests during batch calls.
    pub max_concurrency: usize,
    /// Enables persistent SQLite response caching.
    pub cache_enabled: bool,
    /// TTL in seconds for cached paid report responses.
    pub cache_ttl_sec: u64,
    /// TTL in seconds for cached region tree responses.
    pub regions_ttl_sec: u64,
    /// Path to the persistent SQLite cache & budget ledger database.
    pub db_path: PathBuf,
    /// Optional local spend ceiling.
    pub budget: Option<BudgetConfig>,
    /// Recorded configuration defect when running in degraded MCP startup mode.
    pub config_problem: Option<(ConfigReason, String)>,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("auth", &self.auth)
            .field("folder_id", &self.folder_id.as_deref().map(mask_folder_id))
            .field("api_base", &self.api_base.as_str())
            .field("lang", &self.lang)
            .field("timeout_ms", &self.timeout_ms)
            .field("max_retries", &self.max_retries)
            .field("retry_billed", &self.retry_billed)
            .field("rps", &self.rps)
            .field("rph", &self.rph)
            .field("max_concurrency", &self.max_concurrency)
            .field("cache_enabled", &self.cache_enabled)
            .field("cache_ttl_sec", &self.cache_ttl_sec)
            .field("regions_ttl_sec", &self.regions_ttl_sec)
            .field("db_path", &self.db_path)
            .field("budget", &self.budget)
            .field("config_problem", &self.config_problem)
            .finish()
    }
}

fn mask_folder_id(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    if chars.len() <= 6 {
        return "***".to_owned();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars.iter().skip(chars.len() - 3).collect();
    format!("{prefix}...{suffix}")
}

/// Returns the 1-based character position of the first character that cannot be
/// transmitted inside an HTTP `Authorization` header (non-Latin-1 or control char
/// other than horizontal tab, after trimming trailing ASCII whitespace).
#[must_use]
pub fn unsendable_key_position(value: &str) -> Option<usize> {
    let trimmed = value.trim_end_matches([' ', '\t', '\r', '\n']);
    for (idx, ch) in trimmed.chars().enumerate() {
        let code = ch as u32;
        if code > 0xff || (code < 0x20 && code != 0x09) || code == 0x7f {
            return Some(idx + 1);
        }
    }
    None
}

/// Parses a positive decimal RUB string with at most two fractional digits into kopecks.
pub fn parse_rub_to_kopecks(var_name: &str, raw: &str) -> Result<i64, WordstatError> {
    let trimmed = raw.trim();
    let Some((whole_str, frac_str)) = split_decimal(trimmed) else {
        return Err(WordstatError::Config {
            reason: ConfigReason::InvalidBudget,
            message: format!(
                "{var_name}: ожидается положительное число в рублях (не более 2 знаков после точки)"
            ),
        });
    };

    if whole_str.is_empty()
        || !whole_str.bytes().all(|b| b.is_ascii_digit())
        || frac_str.len() > 2
        || !frac_str.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(WordstatError::Config {
            reason: ConfigReason::InvalidBudget,
            message: format!(
                "{var_name}: ожидается положительное число в рублях (не более 2 знаков после точки)"
            ),
        });
    }

    let whole: i64 = whole_str.parse().map_err(|_| WordstatError::Config {
        reason: ConfigReason::InvalidBudget,
        message: format!("{var_name}: значение превышает допустимый диапазон"),
    })?;

    let frac: i64 = match frac_str.len() {
        0 => 0,
        1 => {
            frac_str.parse::<i64>().map_err(|_| WordstatError::Config {
                reason: ConfigReason::InvalidBudget,
                message: format!("{var_name}: некорректная дробная часть"),
            })? * 10
        }
        _ => frac_str.parse::<i64>().map_err(|_| WordstatError::Config {
            reason: ConfigReason::InvalidBudget,
            message: format!("{var_name}: некорректная дробная часть"),
        })?,
    };

    let total = whole
        .checked_mul(100)
        .and_then(|v| v.checked_add(frac))
        .ok_or_else(|| WordstatError::Config {
            reason: ConfigReason::InvalidBudget,
            message: format!("{var_name}: переполнение при пересчёте в копейки"),
        })?;

    if total <= 0 {
        return Err(WordstatError::Config {
            reason: ConfigReason::InvalidBudget,
            message: format!("{var_name}: бюджет должен быть больше нуля"),
        });
    }
    Ok(total)
}

fn split_decimal(s: &str) -> Option<(&str, &str)> {
    match s.split_once('.') {
        Some((w, f)) if !f.is_empty() && !f.contains('.') => Some((w, f)),
        Some(_) => None,
        None => Some((s, "")),
    }
}

fn first_non_empty(env: &HashMap<String, String>, keys: &[&str]) -> Option<(String, String)> {
    for &key in keys {
        if let Some(val) = env.get(key) {
            let clean = val.trim_end_matches([' ', '\t', '\r', '\n']);
            if !clean.trim().is_empty() {
                return Some((key.to_owned(), clean.to_owned()));
            }
        }
    }
    None
}

fn parse_bool_env(
    env: &HashMap<String, String>,
    key: &str,
    default: bool,
) -> Result<bool, WordstatError> {
    let Some(raw) = env.get(key).map(|v| v.trim()).filter(|v| !v.is_empty()) else {
        return Ok(default);
    };
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "y" | "on" => Ok(true),
        "0" | "false" | "no" | "n" | "off" => Ok(false),
        _ => Err(WordstatError::Config {
            reason: ConfigReason::InvalidEnvValue,
            message: format!("{key}: ожидается логическое значение (true/false/1/0)"),
        }),
    }
}

fn parse_u64_env(
    env: &HashMap<String, String>,
    key: &str,
    default: u64,
    min: u64,
) -> Result<u64, WordstatError> {
    let Some(raw) = env.get(key).map(|v| v.trim()).filter(|v| !v.is_empty()) else {
        return Ok(default);
    };
    let parsed: u64 = raw.parse().map_err(|_| WordstatError::Config {
        reason: ConfigReason::InvalidEnvValue,
        message: format!("{key}: ожидается целое неотрицательное число"),
    })?;
    if parsed < min {
        return Err(WordstatError::Config {
            reason: ConfigReason::InvalidEnvValue,
            message: format!("{key}: значение должно быть >= {min}"),
        });
    }
    Ok(parsed)
}

/// Default SQLite database path under the OS cache directory.
#[must_use]
pub fn default_db_path() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("yandex-wordstat-mcp")
        .join("state.sqlite")
}

impl Default for Config {
    fn default() -> Self {
        Self {
            auth: None,
            folder_id: None,
            api_base: Url::parse(DEFAULT_API_BASE)
                .unwrap_or_else(|_| unreachable!("constant DEFAULT_API_BASE is valid URL")),
            lang: "ru".to_owned(),
            timeout_ms: 30_000,
            max_retries: 3,
            retry_billed: false,
            rps: 10,
            rph: 100,
            max_concurrency: 4,
            cache_enabled: true,
            cache_ttl_sec: 86_400,
            regions_ttl_sec: 604_800,
            db_path: default_db_path(),
            budget: None,
            config_problem: None,
        }
    }
}

impl Config {
    /// Builds configuration from the current process environment.
    pub fn from_env() -> Result<Self, WordstatError> {
        let map: HashMap<String, String> = std::env::vars().collect();
        Self::from_env_map(&map)
    }

    /// Builds configuration from an env map, preserving defects in `config_problem`
    /// instead of failing startup so an MCP server can still complete `initialize`.
    #[must_use]
    pub fn load_or_degraded(env: &HashMap<String, String>) -> Self {
        match Self::from_env_map(env) {
            Ok(cfg) => cfg,
            Err(WordstatError::Config { reason, message }) => {
                let mut cfg = Self::default();
                if let Some(db) = env.get("WORDSTAT_DB_PATH").filter(|s| !s.trim().is_empty()) {
                    cfg.db_path = PathBuf::from(db.trim());
                }
                cfg.config_problem = Some((reason, message));
                cfg
            }
            Err(other) => Self {
                config_problem: Some((ConfigReason::InvalidEnvValue, other.to_string())),
                ..Self::default()
            },
        }
    }

    /// Builds degraded-safe configuration from the current process environment.
    #[must_use]
    pub fn load_or_degraded_from_env() -> Self {
        let map: HashMap<String, String> = std::env::vars().collect();
        Self::load_or_degraded(&map)
    }

    /// Parses configuration strictly from an explicit key-value map.
    pub fn from_env_map(env: &HashMap<String, String>) -> Result<Self, WordstatError> {
        let api_key = first_non_empty(env, API_KEY_VARS);
        let iam_token = first_non_empty(env, IAM_TOKEN_VARS);

        let auth_mode = env
            .get("WORDSTAT_AUTH_MODE")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let auth_entry: Option<(String, AuthKind)> = match auth_mode.as_deref() {
            Some("api_key") => api_key.map(|(k, v)| (k, AuthKind::ApiKey(v))),
            Some("iam") => iam_token.map(|(k, v)| (k, AuthKind::IamToken(v))),
            Some(other) => {
                return Err(WordstatError::Config {
                    reason: ConfigReason::InvalidEnvValue,
                    message: format!(
                        "WORDSTAT_AUTH_MODE: неподдерживаемое значение '{other}' (ожидается api_key или iam)"
                    ),
                });
            }
            None => {
                if let Some((k, v)) = api_key {
                    Some((k, AuthKind::ApiKey(v)))
                } else {
                    iam_token.map(|(k, v)| (k, AuthKind::IamToken(v)))
                }
            }
        };

        let auth = if let Some((var_name, kind)) = auth_entry {
            let raw_val = match &kind {
                AuthKind::ApiKey(s) | AuthKind::IamToken(s) => s,
            };
            if let Some(pos) = unsendable_key_position(raw_val) {
                return Err(WordstatError::Config {
                    reason: ConfigReason::InvalidApiKey,
                    message: format!(
                        "{var_name}: символ на позиции {pos} нельзя передать в HTTP-заголовке Authorization \
                         (не Latin-1 или управляющий символ). Похоже, вставлена заглушка или лишний перенос строки — \
                         исправьте ключ в конфигурации и перезапустите процесс."
                    ),
                });
            }
            Some(kind)
        } else {
            None
        };

        let folder_id = first_non_empty(env, FOLDER_ID_VARS).map(|(_, v)| v.trim().to_owned());

        let raw_base = env
            .get("WORDSTAT_API_BASE")
            .or_else(|| env.get("WORDSTAT_BASE_URL"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_API_BASE);
        let api_base = Url::parse(raw_base).map_err(|err| WordstatError::Config {
            reason: ConfigReason::InvalidUrl,
            message: format!("WORDSTAT_API_BASE: некорректный URL ({err})"),
        })?;
        if !matches!(api_base.scheme(), "http" | "https") || api_base.host_str().is_none() {
            return Err(WordstatError::Config {
                reason: ConfigReason::InvalidUrl,
                message: "WORDSTAT_API_BASE: требуется абсолютный HTTP/HTTPS URL с хостом"
                    .to_owned(),
            });
        }

        let lang = env
            .get("WORDSTAT_LANG")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("ru")
            .to_owned();

        let timeout_ms = parse_u64_env(env, "WORDSTAT_TIMEOUT_MS", 30_000, 100)?;
        let max_retries = u32::try_from(parse_u64_env(env, "WORDSTAT_MAX_RETRIES", 3, 0)?)
            .map_err(|_| WordstatError::Config {
                reason: ConfigReason::InvalidEnvValue,
                message: "WORDSTAT_MAX_RETRIES: слишком большое значение".to_owned(),
            })?;
        let retry_billed = parse_bool_env(env, "WORDSTAT_RETRY_BILLED", false)?;
        let rps = u32::try_from(parse_u64_env(env, "WORDSTAT_RPS", 10, 1)?).map_err(|_| {
            WordstatError::Config {
                reason: ConfigReason::InvalidEnvValue,
                message: "WORDSTAT_RPS: слишком большое значение".to_owned(),
            }
        })?;
        let rph = u32::try_from(parse_u64_env(env, "WORDSTAT_RPH", 100, 1)?).map_err(|_| {
            WordstatError::Config {
                reason: ConfigReason::InvalidEnvValue,
                message: "WORDSTAT_RPH: слишком большое значение".to_owned(),
            }
        })?;
        let max_concurrency =
            usize::try_from(parse_u64_env(env, "WORDSTAT_MAX_CONCURRENCY", 4, 1)?).map_err(
                |_| WordstatError::Config {
                    reason: ConfigReason::InvalidEnvValue,
                    message: "WORDSTAT_MAX_CONCURRENCY: слишком большое значение".to_owned(),
                },
            )?;
        let cache_enabled = parse_bool_env(env, "WORDSTAT_CACHE_ENABLED", true)?;
        let cache_ttl_sec = parse_u64_env(env, "WORDSTAT_CACHE_TTL_SEC", 86_400, 0)?;
        let regions_ttl_sec = parse_u64_env(env, "WORDSTAT_REGIONS_TTL_SEC", 604_800, 0)?;

        let db_path = env
            .get("WORDSTAT_DB_PATH")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(default_db_path);

        let hourly_raw = env
            .get("WORDSTAT_MAX_COST_RUB_PER_HOUR")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let daily_raw = env
            .get("WORDSTAT_MAX_COST_RUB_PER_DAY")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());

        let budget = match (hourly_raw, daily_raw) {
            (None, None) => None,
            (Some(_), None) | (None, Some(_)) => {
                return Err(WordstatError::Config {
                    reason: ConfigReason::InvalidBudget,
                    message: "Задайте оба лимита: WORDSTAT_MAX_COST_RUB_PER_HOUR и WORDSTAT_MAX_COST_RUB_PER_DAY".to_owned(),
                });
            }
            (Some(h), Some(d)) => {
                let max_kopecks_per_hour =
                    parse_rub_to_kopecks("WORDSTAT_MAX_COST_RUB_PER_HOUR", h)?;
                let max_kopecks_per_day = parse_rub_to_kopecks("WORDSTAT_MAX_COST_RUB_PER_DAY", d)?;
                if max_kopecks_per_day < max_kopecks_per_hour {
                    return Err(WordstatError::Config {
                        reason: ConfigReason::InvalidBudget,
                        message:
                            "WORDSTAT_MAX_COST_RUB_PER_DAY не должен быть меньше часового лимита"
                                .to_owned(),
                    });
                }
                Some(BudgetConfig {
                    max_kopecks_per_hour,
                    max_kopecks_per_day,
                })
            }
        };

        Ok(Self {
            auth,
            folder_id,
            api_base,
            lang,
            timeout_ms,
            max_retries,
            retry_billed,
            rps,
            rph,
            max_concurrency,
            cache_enabled,
            cache_ttl_sec,
            regions_ttl_sec,
            db_path,
            budget,
            config_problem: None,
        })
    }

    /// Checks whether valid credentials and folder ID are configured before making an API request.
    pub fn validate_credentials(&self) -> Result<(&AuthKind, &str), WordstatError> {
        if let Some((reason, msg)) = &self.config_problem {
            return Err(WordstatError::Config {
                reason: *reason,
                message: msg.clone(),
            });
        }
        match (&self.auth, &self.folder_id) {
            (Some(auth), Some(folder_id)) => Ok((auth, folder_id.as_str())),
            (None, None) => Err(WordstatError::Credentials(
                "Требуются WORDSTAT_API_KEY (или YC_SEARCH_API_KEY / WORDSTAT_IAM_TOKEN) и WORDSTAT_FOLDER_ID (или YC_FOLDER_ID). Это ошибка конфигурации — задайте переменные окружения и перезапустите процесс.".to_owned(),
            )),
            (None, Some(_)) => Err(WordstatError::Credentials(
                "Требуется WORDSTAT_API_KEY (или YC_SEARCH_API_KEY / WORDSTAT_IAM_TOKEN). Задайте переменную окружения и перезапустите процесс.".to_owned(),
            )),
            (Some(_), None) => Err(WordstatError::Credentials(
                "Требуется WORDSTAT_FOLDER_ID (или YC_FOLDER_ID). Задайте переменную окружения и перезапустите процесс.".to_owned(),
            )),
        }
    }

    /// Returns whether credentials are configured without a config problem.
    #[must_use]
    pub const fn is_configured(&self) -> bool {
        self.config_problem.is_none() && self.auth.is_some() && self.folder_id.is_some()
    }

    /// Returns redacted runtime status JSON safe for diagnostics and MCP tools.
    #[must_use]
    pub fn redacted_status(&self) -> serde_json::Value {
        json!({
            "configured": self.is_configured(),
            "authMode": self.auth.as_ref().map(AuthKind::mode_name),
            "folderId": self.folder_id.as_deref().map(mask_folder_id),
            "apiBase": self.api_base.as_str(),
            "lang": self.lang,
            "timeoutMs": self.timeout_ms,
            "maxRetries": self.max_retries,
            "retryBilled": self.retry_billed,
            "rateLimit": { "rps": self.rps, "rph": self.rph },
            "maxConcurrency": self.max_concurrency,
            "cacheEnabled": self.cache_enabled,
            "cacheTtlSec": self.cache_ttl_sec,
            "regionsTtlSec": self.regions_ttl_sec,
            "dbPath": self.db_path.display().to_string(),
            "budget": self.budget.map(|b| json!({
                "maxRubPerHour": b.max_kopecks_per_hour as f64 / 100.0,
                "maxRubPerDay": b.max_kopecks_per_day as f64 / 100.0,
            })),
            "configProblem": self.config_problem.as_ref().map(|(r, m)| json!({
                "reason": r.as_code(),
                "message": m,
            })),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn unsendable_key_position_handles_trailing_whitespace_and_bad_bytes() {
        assert_eq!(unsendable_key_position("AQVN1234_valid\n\r "), None);
        assert_eq!(unsendable_key_position("abc\tdef"), None);
        assert_eq!(unsendable_key_position("abcЯdef"), Some(4));
        assert_eq!(unsendable_key_position("\nabc"), Some(1));
        assert_eq!(unsendable_key_position("ab\x7fcd"), Some(3));
        assert_eq!(unsendable_key_position("ab\x01cd"), Some(3));
    }

    #[test]
    fn parses_rub_to_kopecks_strictly() {
        assert_eq!(parse_rub_to_kopecks("X", "1").expect("1"), 100);
        assert_eq!(parse_rub_to_kopecks("X", "0.5").expect("0.5"), 50);
        assert_eq!(parse_rub_to_kopecks("X", "12.34").expect("12.34"), 1234);
        assert!(parse_rub_to_kopecks("X", "0").is_err());
        assert!(parse_rub_to_kopecks("X", "-1").is_err());
        assert!(parse_rub_to_kopecks("X", "1.234").is_err());
        assert!(parse_rub_to_kopecks("X", "1.").is_err());
        assert!(parse_rub_to_kopecks("X", "abc").is_err());
    }

    #[test]
    fn loads_aliases_and_redacts_secrets() {
        let cfg = Config::from_env_map(&map(&[
            ("YC_SEARCH_API_KEY", "super-secret-api-key"),
            ("YC_FOLDER_ID", "b1g9876543210"),
            ("WORDSTAT_MAX_COST_RUB_PER_HOUR", "5.50"),
            ("WORDSTAT_MAX_COST_RUB_PER_DAY", "20"),
        ]))
        .expect("valid config");

        assert!(cfg.is_configured());
        let (auth, folder) = cfg.validate_credentials().expect("creds");
        assert_eq!(auth.mode_name(), "api_key");
        assert_eq!(auth.authorization_header(), "Api-Key super-secret-api-key");
        assert_eq!(folder, "b1g9876543210");

        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("super-secret-api-key"));
        assert!(!dbg.contains("b1g9876543210"));
        assert!(dbg.contains("[REDACTED]"));

        let status = cfg.redacted_status().to_string();
        assert!(!status.contains("super-secret-api-key"));
        assert!(!status.contains("b1g9876543210"));
    }

    #[test]
    fn supports_iam_token_and_auth_mode_override() {
        let cfg = Config::from_env_map(&map(&[
            ("WORDSTAT_API_KEY", "api-1"),
            ("YC_IAM_TOKEN", "iam-2"),
            ("WORDSTAT_AUTH_MODE", "iam"),
            ("YANDEX_FOLDER_ID", "fld-xyz"),
        ]))
        .expect("iam config");

        let (auth, _) = cfg.validate_credentials().expect("creds");
        assert_eq!(auth.mode_name(), "iam");
        assert_eq!(auth.authorization_header(), "Bearer iam-2");
    }

    #[test]
    fn degraded_start_captures_invalid_key_position_without_leaking() {
        let cfg = Config::load_or_degraded(&map(&[
            ("WORDSTAT_API_KEY", "ключ-заглушка"),
            ("WORDSTAT_FOLDER_ID", "fld123456"),
        ]));
        assert!(!cfg.is_configured());
        let err = cfg.validate_credentials().expect_err("must fail on call");
        assert_eq!(err.kind(), "config_error");
        let msg = err.to_string();
        assert!(msg.contains("позиции 1"));
        assert!(!msg.contains("ключ-заглушка"));
    }

    #[test]
    fn missing_credentials_start_degraded_with_specific_messages() {
        let both = Config::load_or_degraded(&map(&[]));
        assert!(both.validate_credentials().is_err());

        let no_token = Config::load_or_degraded(&map(&[("WORDSTAT_FOLDER_ID", "fld")]));
        assert!(
            no_token
                .validate_credentials()
                .expect_err("no token")
                .to_string()
                .contains("WORDSTAT_API_KEY")
        );

        let no_folder = Config::load_or_degraded(&map(&[("WORDSTAT_API_KEY", "tok")]));
        assert!(
            no_folder
                .validate_credentials()
                .expect_err("no folder")
                .to_string()
                .contains("WORDSTAT_FOLDER_ID")
        );
    }

    #[test]
    fn rejects_invalid_urls_budgets_and_env_numbers() {
        assert!(Config::from_env_map(&map(&[("WORDSTAT_API_BASE", "ftp://bad")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_API_BASE", "not-a-url")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_AUTH_MODE", "oauth")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_MAX_COST_RUB_PER_HOUR", "5")])).is_err());
        assert!(
            Config::from_env_map(&map(&[
                ("WORDSTAT_MAX_COST_RUB_PER_HOUR", "10"),
                ("WORDSTAT_MAX_COST_RUB_PER_DAY", "5"),
            ]))
            .is_err()
        );
        assert!(Config::from_env_map(&map(&[("WORDSTAT_TIMEOUT_MS", "10")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_CACHE_ENABLED", "maybe")])).is_err());
        assert_eq!(mask_folder_id("abc"), "***");

        let api_mode_missing = Config::load_or_degraded(&map(&[
            ("WORDSTAT_AUTH_MODE", "api_key"),
            ("WORDSTAT_FOLDER_ID", "fld-123456"),
        ]));
        assert!(api_mode_missing.validate_credentials().is_err());
        let bad_url_degraded = Config::load_or_degraded(&map(&[
            ("WORDSTAT_API_BASE", "not-url"),
            ("WORDSTAT_DB_PATH", "/tmp/w.sqlite"),
        ]));
        assert!(bad_url_degraded.config_problem.is_some());
        assert!(!default_db_path().as_os_str().is_empty());

        assert!(Config::from_env_map(&map(&[("WORDSTAT_RPS", "0")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_RPS", "9999999999999")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_RPH", "9999999999999")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_MAX_RETRIES", "9999999999999")])).is_err());
        assert!(
            Config::from_env_map(&map(&[(
                "WORDSTAT_MAX_CONCURRENCY",
                "99999999999999999999"
            )]))
            .is_err()
        );
        assert!(Config::from_env_map(&map(&[("WORDSTAT_TIMEOUT_MS", "abc")])).is_err());
        assert!(Config::from_env_map(&map(&[("WORDSTAT_CACHE_ENABLED", "false")])).is_ok());
        assert!(parse_rub_to_kopecks("X", "999999999999999999999999").is_err());
        assert!(parse_rub_to_kopecks("X", "1.2.3").is_err());
    }
}
