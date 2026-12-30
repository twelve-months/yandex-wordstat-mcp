// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Async HTTP client for Yandex Cloud Search API v2 Wordstat with caching, rate limiting, and safe retries.

use std::sync::Arc;

use jiff::Timestamp;
use reqwest::header::{ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_TYPE, HeaderMap};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use tokio::sync::{Mutex, Semaphore};

use crate::config::Config;
use crate::dates::{ResolvedDateRange, resolve_dynamics_dates};
use crate::error::WordstatError;
use crate::operators::{PhraseTarget, validate_phrase};
use crate::rate_limit::{Clock, SlidingWindowLimiter, SystemClock};
use crate::regions::RegionIndex;
use crate::store::{LedgerState, StateStore};
use crate::types::{
    BillingMeta, DynamicsApiResponse, DynamicsParams, OperationKind, RegionNode,
    RegionTreeApiResponse, RegionsApiResponse, RegionsParams, TopRequestsApiResponse,
    TopRequestsParams, parse_region_id_str, validate_devices,
};

const MAX_BACKOFF_MS: u64 = 30_000;
const BASE_BACKOFF_MS: u64 = 500;
const MAX_ERR_MESSAGE_CHARS: usize = 500;

/// Pre-flight cost and cache estimate returned by `--dry-run`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostEstimate {
    /// Upstream method name (`GetTop`, `GetDynamics`, `GetRegionsDistribution`, ...).
    pub operation: String,
    /// Total queries evaluated.
    pub total_requests: usize,
    /// Queries already present and fresh in local SQLite cache (`0 ₽`).
    pub cache_hits: usize,
    /// Queries that would hit the Yandex Cloud API.
    pub api_calls: usize,
    /// Estimated total spend in integer kopecks.
    pub estimated_cost_kopecks: i64,
    /// Estimated total spend in RUB.
    pub estimated_cost_rub: f64,
    /// Current 1h rolling spend in RUB.
    pub spent_hour_rub: f64,
    /// Current 24h rolling spend in RUB.
    pub spent_day_rub: f64,
    /// False if `api_calls` would exceed configured hourly or daily budget limits.
    pub within_budget: bool,
    /// Explanatory Russian warning when budget limits would be exceeded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_warning: Option<String>,
}

/// Validates and builds the JSON request body for `/v2/wordstat/topRequests`.
pub fn build_top_body(params: &TopRequestsParams) -> Result<Value, WordstatError> {
    validate_phrase(&params.phrase, PhraseTarget::Top)?;
    if !(1..=2000).contains(&params.num_phrases) {
        return Err(WordstatError::Validation(
            "numPhrases должен быть в диапазоне 1..=2000".to_owned(),
        ));
    }
    let region_ids = validate_region_strings(&params.region_ids)?;
    let devices = validate_devices(&params.devices)?;

    let mut body = Map::new();
    body.insert("phrase".to_owned(), Value::String(params.phrase.clone()));
    body.insert(
        "numPhrases".to_owned(),
        Value::Number(serde_json::Number::from(params.num_phrases)),
    );
    if !region_ids.is_empty() {
        body.insert(
            "regions".to_owned(),
            Value::Array(region_ids.into_iter().map(Value::String).collect()),
        );
    }
    if !devices.is_empty() {
        body.insert(
            "devices".to_owned(),
            Value::Array(
                devices
                    .into_iter()
                    .map(|d| Value::String(d.wire_value().to_owned()))
                    .collect(),
            ),
        );
    }
    Ok(Value::Object(body))
}

/// Validates and builds the JSON request body for `/v2/wordstat/regions`.
pub fn build_regions_body(params: &RegionsParams) -> Result<Value, WordstatError> {
    validate_phrase(&params.phrase, PhraseTarget::Regions)?;
    let devices = validate_devices(&params.devices)?;

    let mut body = Map::new();
    body.insert("phrase".to_owned(), Value::String(params.phrase.clone()));
    body.insert(
        "region".to_owned(),
        Value::String(params.region_mode.wire_value().to_owned()),
    );
    if !devices.is_empty() {
        body.insert(
            "devices".to_owned(),
            Value::Array(
                devices
                    .into_iter()
                    .map(|d| Value::String(d.wire_value().to_owned()))
                    .collect(),
            ),
        );
    }
    Ok(Value::Object(body))
}

/// Single item outcome returned by batch helpers without failing the whole batch.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItem<T> {
    /// Original input phrase.
    pub phrase: String,
    /// Result data when this phrase succeeded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    /// Billing metadata when this phrase succeeded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing: Option<BillingMeta>,
    /// Structured error message when this phrase failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<BatchItemError>,
}

/// Structured per-item error inside batch responses.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemError {
    /// Machine-readable error kind.
    pub kind: &'static str,
    /// Error description.
    pub message: String,
    /// Optional HTTP status code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
}

impl From<&WordstatError> for BatchItemError {
    fn from(err: &WordstatError) -> Self {
        Self {
            kind: err.kind(),
            message: err.to_string(),
            http_status: err.http_status(),
        }
    }
}

/// Thread-safe async Wordstat API v2 client backed by SQLite cache & budget ledger.
pub struct WordstatClient {
    config: Config,
    http: reqwest::Client,
    limiter: Arc<SlidingWindowLimiter>,
    store: Arc<StateStore>,
    clock: Arc<dyn Clock>,
    tree_fetch_lock: Mutex<()>,
}

impl WordstatClient {
    /// Creates a client using `SystemClock` and opening `config.db_path`.
    pub fn new(config: Config) -> Result<Self, WordstatError> {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(StateStore::open(&config.db_path, clock.clone())?);
        let limiter = Arc::new(SlidingWindowLimiter::new(
            config.rps,
            config.rph,
            clock.clone(),
        ));
        Self::with_parts(config, store, limiter, clock)
    }

    /// Creates a client with explicit dependencies (ideal for deterministic tests).
    pub fn with_parts(
        config: Config,
        store: Arc<StateStore>,
        limiter: Arc<SlidingWindowLimiter>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, WordstatError> {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(config.timeout_ms))
            .build()
            .map_err(|e| WordstatError::Transport(format!("Ошибка инициализации HTTP: {e}")))?;

        Ok(Self {
            config,
            http,
            limiter,
            store,
            clock,
            tree_fetch_lock: Mutex::new(()),
        })
    }

    /// Returns immutable reference to active configuration.
    #[must_use]
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// Returns reference to the underlying persistent SQLite store.
    #[must_use]
    pub fn store(&self) -> &Arc<StateStore> {
        &self.store
    }

    /// Validates and builds the JSON body + aligned date range for `/v2/wordstat/dynamics`.
    pub fn build_dynamics_body(
        &self,
        params: &DynamicsParams,
    ) -> Result<(Value, ResolvedDateRange), WordstatError> {
        validate_phrase(&params.phrase, PhraseTarget::Dynamics)?;
        let region_ids = validate_region_strings(&params.region_ids)?;
        let devices = validate_devices(&params.devices)?;

        let now = Timestamp::from_millisecond(self.clock.now_millis())
            .unwrap_or_else(|_| Timestamp::now());
        let resolved = resolve_dynamics_dates(
            params.period,
            params.from_date.as_deref(),
            params.to_date.as_deref(),
            params.auto_align_dates,
            now,
        )?;

        let mut body = Map::new();
        body.insert("phrase".to_owned(), Value::String(params.phrase.clone()));
        body.insert(
            "period".to_owned(),
            Value::String(params.period.wire_value().to_owned()),
        );
        body.insert(
            "fromDate".to_owned(),
            Value::String(resolved.from_date.clone()),
        );
        body.insert("toDate".to_owned(), Value::String(resolved.to_date.clone()));
        if !region_ids.is_empty() {
            body.insert(
                "regions".to_owned(),
                Value::Array(region_ids.into_iter().map(Value::String).collect()),
            );
        }
        if !devices.is_empty() {
            body.insert(
                "devices".to_owned(),
                Value::Array(
                    devices
                        .into_iter()
                        .map(|d| Value::String(d.wire_value().to_owned()))
                        .collect(),
                ),
            );
        }
        Ok((Value::Object(body), resolved))
    }

    /// Estimates cache hits, API calls, kopeck cost, and budget status without network I/O.
    pub fn estimate_requests(
        &self,
        op: OperationKind,
        payloads: &[Value],
        no_cache: bool,
    ) -> Result<CostEstimate, WordstatError> {
        let ttl_sec = if op == OperationKind::RegionsTree {
            self.config.regions_ttl_sec
        } else {
            self.config.cache_ttl_sec
        };
        let can_cache = self.config.cache_enabled && !no_cache && ttl_sec > 0;
        let mut cache_hits = 0usize;
        for payload in payloads {
            if can_cache {
                let key = StateStore::canonical_cache_key(op.endpoint_path(), payload);
                if self.store.cache_has_fresh(&key)? {
                    cache_hits += 1;
                }
            }
        }
        let api_calls = payloads.len().saturating_sub(cache_hits);
        let estimated_cost_kopecks = i64::try_from(api_calls)
            .unwrap_or(i64::MAX)
            .saturating_mul(op.cost_kopecks());

        let folder = self.config.folder_id.as_deref();
        let status = self.store.budget_status(folder, self.config.budget)?;
        let mut within_budget = true;
        let mut budget_warning = None;
        if let Some(cap) = self.config.budget {
            if status.spent_hour_kopecks + estimated_cost_kopecks > cap.max_kopecks_per_hour {
                within_budget = false;
                budget_warning = Some(format!(
                    "Оценка ({:.2} ₽) превысит часовой лимит ({:.2}/{:.2} ₽)",
                    estimated_cost_kopecks as f64 / 100.0,
                    status.spent_hour_rub,
                    cap.max_kopecks_per_hour as f64 / 100.0
                ));
            } else if status.spent_day_kopecks + estimated_cost_kopecks > cap.max_kopecks_per_day {
                within_budget = false;
                budget_warning = Some(format!(
                    "Оценка ({:.2} ₽) превысит суточный лимит ({:.2}/{:.2} ₽)",
                    estimated_cost_kopecks as f64 / 100.0,
                    status.spent_day_rub,
                    cap.max_kopecks_per_day as f64 / 100.0
                ));
            }
        }

        Ok(CostEstimate {
            operation: op.method_name().to_owned(),
            total_requests: payloads.len(),
            cache_hits,
            api_calls,
            estimated_cost_kopecks,
            estimated_cost_rub: estimated_cost_kopecks as f64 / 100.0,
            spent_hour_rub: status.spent_hour_rub,
            spent_day_rub: status.spent_day_rub,
            within_budget,
            budget_warning,
        })
    }

    /// Fetches `/v2/wordstat/topRequests` with validation, caching, and budget tracking.
    pub async fn top_requests(
        &self,
        params: &TopRequestsParams,
        cache_bypass: bool,
    ) -> Result<(TopRequestsApiResponse, BillingMeta), WordstatError> {
        let payload = build_top_body(params)?;
        self.execute_typed(
            OperationKind::Top,
            OperationKind::Top.endpoint_path(),
            payload,
            cache_bypass,
        )
        .await
    }

    /// Fetches `/v2/wordstat/dynamics` with operator check and automatic period date alignment.
    pub async fn dynamics(
        &self,
        params: &DynamicsParams,
        cache_bypass: bool,
    ) -> Result<(DynamicsApiResponse, ResolvedDateRange, BillingMeta), WordstatError> {
        let (payload, resolved) = self.build_dynamics_body(params)?;
        let (resp, billing) = self
            .execute_typed(
                OperationKind::Dynamics,
                OperationKind::Dynamics.endpoint_path(),
                payload,
                cache_bypass,
            )
            .await?;

        Ok((resp, resolved, billing))
    }

    /// Fetches `/v2/wordstat/regions` including optional `devices` filter from proto spec.
    pub async fn regions(
        &self,
        params: &RegionsParams,
        cache_bypass: bool,
    ) -> Result<(RegionsApiResponse, BillingMeta), WordstatError> {
        let payload = build_regions_body(params)?;
        self.execute_typed(
            OperationKind::Regions,
            OperationKind::Regions.endpoint_path(),
            payload,
            cache_bypass,
        )
        .await
    }

    /// Fetches `/v2/wordstat/getRegionsTree` (free) with single-flight dedup and long TTL cache.
    pub async fn regions_tree(
        &self,
        force_refresh: bool,
    ) -> Result<(Vec<RegionNode>, BillingMeta), WordstatError> {
        let _guard = self.tree_fetch_lock.lock().await;
        let (resp, billing): (RegionTreeApiResponse, BillingMeta) = self
            .execute_typed(
                OperationKind::RegionsTree,
                OperationKind::RegionsTree.endpoint_path(),
                Value::Object(Map::new()),
                force_refresh,
            )
            .await?;
        Ok((resp.regions, billing))
    }

    /// Fetches and indexes the Wordstat region tree for fast lookups and name enrichment.
    pub async fn region_index(
        &self,
        force_refresh: bool,
    ) -> Result<(RegionIndex, BillingMeta), WordstatError> {
        let (tree, billing) = self.regions_tree(force_refresh).await?;
        Ok((RegionIndex::from_tree(&tree), billing))
    }

    /// Executes an origin-locked and `/v2/wordstat/`-scoped raw POST request.
    pub async fn raw_request(
        &self,
        path: &str,
        body: Option<Value>,
        cache_bypass: bool,
    ) -> Result<(Value, BillingMeta), WordstatError> {
        let clean_path = validate_raw_path(&self.config.api_base, path)?;
        let payload = match body {
            None => Value::Object(Map::new()),
            Some(Value::Object(map)) => Value::Object(map),
            Some(_) => {
                return Err(WordstatError::Validation(
                    "body у raw_request должен быть JSON-объектом".to_owned(),
                ));
            }
        };
        let op = if clean_path.ends_with("getRegionsTree") {
            OperationKind::RegionsTree
        } else {
            OperationKind::Raw
        };
        self.execute_typed(op, &clean_path, payload, cache_bypass)
            .await
    }

    /// Executes `top_requests` for a list of phrases with bounded concurrency, preserving order.
    pub async fn batch_top(
        &self,
        phrases: &[String],
        template: &TopRequestsParams,
        cache_bypass: bool,
    ) -> Vec<BatchItem<TopRequestsApiResponse>> {
        let sem = Arc::new(Semaphore::new(self.config.max_concurrency));
        let mut handles = Vec::with_capacity(phrases.len());
        for phrase in phrases {
            let permit_sem = sem.clone();
            let p = TopRequestsParams {
                phrase: phrase.clone(),
                num_phrases: template.num_phrases,
                region_ids: template.region_ids.clone(),
                devices: template.devices.clone(),
            };
            handles.push(async move {
                let _permit = permit_sem.acquire().await;
                match self.top_requests(&p, cache_bypass).await {
                    Ok((data, billing)) => BatchItem {
                        phrase: p.phrase,
                        data: Some(data),
                        billing: Some(billing),
                        error: None,
                    },
                    Err(err) => BatchItem {
                        phrase: p.phrase,
                        data: None,
                        billing: None,
                        error: Some(BatchItemError::from(&err)),
                    },
                }
            });
        }
        join_bounded(handles).await
    }

    /// Executes `dynamics` for a list of phrases with bounded concurrency, preserving order.
    pub async fn batch_dynamics(
        &self,
        phrases: &[String],
        template: &DynamicsParams,
        cache_bypass: bool,
    ) -> Vec<BatchItem<(DynamicsApiResponse, ResolvedDateRange)>> {
        let sem = Arc::new(Semaphore::new(self.config.max_concurrency));
        let mut handles = Vec::with_capacity(phrases.len());
        for phrase in phrases {
            let permit_sem = sem.clone();
            let p = DynamicsParams {
                phrase: phrase.clone(),
                period: template.period,
                from_date: template.from_date.clone(),
                to_date: template.to_date.clone(),
                auto_align_dates: template.auto_align_dates,
                region_ids: template.region_ids.clone(),
                devices: template.devices.clone(),
            };
            handles.push(async move {
                let _permit = permit_sem.acquire().await;
                match self.dynamics(&p, cache_bypass).await {
                    Ok((data, range, billing)) => BatchItem {
                        phrase: p.phrase,
                        data: Some((data, range)),
                        billing: Some(billing),
                        error: None,
                    },
                    Err(err) => BatchItem {
                        phrase: p.phrase,
                        data: None,
                        billing: None,
                        error: Some(BatchItemError::from(&err)),
                    },
                }
            });
        }
        join_bounded(handles).await
    }

    /// Executes `regions` for a list of phrases with bounded concurrency, preserving order.
    pub async fn batch_regions(
        &self,
        phrases: &[String],
        template: &RegionsParams,
        cache_bypass: bool,
    ) -> Vec<BatchItem<RegionsApiResponse>> {
        let sem = Arc::new(Semaphore::new(self.config.max_concurrency));
        let mut handles = Vec::with_capacity(phrases.len());
        for phrase in phrases {
            let permit_sem = sem.clone();
            let p = RegionsParams {
                phrase: phrase.clone(),
                region_mode: template.region_mode,
                devices: template.devices.clone(),
            };
            handles.push(async move {
                let _permit = permit_sem.acquire().await;
                match self.regions(&p, cache_bypass).await {
                    Ok((data, billing)) => BatchItem {
                        phrase: p.phrase,
                        data: Some(data),
                        billing: Some(billing),
                        error: None,
                    },
                    Err(err) => BatchItem {
                        phrase: p.phrase,
                        data: None,
                        billing: None,
                        error: Some(BatchItemError::from(&err)),
                    },
                }
            });
        }
        join_bounded(handles).await
    }

    async fn execute_typed<T: DeserializeOwned>(
        &self,
        op: OperationKind,
        endpoint_path: &str,
        payload: Value,
        cache_bypass: bool,
    ) -> Result<(T, BillingMeta), WordstatError> {
        let (auth, folder_id) = self.config.validate_credentials()?;

        let ttl_sec = if op == OperationKind::RegionsTree {
            self.config.regions_ttl_sec
        } else {
            self.config.cache_ttl_sec
        };

        let cache_key = StateStore::canonical_cache_key(endpoint_path, &payload);
        if self.config.cache_enabled
            && !cache_bypass
            && ttl_sec > 0
            && let Some(cached_json) = self.store.cache_get(&cache_key)?
            && let Ok(parsed) = serde_json::from_str::<T>(&cached_json)
        {
            return Ok((parsed, BillingMeta::for_op(op, true)));
        }

        self.limiter.acquire(folder_id).await?;

        let attempt_id = if op.is_billed() {
            Some(self.store.budget_reserve(
                folder_id,
                op.method_name(),
                op.cost_kopecks(),
                self.config.budget,
            )?)
        } else {
            None
        };

        let mut wire_obj = match payload {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        wire_obj
            .entry("folderId".to_owned())
            .or_insert_with(|| Value::String(folder_id.to_owned()));
        let wire_body = serde_json::to_string(&Value::Object(wire_obj))
            .map_err(|e| WordstatError::Transport(format!("Ошибка сериализации запроса: {e}")))?;

        let target_url = self
            .config
            .api_base
            .join(endpoint_path.trim_start_matches('/'))
            .map_err(|e| WordstatError::Validation(format!("Некорректный путь API: {e}")))?;

        let allow_non_429_retry = !op.is_billed() || self.config.retry_billed;
        let auth_header = auth.authorization_header();

        let mut attempt = 0u32;
        let text = loop {
            let send_res = self
                .http
                .post(target_url.clone())
                .header(AUTHORIZATION, &auth_header)
                .header(ACCEPT_LANGUAGE, &self.config.lang)
                .header(CONTENT_TYPE, "application/json; charset=utf-8")
                .body(wire_body.clone())
                .send()
                .await;

            match send_res {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let headers = resp.headers().clone();
                    let body_text = match resp.text().await {
                        Ok(t) => t,
                        Err(err) => {
                            let mapped = map_reqwest_err(&err, self.config.timeout_ms);
                            if allow_non_429_retry && attempt < self.config.max_retries {
                                self.clock.sleep(backoff_ms(attempt, None, "")).await;
                                attempt += 1;
                                continue;
                            }
                            mark_failed(&self.store, attempt_id.as_deref());
                            return Err(mapped);
                        }
                    };

                    if status == 429 && attempt < self.config.max_retries {
                        let wait = backoff_ms(attempt, Some(&headers), &body_text);
                        self.clock.sleep(wait).await;
                        attempt += 1;
                        continue;
                    }

                    if (500..=599).contains(&status)
                        && allow_non_429_retry
                        && attempt < self.config.max_retries
                    {
                        let wait = backoff_ms(attempt, Some(&headers), &body_text);
                        self.clock.sleep(wait).await;
                        attempt += 1;
                        continue;
                    }

                    if status >= 400 {
                        mark_failed(&self.store, attempt_id.as_deref());
                        return Err(parse_http_error(status, &headers, &body_text));
                    }

                    break body_text;
                }
                Err(err) => {
                    let mapped = map_reqwest_err(&err, self.config.timeout_ms);
                    if allow_non_429_retry && attempt < self.config.max_retries {
                        self.clock.sleep(backoff_ms(attempt, None, "")).await;
                        attempt += 1;
                        continue;
                    }
                    mark_failed(&self.store, attempt_id.as_deref());
                    return Err(mapped);
                }
            }
        };

        let body_for_parse = if text.trim().is_empty() { "{}" } else { &text };
        let parsed: T = match serde_json::from_str(body_for_parse) {
            Ok(v) => v,
            Err(err) => {
                mark_failed(&self.store, attempt_id.as_deref());
                return Err(WordstatError::Transport(format!(
                    "Некорректный JSON в ответе Search API: {err}"
                )));
            }
        };

        if let Some(id) = attempt_id.as_deref() {
            let _ = self.store.budget_mark(id, LedgerState::Succeeded);
        }
        if self.config.cache_enabled && ttl_sec > 0 {
            let _ = self
                .store
                .cache_put(&cache_key, endpoint_path, body_for_parse, ttl_sec);
        }

        Ok((parsed, BillingMeta::for_op(op, false)))
    }
}

fn mark_failed(store: &StateStore, attempt_id: Option<&str>) {
    if let Some(id) = attempt_id {
        let _ = store.budget_mark(id, LedgerState::FailedUnknown);
    }
}

async fn join_bounded<F, T>(futures: Vec<F>) -> Vec<T>
where
    F: std::future::Future<Output = T>,
{
    let mut out = Vec::with_capacity(futures.len());
    // Run futures concurrently via FuturesUnordered-free indexed JoinSet? No extra crate needed:
    // Use tokio::task::JoinSet? Futures borrow &self so sequential await wouldn't run concurrently.
    // Wait: futures borrow &self, so let's poll them concurrently with a compact recursive/select-free
    // helper or tokio JoinSet? Better: use `futures`? No, we can execute with `tokio::task` if we pass
    // Arc? Wait — let's use tokio::sync or simple future polling! Even simpler: we don't need JoinSet if
    // we pass an `Arc<WordstatClient>` OR use `futures_util`? We have `tokio`! Let's implement a tiny
    // zero-unsafe concurrent join helper OR make batch methods take `&Arc<Self>` or poll in Vec!
    // Let's check: can we poll a Vec<Pin<Box<dyn Future>>> cleanly in ~15 lines using `std::future::poll_fn`? YES!
    let mut slots: Vec<Option<std::pin::Pin<Box<F>>>> =
        futures.into_iter().map(|f| Some(Box::pin(f))).collect();
    let mut results: Vec<Option<T>> = (0..slots.len()).map(|_| None).collect();
    let mut remaining = slots.len();
    if remaining == 0 {
        return out;
    }

    std::future::poll_fn(|cx| {
        for (idx, slot) in slots.iter_mut().enumerate() {
            if let Some(fut) = slot.as_mut()
                && let std::task::Poll::Ready(val) = fut.as_mut().poll(cx)
            {
                results[idx] = Some(val);
                *slot = None;
                remaining -= 1;
            }
        }
        if remaining == 0 {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;

    for r in results.into_iter().flatten() {
        out.push(r);
    }
    out
}

fn validate_region_strings(ids: &[String]) -> Result<Vec<String>, WordstatError> {
    if ids.len() > 100 {
        return Err(WordstatError::Validation(
            "regions может содержать не более 100 ID".to_owned(),
        ));
    }
    ids.iter().map(|s| parse_region_id_str(s)).collect()
}

/// Validates that `path` resolves to the exact same origin and stays inside `/v2/wordstat/`.
pub fn validate_raw_path(base: &url::Url, raw_path: &str) -> Result<String, WordstatError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(WordstatError::Validation(
            "path в raw_request не может быть пустым".to_owned(),
        ));
    }
    if trimmed.contains('\\') {
        return Err(WordstatError::Validation(
            "path у raw_request не должен содержать обратный слэш".to_owned(),
        ));
    }
    let clean = trimmed.trim_start_matches('/');
    let resolved = base
        .join(clean)
        .map_err(|e| WordstatError::Validation(format!("Некорректный path в raw_request: {e}")))?;

    if resolved.origin() != base.origin() {
        return Err(WordstatError::Validation(format!(
            "path у raw_request должен быть относительным путём API (получился чужой origin {})",
            resolved.origin().ascii_serialization()
        )));
    }

    let path_str = resolved.path();
    if !path_str.starts_with("/v2/wordstat/") || path_str == "/v2/wordstat/" {
        return Err(WordstatError::Validation(format!(
            "raw_request разрешён только для эндпоинтов /v2/wordstat/* (получен путь {path_str})"
        )));
    }

    Ok(path_str.trim_start_matches('/').to_owned())
}

fn map_reqwest_err(err: &reqwest::Error, timeout_ms: u64) -> WordstatError {
    if err.is_timeout() {
        WordstatError::Timeout(timeout_ms)
    } else {
        WordstatError::Transport(err.to_string())
    }
}

fn parse_http_error(status: u16, headers: &HeaderMap, body_text: &str) -> WordstatError {
    let header_rid = headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    if body_text.trim().is_empty() {
        return WordstatError::Http {
            status,
            api_code: None,
            request_id: header_rid,
            message: "(тело ответа пустое)".to_owned(),
        };
    }

    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(body_text) {
        let api_code = map.get("code").and_then(Value::as_i64);
        let request_id = map
            .get("requestId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or(header_rid);
        let message = map
            .get("message")
            .and_then(Value::as_str)
            .map_or_else(|| body_text.to_owned(), str::to_owned);

        return WordstatError::Http {
            status,
            api_code,
            request_id,
            message: truncate_chars(&message, MAX_ERR_MESSAGE_CHARS),
        };
    }

    WordstatError::Http {
        status,
        api_code: None,
        request_id: header_rid,
        message: truncate_chars(body_text, MAX_ERR_MESSAGE_CHARS),
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// Computes backoff milliseconds from headers, body refill hint, or exponential curve.
#[must_use]
pub fn backoff_ms(attempt: u32, headers: Option<&HeaderMap>, body: &str) -> u64 {
    if let Some(secs) = extract_retry_after_secs(headers, body) {
        let ms = (secs * 1000.0).round();
        if ms.is_finite() && ms > 0.0 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let clamped = (ms as u64).min(MAX_BACKOFF_MS);
            return clamped.max(1);
        }
    }
    let factor = 1u64.checked_shl(attempt.min(10)).unwrap_or(1024);
    BASE_BACKOFF_MS.saturating_mul(factor).min(MAX_BACKOFF_MS)
}

fn extract_retry_after_secs(headers: Option<&HeaderMap>, body: &str) -> Option<f64> {
    if let Some(hdrs) = headers {
        for name in ["retry-after", "x-ratelimit-reset"] {
            if let Some(raw) = hdrs.get(name).and_then(|v| v.to_str().ok())
                && let Ok(secs) = raw.trim().parse::<f64>()
                && secs > 0.0
            {
                return Some(secs);
            }
        }
    }

    let lower = body.to_ascii_lowercase();
    if let Some(pos) = lower.find("time to refill:") {
        let after = lower[pos + "time to refill:".len()..].trim_start();
        let num_end = after
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(after.len());
        if let Ok(secs) = after[..num_end].parse::<f64>()
            && secs > 0.0
        {
            return Some(secs);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn raw_path_blocks_ssrf_and_non_wordstat_endpoints() {
        let base = url::Url::parse("https://searchapi.api.cloud.yandex.net").expect("base");
        assert_eq!(
            validate_raw_path(&base, "/v2/wordstat/topRequests").expect("ok"),
            "v2/wordstat/topRequests"
        );
        assert_eq!(
            validate_raw_path(&base, "v2/wordstat/dynamics").expect("ok2"),
            "v2/wordstat/dynamics"
        );
        assert!(validate_raw_path(&base, "").is_err());
        assert!(validate_raw_path(&base, "https://evil.example/v2/wordstat/topRequests").is_err());
        assert!(validate_raw_path(&base, "//evil.example/v2/wordstat/topRequests").is_err());
        assert!(validate_raw_path(&base, "\\\\evil\\share").is_err());
        assert!(validate_raw_path(&base, "v2/web/search").is_err());
        assert!(validate_raw_path(&base, "v2/wordstat/../web/search").is_err());
    }

    #[test]
    fn extracts_retry_delays_from_headers_and_body() {
        let mut hdrs = HeaderMap::new();
        hdrs.insert("retry-after", HeaderValue::from_static("3"));
        assert_eq!(backoff_ms(0, Some(&hdrs), ""), 3000);

        let mut hdrs2 = HeaderMap::new();
        hdrs2.insert("x-ratelimit-reset", HeaderValue::from_static("45"));
        assert_eq!(backoff_ms(0, Some(&hdrs2), ""), 30_000);

        assert_eq!(
            backoff_ms(0, None, "Quota exceeded, time to refill: 2.5 seconds"),
            2500
        );
        assert_eq!(backoff_ms(2, None, ""), 2000);
    }

    #[test]
    fn estimates_dry_run_cache_hits_and_budget_caps() {
        let env = std::collections::HashMap::from([
            ("WORDSTAT_API_KEY".into(), "k".into()),
            ("WORDSTAT_FOLDER_ID".into(), "fld".into()),
            ("WORDSTAT_MAX_COST_RUB_PER_HOUR".into(), "0.02".into()),
            ("WORDSTAT_MAX_COST_RUB_PER_DAY".into(), "0.04".into()),
        ]);
        let cfg = Config::from_env_map(&env).expect("cfg");
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let store = Arc::new(StateStore::open_in_memory(clock.clone()).expect("mem"));
        let limiter = Arc::new(SlidingWindowLimiter::new(10, 100, clock.clone()));
        let client = WordstatClient::with_parts(cfg, store.clone(), limiter, clock).expect("cli");

        let p1 = build_top_body(&TopRequestsParams {
            phrase: "кофе".into(),
            num_phrases: 50,
            region_ids: vec![],
            devices: vec![],
        })
        .expect("b1");
        let p2 = build_top_body(&TopRequestsParams {
            phrase: "чай".into(),
            num_phrases: 50,
            region_ids: vec![],
            devices: vec![],
        })
        .expect("b2");

        let key1 = StateStore::canonical_cache_key(OperationKind::Top.endpoint_path(), &p1);
        store
            .cache_put(&key1, OperationKind::Top.endpoint_path(), "{}", 600)
            .expect("put");

        let est = client
            .estimate_requests(OperationKind::Top, &[p1.clone(), p2.clone()], false)
            .expect("est");
        assert_eq!(est.total_requests, 2);
        assert_eq!(est.cache_hits, 1);
        assert_eq!(est.api_calls, 1);
        assert_eq!(est.estimated_cost_kopecks, 2);
        assert!(est.within_budget);

        let est_bypass = client
            .estimate_requests(OperationKind::Top, &[p1, p2], true)
            .expect("est2");
        assert_eq!(est_bypass.api_calls, 2);
        assert!(!est_bypass.within_budget);
        assert!(est_bypass.budget_warning.is_some());
    }
}
