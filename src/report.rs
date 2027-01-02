// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Executive Wordstat demand consulting report, Share of Search comparison,
//! frequency tiers ("матрёшка"), device split, and Mermaid `xychart-beta` rendering.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::analytics::{
    AnalyzeOptions, DynamicsAnalysis, EnrichedRegions, IntentKind, PhraseCluster, TopAnalysis,
    VerdictConfidence, VerdictLabel, analyze_dynamics, analyze_top, cluster_phrases,
    enrich_regions,
};
use crate::client::{WordstatClient, build_top_body, join_bounded};
use crate::error::WordstatError;
use crate::format::{
    escape_xml, format_int, render_dynamics_svg_embedded, render_horizontal_bars_svg,
};
use crate::regions::RegionIndex;
use crate::types::{
    BillingMeta, Device, DynamicsParams, DynamicsPoint, Period, RegionMode, RegionsParams,
    TopRequestsParams, parse_region_id_str,
};

/// Options configuring [`build_demand_report`].
#[derive(Debug, Clone)]
pub struct DemandReportOptions {
    /// Target search phrase.
    pub phrase: String,
    /// Optional region ID filters.
    pub region_ids: Vec<String>,
    /// Optional device filters.
    pub devices: Vec<Device>,
    /// Number of top phrases to retrieve (`1..=2000`, default `100`).
    pub num_phrases: u16,
    /// Include 12/24-month monthly dynamics & seasonality analysis.
    pub include_dynamics: bool,
    /// Include regional demand & affinity distribution.
    pub include_regions: bool,
    /// Include broad vs `"quoted"` vs `"!exact"` frequency check.
    pub include_exact: bool,
    /// Include `desktop` / `phone` / `tablet` device distribution split.
    pub include_devices: bool,
    /// Months of history to request for dynamics (default `24`).
    pub months: u16,
    /// Extra tokens treated as noise.
    pub exclude_tokens: Vec<String>,
    /// Bypass cache and query live API.
    pub no_cache: bool,
}

impl Default for DemandReportOptions {
    fn default() -> Self {
        Self {
            phrase: String::new(),
            region_ids: Vec::new(),
            devices: Vec::new(),
            num_phrases: 100,
            include_dynamics: true,
            include_regions: true,
            include_exact: false,
            include_devices: false,
            months: 24,
            exclude_tokens: Vec::new(),
            no_cache: false,
        }
    }
}

/// Aggregated billing & cache footprint for a multi-step consulting report.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReportBillingSummary {
    /// Upstream paid API calls executed.
    pub api_calls: u32,
    /// Operations satisfied from SQLite cache at zero cost.
    pub cache_hits: u32,
    /// Total estimated cost in kopecks.
    pub total_cost_kopecks: i64,
    /// Total estimated cost in RUB.
    pub total_cost_rub: f64,
    /// Individual operation footprints.
    pub steps: Vec<BillingMeta>,
}

/// Broad vs `"quoted"` vs `"!exact"` demand comparison ("матрёшка Вордстата").
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FrequencyTiers {
    /// Normalized phrase without operators.
    pub base_phrase: String,
    /// Broad query (`кофемашина`).
    pub broad_query: String,
    /// Broad demand (`totalCount`).
    pub broad_count: i64,
    /// Exact word-count query (`"кофемашина"`).
    pub quoted_query: String,
    /// Quoted demand (`totalCount`).
    pub quoted_count: i64,
    /// Strict word-form + word-count query (`"!кофемашина"`).
    pub exact_query: String,
    /// Exact-form demand (`totalCount`).
    pub exact_count: i64,
    /// Share of quoted demand relative to broad (`0..=100`).
    pub quoted_share_pct: f64,
    /// Share of exact-form demand relative to broad (`0..=100`).
    pub exact_share_pct: f64,
    /// Broad-to-exact inflation multiple when `exact_count > 0`.
    pub inflation_ratio: Option<f64>,
    /// Concise Russian analytical verdict.
    pub verdict: String,
    /// Optional 4th tier query with fixed word order and exact forms (`"[!word1 !word2]"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strict_order_query: Option<String>,
    /// Optional 4th tier strict fixed-order exact demand (`totalCount`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strict_order_count: Option<i64>,
    /// Share of strict-order demand relative to broad (`0..=100`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strict_order_share_pct: Option<f64>,
}

/// Demand breakdown across desktop, smartphone, and tablet traffic.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSplit {
    /// Target phrase.
    pub phrase: String,
    /// Desktop impressions (`DEVICE_DESKTOP`).
    pub desktop_count: i64,
    /// Phone impressions (`DEVICE_PHONE`).
    pub phone_count: i64,
    /// Tablet impressions (`DEVICE_TABLET`).
    pub tablet_count: i64,
    /// Sum across the three device buckets.
    pub total_count: i64,
    /// Desktop percentage (`0..=100`).
    pub desktop_pct: f64,
    /// Smartphone percentage (`0..=100`).
    pub phone_pct: f64,
    /// Tablet percentage (`0..=100`).
    pub tablet_pct: f64,
    /// Concise Russian landing/bid recommendation.
    pub verdict: String,
}

/// Options configuring [`build_compare_report`].
#[derive(Debug, Clone)]
pub struct CompareOptions {
    /// Candidate phrases or brands (`2..=20`).
    pub phrases: Vec<String>,
    /// Optional region ID filters.
    pub region_ids: Vec<String>,
    /// Optional device filters.
    pub devices: Vec<Device>,
    /// Also fetch monthly dynamics to calculate YoY & seasonality per phrase.
    pub include_dynamics: bool,
    /// History length in months for dynamics.
    pub months: u16,
    /// Also fetch `"!exact"` form count per phrase.
    pub include_exact: bool,
    /// Bypass local cache.
    pub no_cache: bool,
}

/// Options configuring [`build_compare_regions_report`].
#[derive(Debug, Clone)]
pub struct CompareRegionsOptions {
    /// Single target phrase evaluated across each region separately.
    pub phrase: String,
    /// Regions to compare as `(region_id, display_label)` pairs (`2..=20`).
    pub regions: Vec<(String, String)>,
    /// Optional device filters.
    pub devices: Vec<Device>,
    /// Also fetch monthly dynamics to calculate YoY & seasonality per region.
    pub include_dynamics: bool,
    /// History length in months for dynamics.
    pub months: u16,
    /// Also fetch `"!exact"` form count per region.
    pub include_exact: bool,
    /// Bypass local cache.
    pub no_cache: bool,
}

/// Single phrase row in a [`CompareReport`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompareItem {
    /// Phrase or brand name.
    pub phrase: String,
    /// Broad demand (`totalCount`).
    pub total_count: i64,
    /// Share of search among compared phrases (`0..=100`).
    pub share_of_search_pct: f64,
    /// Optional `"!exact"` demand when requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact_count: Option<i64>,
    /// Optional share among exact-form counts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact_share_pct: Option<f64>,
    /// Optional YoY growth/decline percentage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yoy_change_pct: Option<f64>,
    /// Optional seasonality ratio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seasonality_ratio: Option<f64>,
    /// Per-phrase validation or transport error if that phrase failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Share of Search comparison report across multiple phrases or competitors.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompareReport {
    /// Compared phrases sorted by descending demand.
    pub items: Vec<CompareItem>,
    /// Combined broad demand across all succeeded phrases.
    pub total_demand: i64,
    /// Phrase with the highest demand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leader: Option<String>,
    /// Phrase with highest positive YoY growth when dynamics is enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fastest_growing: Option<String>,
    /// Concise Russian analytical verdict.
    pub verdict: String,
    /// Aggregated billing & cache footprint.
    pub billing: ReportBillingSummary,
}

/// Full structured consulting report across demand, semantics, seasonality, and geography.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DemandReport {
    /// Target phrase.
    pub phrase: String,
    /// Applied region IDs.
    pub region_ids: Vec<String>,
    /// Applied devices.
    pub devices: Vec<String>,
    /// Demand & semantic hygiene summary.
    pub top: TopAnalysis,
    /// Top modifier-based ad group clusters.
    pub clusters: Vec<PhraseCluster>,
    /// Optional seasonality & trend metrics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamics: Option<DynamicsAnalysis>,
    /// Raw chronological dynamics points used for terminal curves and Mermaid charts.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub dynamics_points: Vec<DynamicsPoint>,
    /// Optional regional breakdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regions: Option<EnrichedRegions>,
    /// Optional broad vs `"quoted"` vs `"!exact"` check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frequency_tiers: Option<FrequencyTiers>,
    /// Optional device split (`desktop` / `phone` / `tablet`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_split: Option<DeviceSplit>,
    /// Actionable Russian recommendations derived deterministically from metrics.
    pub recommendations: Vec<String>,
    /// UTC RFC3339 timestamp of the freshest upstream fetch or cached snapshot backing this report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<String>,
    /// Exact cost & cache summary.
    pub billing: ReportBillingSummary,
}

fn summarize_billing(steps: Vec<BillingMeta>) -> ReportBillingSummary {
    let api_calls: u32 = steps.iter().map(|b| b.api_calls).sum();
    let cache_hits: u32 = steps.iter().map(|b| u32::from(b.cached)).sum();
    let total_cost_kopecks: i64 = steps.iter().map(|b| b.cost_kopecks).sum();
    ReportBillingSummary {
        api_calls,
        cache_hits,
        total_cost_kopecks,
        total_cost_rub: total_cost_kopecks as f64 / 100.0,
        steps,
    }
}

fn round_pct(part: i64, whole: i64) -> f64 {
    if whole > 0 {
        ((part as f64 / whole as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    }
}

fn extract_tier_words(phrase: &str) -> Result<Vec<String>, WordstatError> {
    let clean = strip_unsupported_dynamics_ops(phrase);
    let words: Vec<String> = clean
        .split_whitespace()
        .map(|w| w.trim_start_matches(['+', '!']).to_owned())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return Err(WordstatError::Validation(
            "Укажите непустую поисковую фразу без одних минус-слов".to_owned(),
        ));
    }
    Ok(words)
}

/// Builds clean `(broad, quoted, exact)` query strings from a raw phrase.
pub fn build_frequency_tier_queries(
    phrase: &str,
) -> Result<(String, String, String), WordstatError> {
    let words = extract_tier_words(phrase)?;
    let broad = words.join(" ");
    let quoted = format!("\"{broad}\"");
    let exact_inner = words
        .iter()
        .map(|w| format!("!{w}"))
        .collect::<Vec<_>>()
        .join(" ");
    let exact = format!("\"{exact_inner}\"");
    Ok((broad, quoted, exact))
}

/// Builds the 4th strict-order exact query (`"[!word1 !word2]"`) from a raw phrase.
pub fn build_strict_order_query(phrase: &str) -> Result<String, WordstatError> {
    let words = extract_tier_words(phrase)?;
    let exact_inner = words
        .iter()
        .map(|w| format!("!{w}"))
        .collect::<Vec<_>>()
        .join(" ");
    Ok(format!("\"[{exact_inner}]\""))
}

fn build_frequency_tiers_summary(
    broad_query: String,
    broad_count: i64,
    quoted_query: String,
    quoted_count: i64,
    exact_query: String,
    exact_count: i64,
    strict_order: Option<(String, i64)>,
) -> FrequencyTiers {
    let quoted_share_pct = round_pct(quoted_count, broad_count);
    let exact_share_pct = round_pct(exact_count, broad_count);
    let inflation_ratio = (exact_count > 0)
        .then(|| ((broad_count as f64 / exact_count as f64) * 10.0).round() / 10.0);

    let verdict = match inflation_ratio {
        Some(r) if r >= 5.0 => format!(
            "Сильное раздутие базовой частотности (в {r:.1} раза): чистый точный спрос составляет {exact_share_pct:.1}% — опирайтесь на запрос вида \"!форма\"."
        ),
        Some(r) if r >= 2.0 => format!(
            "Умеренный шлейф вложенных запросов (в {r:.1} раза): точный спрос {exact_share_pct:.1}%, обязательна минус-проработка."
        ),
        Some(_) => {
            "Высокая чистота спроса: базовая частотность близка к точной словоформе.".to_owned()
        }
        None => {
            "Нулевой точный спрос по словоформам — проверьте написание или снимите «!».".to_owned()
        }
    };

    let (strict_order_query, strict_order_count, strict_order_share_pct) = match strict_order {
        Some((q, cnt)) => (Some(q), Some(cnt), Some(round_pct(cnt, broad_count))),
        None => (None, None, None),
    };

    FrequencyTiers {
        base_phrase: broad_query.clone(),
        broad_query,
        broad_count,
        quoted_query,
        quoted_count,
        exact_query,
        exact_count,
        quoted_share_pct,
        exact_share_pct,
        inflation_ratio,
        verdict,
        strict_order_query,
        strict_order_count,
        strict_order_share_pct,
    }
}

/// Fetches broad, `"quoted"`, `"!exact"`, and optional `"[!strict]"` counts ("матрёшка Вордстата").
pub async fn fetch_frequency_tiers_with_options(
    client: &WordstatClient,
    phrase: &str,
    region_ids: &[String],
    devices: &[Device],
    no_cache: bool,
    include_strict_order: bool,
) -> Result<(FrequencyTiers, Vec<BillingMeta>), WordstatError> {
    let (broad_query, quoted_query, exact_query) = build_frequency_tier_queries(phrase)?;
    let strict_query = include_strict_order
        .then(|| build_strict_order_query(phrase))
        .transpose()?;
    let make_params = |q: &str| TopRequestsParams {
        phrase: q.to_owned(),
        num_phrases: 1,
        region_ids: region_ids.to_vec(),
        devices: devices.to_vec(),
    };
    let p_broad = make_params(&broad_query);
    let p_quoted = make_params(&quoted_query);
    let p_exact = make_params(&exact_query);
    let strict_fut = async {
        if let Some(ref q) = strict_query {
            let p_strict = make_params(q);
            client
                .top_requests(&p_strict, no_cache)
                .await
                .map(|(res, bill)| Some((q.clone(), res.total_count, bill)))
        } else {
            Ok(None)
        }
    };
    let ((broad_r, b1), (quoted_r, b2), (exact_r, b3), strict_res) = tokio::try_join!(
        client.top_requests(&p_broad, no_cache),
        client.top_requests(&p_quoted, no_cache),
        client.top_requests(&p_exact, no_cache),
        strict_fut,
    )?;

    let mut bills = vec![b1, b2, b3];
    let strict_pair = strict_res.map(|(q, cnt, b4)| {
        bills.push(b4);
        (q, cnt)
    });

    let tiers = build_frequency_tiers_summary(
        broad_query,
        broad_r.total_count,
        quoted_query,
        quoted_r.total_count,
        exact_query,
        exact_r.total_count,
        strict_pair,
    );
    Ok((tiers, bills))
}

/// Fetches broad, `"quoted"`, and `"!exact"` counts to measure demand inflation ("матрёшка").
pub async fn fetch_frequency_tiers(
    client: &WordstatClient,
    phrase: &str,
    region_ids: &[String],
    devices: &[Device],
    no_cache: bool,
) -> Result<(FrequencyTiers, Vec<BillingMeta>), WordstatError> {
    fetch_frequency_tiers_with_options(client, phrase, region_ids, devices, no_cache, false).await
}

/// Fetches impression breakdown across `desktop`, `phone`, and `tablet`.
pub async fn fetch_device_split(
    client: &WordstatClient,
    phrase: &str,
    region_ids: &[String],
    no_cache: bool,
) -> Result<(DeviceSplit, Vec<BillingMeta>), WordstatError> {
    let make_params = |d: Device| TopRequestsParams {
        phrase: phrase.to_owned(),
        num_phrases: 1,
        region_ids: region_ids.to_vec(),
        devices: vec![d],
    };
    let p_desktop = make_params(Device::Desktop);
    let p_phone = make_params(Device::Phone);
    let p_tablet = make_params(Device::Tablet);
    let ((d_res, bd), (p_res, bp), (t_res, bt)) = tokio::try_join!(
        client.top_requests(&p_desktop, no_cache),
        client.top_requests(&p_phone, no_cache),
        client.top_requests(&p_tablet, no_cache),
    )?;

    let desktop_count = d_res.total_count;
    let phone_count = p_res.total_count;
    let tablet_count = t_res.total_count;
    let total_count = desktop_count
        .saturating_add(phone_count)
        .saturating_add(tablet_count);
    let desktop_pct = round_pct(desktop_count, total_count);
    let phone_pct = round_pct(phone_count, total_count);
    let tablet_pct = round_pct(tablet_count, total_count);

    let verdict = if total_count == 0 {
        "По выбранным условиям показов на устройствах не найдено.".to_owned()
    } else if phone_pct >= 60.0 {
        format!(
            "Мобильная ниша ({phone_pct:.1}% смартфоны): критичны mobile-first лендинг, быстрая загрузка и кнопка звонка/мессенджера."
        )
    } else if desktop_pct >= 55.0 {
        format!(
            "Преобладает десктоп ({desktop_pct:.1}%): аудитория изучает детали и прайсы с ПК — усиливайте посадочную сравнениями."
        )
    } else {
        format!(
            "Сбалансированный сплит ({phone_pct:.1}% смартфоны / {desktop_pct:.1}% ПК): проверяйте корректность рекламы на обоих типах экранов."
        )
    };

    Ok((
        DeviceSplit {
            phrase: phrase.to_owned(),
            desktop_count,
            phone_count,
            tablet_count,
            total_count,
            desktop_pct,
            phone_pct,
            tablet_pct,
            verdict,
        },
        vec![bd, bp, bt],
    ))
}

/// Compares 2..=20 phrases or brands by Share of Search (and optional YoY / exact counts).
pub async fn build_compare_report(
    client: &WordstatClient,
    opts: &CompareOptions,
) -> Result<CompareReport, WordstatError> {
    let phrases: Vec<String> = opts
        .phrases
        .iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if !(2..=20).contains(&phrases.len()) {
        return Err(WordstatError::Validation(
            "Для сравнения передайте от 2 до 20 непустых фраз".to_owned(),
        ));
    }

    let mut steps = Vec::new();
    let top_items = client
        .batch_top(
            &phrases,
            &TopRequestsParams {
                phrase: String::new(),
                num_phrases: 1,
                region_ids: opts.region_ids.clone(),
                devices: opts.devices.clone(),
            },
            opts.no_cache,
        )
        .await;
    for item in &top_items {
        if let Some(b) = &item.billing {
            steps.push(b.clone());
        }
    }

    let exact_results = if opts.include_exact {
        let mut exact_queries = Vec::with_capacity(phrases.len());
        for p in &phrases {
            let q = build_frequency_tier_queries(p).map_or_else(|_| p.clone(), |(_, _, ex)| ex);
            exact_queries.push(q);
        }
        let batch = client
            .batch_top(
                &exact_queries,
                &TopRequestsParams {
                    phrase: String::new(),
                    num_phrases: 1,
                    region_ids: opts.region_ids.clone(),
                    devices: opts.devices.clone(),
                },
                opts.no_cache,
            )
            .await;
        for b_item in &batch {
            if let Some(b) = &b_item.billing {
                steps.push(b.clone());
            }
        }
        Some(batch)
    } else {
        None
    };

    let dyn_results = if opts.include_dynamics {
        let clean_phrases: Vec<String> = phrases
            .iter()
            .map(|p| strip_unsupported_dynamics_ops(p))
            .collect();
        let batch = client
            .batch_dynamics(
                &clean_phrases,
                &DynamicsParams {
                    phrase: String::new(),
                    period: Period::Monthly,
                    from_date: Some(format!("-{}m", opts.months.clamp(1, 36))),
                    to_date: None,
                    auto_align_dates: true,
                    region_ids: opts.region_ids.clone(),
                    devices: opts.devices.clone(),
                },
                opts.no_cache,
            )
            .await;
        for d_item in &batch {
            if let Some(b) = &d_item.billing {
                steps.push(b.clone());
            }
        }
        Some(batch)
    } else {
        None
    };

    let total_demand: i64 = top_items
        .iter()
        .filter_map(|i| i.data.as_ref().map(|d| d.total_count))
        .fold(0_i64, i64::saturating_add);
    let total_exact: i64 = exact_results.as_ref().map_or(0, |ex| {
        ex.iter()
            .filter_map(|i| i.data.as_ref().map(|d| d.total_count))
            .fold(0_i64, i64::saturating_add)
    });

    let mut rows = Vec::with_capacity(phrases.len());
    for (idx, top_item) in top_items.iter().enumerate() {
        let count = top_item.data.as_ref().map_or(0, |d| d.total_count);
        let exact_count = exact_results
            .as_ref()
            .and_then(|ex| ex.get(idx))
            .and_then(|i| i.data.as_ref().map(|d| d.total_count));
        let (yoy, seas) = dyn_results
            .as_ref()
            .and_then(|ds| ds.get(idx))
            .and_then(|d| d.data.as_ref())
            .map_or((None, None), |(resp, _)| {
                let da = analyze_dynamics(&resp.results, Period::Monthly);
                (da.yoy_change_pct, da.seasonality_ratio)
            });

        rows.push(CompareItem {
            phrase: top_item.phrase.clone(),
            total_count: count,
            share_of_search_pct: round_pct(count, total_demand),
            exact_count,
            exact_share_pct: exact_count.map(|ec| round_pct(ec, total_exact)),
            yoy_change_pct: yoy,
            seasonality_ratio: seas,
            error: top_item.error.as_ref().map(|e| e.message.clone()),
        });
    }

    Ok(finalize_compare_report(rows, steps, total_demand, None))
}

/// Compares a single phrase across `2..=20` regions separately by Share of Search (and optional YoY / exact counts).
pub async fn build_compare_regions_report(
    client: &WordstatClient,
    opts: &CompareRegionsOptions,
) -> Result<CompareReport, WordstatError> {
    let clean_phrase = opts.phrase.trim().to_owned();
    if clean_phrase.is_empty() {
        return Err(WordstatError::Validation(
            "Передайте непустую фразу для сравнения по регионам".to_owned(),
        ));
    }
    if !(2..=20).contains(&opts.regions.len()) {
        return Err(WordstatError::Validation(
            "Для сравнения по регионам передайте от 2 до 20 регионов".to_owned(),
        ));
    }
    let _ = build_top_body(&TopRequestsParams {
        phrase: clean_phrase.clone(),
        num_phrases: 1,
        region_ids: Vec::new(),
        devices: opts.devices.clone(),
    })?;

    let mut validated_regions = Vec::with_capacity(opts.regions.len());
    for (rid, label) in &opts.regions {
        let parsed = parse_region_id_str(rid)?;
        let disp = if label.trim().is_empty() {
            parsed.clone()
        } else {
            label.trim().to_owned()
        };
        validated_regions.push((parsed, disp));
    }

    let exact_query = if opts.include_exact {
        Some(
            build_frequency_tier_queries(&clean_phrase)
                .map_or_else(|_| clean_phrase.clone(), |(_, _, ex)| ex),
        )
    } else {
        None
    };
    let dyn_clean = if opts.include_dynamics {
        let stripped = strip_unsupported_dynamics_ops(&clean_phrase);
        (!stripped.is_empty()).then_some(stripped)
    } else {
        None
    };
    let months = opts.months.clamp(1, 36);
    let sem = tokio::sync::Semaphore::new(client.config().max_concurrency.max(1));

    let futs: Vec<_> = validated_regions
        .into_iter()
        .map(|(reg_id, label)| {
            let sem_ref = &sem;
            let phrase_ref = &clean_phrase;
            let exact_ref = exact_query.as_ref();
            let dyn_ref = dyn_clean.as_ref();
            async move {
                let _permit = sem_ref.acquire().await;
                let mut local_steps = Vec::new();
                let top_res = client
                    .top_requests(
                        &TopRequestsParams {
                            phrase: phrase_ref.clone(),
                            num_phrases: 1,
                            region_ids: vec![reg_id.clone()],
                            devices: opts.devices.clone(),
                        },
                        opts.no_cache,
                    )
                    .await;
                let (top_count, top_err) = match top_res {
                    Ok((resp, bill)) => {
                        local_steps.push(bill);
                        (Some(resp.total_count), None)
                    }
                    Err(err) => (None, Some(err.to_string())),
                };

                let exact_count = if let Some(eq) = exact_ref {
                    match client
                        .top_requests(
                            &TopRequestsParams {
                                phrase: eq.clone(),
                                num_phrases: 1,
                                region_ids: vec![reg_id.clone()],
                                devices: opts.devices.clone(),
                            },
                            opts.no_cache,
                        )
                        .await
                    {
                        Ok((resp, bill)) => {
                            local_steps.push(bill);
                            Some(resp.total_count)
                        }
                        Err(_) => None,
                    }
                } else {
                    None
                };

                let (yoy, seas) = if let Some(dq) = dyn_ref {
                    match client
                        .dynamics(
                            &DynamicsParams {
                                phrase: dq.clone(),
                                period: Period::Monthly,
                                from_date: Some(format!("-{months}m")),
                                to_date: None,
                                auto_align_dates: true,
                                region_ids: vec![reg_id.clone()],
                                devices: opts.devices.clone(),
                            },
                            opts.no_cache,
                        )
                        .await
                    {
                        Ok((resp, _, bill)) => {
                            local_steps.push(bill);
                            let da = analyze_dynamics(&resp.results, Period::Monthly);
                            (da.yoy_change_pct, da.seasonality_ratio)
                        }
                        Err(_) => (None, None),
                    }
                } else {
                    (None, None)
                };

                (
                    label,
                    top_count,
                    top_err,
                    exact_count,
                    yoy,
                    seas,
                    local_steps,
                )
            }
        })
        .collect();

    let outcomes = join_bounded(futs).await;
    let mut steps = Vec::new();
    let total_demand: i64 = outcomes
        .iter()
        .filter_map(|o| o.1)
        .fold(0_i64, i64::saturating_add);
    let total_exact: i64 = outcomes
        .iter()
        .filter_map(|o| o.3)
        .fold(0_i64, i64::saturating_add);

    let mut rows = Vec::with_capacity(outcomes.len());
    for (label, top_count, top_err, exact_count, yoy, seas, local_steps) in outcomes {
        steps.extend(local_steps);
        let count = top_count.unwrap_or(0);
        rows.push(CompareItem {
            phrase: label,
            total_count: count,
            share_of_search_pct: round_pct(count, total_demand),
            exact_count,
            exact_share_pct: exact_count.map(|ec| round_pct(ec, total_exact)),
            yoy_change_pct: yoy,
            seasonality_ratio: seas,
            error: top_err,
        });
    }

    Ok(finalize_compare_report(
        rows,
        steps,
        total_demand,
        Some(&clean_phrase),
    ))
}

fn finalize_compare_report(
    mut rows: Vec<CompareItem>,
    steps: Vec<BillingMeta>,
    total_demand: i64,
    region_subject: Option<&str>,
) -> CompareReport {
    rows.sort_by(|a, b| {
        b.total_count
            .cmp(&a.total_count)
            .then_with(|| a.phrase.cmp(&b.phrase))
    });

    let leader = rows
        .first()
        .filter(|r| r.error.is_none())
        .map(|r| r.phrase.clone());
    let fastest_growing = rows
        .iter()
        .filter_map(|r| r.yoy_change_pct.map(|y| (r, y)))
        .filter(|(_, y)| *y > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(r, _)| r.phrase.clone());

    let subject_prefix = region_subject.map_or_else(
        || "Лидер спроса".to_owned(),
        |p| format!("Лидер по регионам для «{p}»"),
    );

    let verdict = match (rows.first(), fastest_growing.as_deref()) {
        (Some(top), Some(fast)) if top.error.is_none() => format!(
            "{subject_prefix} — «{}» ({:.1}% Share of Search, {} показов); быстрее всех растёт «{}».",
            top.phrase,
            top.share_of_search_pct,
            format_int(top.total_count),
            fast
        ),
        (Some(top), _) if top.error.is_none() => format!(
            "{subject_prefix} — «{}» ({:.1}% Share of Search, {} из {} показов).",
            top.phrase,
            top.share_of_search_pct,
            format_int(top.total_count),
            format_int(total_demand)
        ),
        _ => "Не удалось получить данные для сравнения.".to_owned(),
    };

    CompareReport {
        items: rows,
        total_demand,
        leader,
        fastest_growing,
        verdict,
        billing: summarize_billing(steps),
    }
}

/// Renders [`CompareReport`] as Markdown table + Mermaid `xychart-beta` Share of Search chart.
#[must_use]
pub fn render_compare_markdown(report: &CompareReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Сравнение спроса (Share of Search)\n");
    let _ = writeln!(out, "{}\n", report.verdict);
    let _ = writeln!(
        out,
        "| Фраза / бренд | Показы | Share of Search | Точная «!» | YoY |"
    );
    let _ = writeln!(out, "| --- | ---: | ---: | ---: | ---: |");
    for item in &report.items {
        let exact = item.exact_count.map_or_else(|| "—".into(), format_int);
        let yoy = item
            .yoy_change_pct
            .map_or_else(|| "—".into(), |y| format!("{y:+.1}%"));
        let _ = writeln!(
            out,
            "| {} | {} | {:.1}% | {} | {} |",
            item.phrase.replace('|', "\\|"),
            format_int(item.total_count),
            item.share_of_search_pct,
            exact,
            yoy
        );
    }

    if report.items.len() >= 2 && report.total_demand > 0 {
        let labels: Vec<String> = report
            .items
            .iter()
            .take(12)
            .map(|i| format!("\"{}\"", sanitize_mermaid_label(&i.phrase)))
            .collect();
        let vals: Vec<String> = report
            .items
            .iter()
            .take(12)
            .map(|i| format!("{:.1}", i.share_of_search_pct))
            .collect();
        let _ = writeln!(out, "\n```mermaid");
        let _ = writeln!(out, "xychart-beta");
        let _ = writeln!(out, "    title \"Share of Search (%)\"");
        let _ = writeln!(out, "    x-axis [{}]", labels.join(", "));
        let _ = writeln!(out, "    y-axis \"Доля (%)\" 0 --> 100");
        let _ = writeln!(out, "    bar [{}]", vals.join(", "));
        let _ = writeln!(out, "```");
    }

    let _ = writeln!(
        out,
        "\nСтоимость: {:.2} ₽ (API: {}, кэш: {})",
        report.billing.total_cost_rub, report.billing.api_calls, report.billing.cache_hits
    );
    out
}

/// Runs `top_requests` plus optional dynamics, regions, frequency tiers, and device split concurrently.
pub async fn build_demand_report(
    client: &WordstatClient,
    opts: &DemandReportOptions,
) -> Result<DemandReport, WordstatError> {
    let top_params = TopRequestsParams {
        phrase: opts.phrase.clone(),
        num_phrases: opts.num_phrases,
        region_ids: opts.region_ids.clone(),
        devices: opts.devices.clone(),
    };
    let _ = build_top_body(&top_params)?;

    let norm_phrase = opts.phrase.split_whitespace().collect::<Vec<_>>().join(" ");
    let exact_queries = if opts.include_exact {
        let (broad_q, quoted_q, exact_q) = build_frequency_tier_queries(&opts.phrase)?;
        let reuse_top_broad = broad_q == norm_phrase;
        Some((broad_q, quoted_q, exact_q, reuse_top_broad))
    } else {
        None
    };

    let top_fut = client.top_requests(&top_params, opts.no_cache);

    let dyn_fut = async {
        if !opts.include_dynamics {
            return Ok(None);
        }
        let months = opts.months.clamp(1, 36);
        let dyn_phrase = strip_unsupported_dynamics_ops(&opts.phrase);
        let from_rel = format!("-{months}m");
        match client
            .dynamics(
                &DynamicsParams {
                    phrase: dyn_phrase,
                    period: Period::Monthly,
                    from_date: Some(from_rel),
                    to_date: None,
                    auto_align_dates: true,
                    region_ids: opts.region_ids.clone(),
                    devices: opts.devices.clone(),
                },
                opts.no_cache,
            )
            .await
        {
            Ok((dyn_raw, _range, dyn_bill)) => Ok(Some((dyn_raw.results, dyn_bill))),
            Err(WordstatError::Validation(_)) => Ok(None),
            Err(err) => Err(err),
        }
    };

    let reg_fut = async {
        if !opts.include_regions {
            return Ok(None);
        }
        let reg_params = RegionsParams {
            phrase: opts.phrase.clone(),
            region_mode: RegionMode::All,
            devices: opts.devices.clone(),
        };
        let ((reg_raw, reg_bill), (tree, tree_bill)) = tokio::try_join!(
            client.regions(&reg_params, opts.no_cache),
            client.regions_tree(false),
        )?;
        Ok(Some((reg_raw, reg_bill, tree, tree_bill)))
    };

    let exact_fut = async {
        let Some((broad_q, quoted_q, exact_q, reuse_top_broad)) = exact_queries.as_ref() else {
            return Ok(None);
        };
        let make_params = |q: &str| TopRequestsParams {
            phrase: q.to_owned(),
            num_phrases: 1,
            region_ids: opts.region_ids.clone(),
            devices: opts.devices.clone(),
        };
        let p_quoted = make_params(quoted_q);
        let p_exact = make_params(exact_q);
        if *reuse_top_broad {
            let ((quoted_r, b2), (exact_r, b3)) = tokio::try_join!(
                client.top_requests(&p_quoted, opts.no_cache),
                client.top_requests(&p_exact, opts.no_cache),
            )?;
            Ok(Some((
                broad_q.clone(),
                None,
                quoted_q.clone(),
                quoted_r.total_count,
                exact_q.clone(),
                exact_r.total_count,
                vec![b2, b3],
            )))
        } else {
            let p_broad = make_params(broad_q);
            let ((broad_r, b1), (quoted_r, b2), (exact_r, b3)) = tokio::try_join!(
                client.top_requests(&p_broad, opts.no_cache),
                client.top_requests(&p_quoted, opts.no_cache),
                client.top_requests(&p_exact, opts.no_cache),
            )?;
            Ok(Some((
                broad_q.clone(),
                Some((broad_r.total_count, b1)),
                quoted_q.clone(),
                quoted_r.total_count,
                exact_q.clone(),
                exact_r.total_count,
                vec![b2, b3],
            )))
        }
    };

    let dev_fut = async {
        if !opts.include_devices {
            return Ok(None);
        }
        fetch_device_split(client, &opts.phrase, &opts.region_ids, opts.no_cache)
            .await
            .map(Some)
    };

    let ((top_raw, top_bill), dyn_out, reg_out, exact_out, dev_out) =
        tokio::try_join!(top_fut, dyn_fut, reg_fut, exact_fut, dev_fut)?;

    let mut billing_steps = vec![top_bill];
    let top_analysis = analyze_top(
        &top_raw,
        &AnalyzeOptions {
            base_phrase: opts.phrase.clone(),
            min_count: 0,
            dedupe: true,
            dedupe_order: false,
            exclude_tokens: opts.exclude_tokens.clone(),
            brand_tokens: Vec::new(),
        },
    );
    let clusters = cluster_phrases(&top_raw.results, &opts.phrase, 12);

    let (dynamics, dynamics_points) = if let Some((points, dyn_bill)) = dyn_out {
        billing_steps.push(dyn_bill);
        let analysis = analyze_dynamics(&points, Period::Monthly);
        (Some(analysis), points)
    } else {
        (None, Vec::new())
    };

    let regions = if let Some((reg_raw, reg_bill, tree, tree_bill)) = reg_out {
        billing_steps.push(reg_bill);
        billing_steps.push(tree_bill);
        let idx = RegionIndex::from_tree(&tree);
        let filter = (!opts.region_ids.is_empty()).then_some(opts.region_ids.as_slice());
        Some(enrich_regions(&reg_raw.results, &tree, &idx, filter, 15))
    } else {
        None
    };

    let frequency_tiers = if let Some((
        broad_q,
        broad_opt,
        quoted_q,
        quoted_count,
        exact_q,
        exact_count,
        tier_bills,
    )) = exact_out
    {
        let broad_count = if let Some((cnt, b1)) = broad_opt {
            billing_steps.push(b1);
            cnt
        } else {
            top_raw.total_count
        };
        billing_steps.extend(tier_bills);
        Some(build_frequency_tiers_summary(
            broad_q,
            broad_count,
            quoted_q,
            quoted_count,
            exact_q,
            exact_count,
            None,
        ))
    } else {
        None
    };

    let device_split = if let Some((split, dev_bills)) = dev_out {
        billing_steps.extend(dev_bills);
        Some(split)
    } else {
        None
    };

    let recommendations = derive_recommendations(
        &top_analysis,
        dynamics.as_ref(),
        regions.as_ref(),
        &clusters,
        frequency_tiers.as_ref(),
        device_split.as_ref(),
    );
    let billing = summarize_billing(billing_steps);
    let fetched_at = billing
        .steps
        .iter()
        .rev()
        .find_map(|s| s.fetched_at.clone());

    Ok(DemandReport {
        phrase: opts.phrase.clone(),
        region_ids: opts.region_ids.clone(),
        devices: opts
            .devices
            .iter()
            .map(|d| d.short_name().to_owned())
            .collect(),
        top: top_analysis,
        clusters,
        dynamics,
        dynamics_points,
        regions,
        frequency_tiers,
        device_split,
        recommendations,
        fetched_at,
        billing,
    })
}

pub(crate) fn strip_unsupported_dynamics_ops(phrase: &str) -> String {
    let cleaned: String = phrase
        .chars()
        .map(|c| {
            if matches!(c, '!' | '"' | '[' | ']' | '(' | ')' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    cleaned
        .split_whitespace()
        .filter(|tok| !(tok.starts_with('-') && tok.len() > 1))
        .collect::<Vec<_>>()
        .join(" ")
}

fn derive_recommendations(
    top: &TopAnalysis,
    dynamics: Option<&DynamicsAnalysis>,
    regions: Option<&EnrichedRegions>,
    clusters: &[PhraseCluster],
    tiers: Option<&FrequencyTiers>,
    devices: Option<&DeviceSplit>,
) -> Vec<String> {
    let mut recs = Vec::new();
    if top.noise_share_pct >= 10.0 && !top.minus_words_string.is_empty() {
        recs.push(format!(
            "Доля нецелевого трафика в выдаче {:.1}% ({} показов) — добавьте минус-слова перед запуском.",
            top.noise_share_pct,
            format_int(top.noise_demand)
        ));
    }
    if let Some(first_cluster) = clusters.first() {
        recs.push(format!(
            "Главный кластер спроса «{}» ({:.1}% выборки, {} показов) вынесите в отдельную группу объявлений.",
            first_cluster.name,
            first_cluster.share_pct,
            format_int(first_cluster.total_count)
        ));
    }
    if let Some(t) = tiers
        && t.inflation_ratio.is_some_and(|r| r >= 3.0)
    {
        recs.push(format!(
            "Базовый спрос раздут в {:.1} раза ({} против {} по «!»): планируйте бюджет от точной частотности.",
            t.inflation_ratio.unwrap_or(1.0),
            format_int(t.broad_count),
            format_int(t.exact_count)
        ));
    }
    if let Some(dev) = devices
        && dev.total_count > 0
    {
        recs.push(dev.verdict.clone());
    }
    if let Some(dyn_a) = dynamics {
        if dyn_a.seasonality_ratio.is_some_and(|r| r >= 1.5) {
            recs.push(format!(
                "Усильте бюджеты к пиковому периоду {} и снижайте ставки в спад {}.",
                dyn_a.max_date, dyn_a.min_date
            ));
        }
        if let Some(yoy) = dyn_a.yoy_change_pct
            && yoy.abs() >= 5.0
        {
            let dir = if yoy > 0.0 {
                "растёт"
            } else {
                "снижается"
            };
            recs.push(format!("Спрос год-к-году {dir} ({yoy:+.1}%)."));
        }
        if let (Some(py), Some(prior)) = (
            dyn_a.peak_yoy_change_pct,
            dyn_a.peak_yoy_prior_date.as_deref(),
        ) && py.abs() >= 50.0
        {
            recs.push(format!(
                "Сильная межгодовая волатильность пика: {} ({py:+.1}% к {prior}) — заложите погодный или событийный риск.",
                dyn_a.max_date
            ));
        }
    }
    if let Some(reg) = regions
        && let Some(hot) = reg.top_by_affinity.first()
    {
        recs.push(format!(
            "Наивысшая концентрация интереса в регионе «{}» (affinity {:.0}%, {} показов) — проверьте отдельный гео-таргетинг.",
            hot.region_name,
            hot.affinity_index,
            format_int(hot.count)
        ));
    }
    if let Some(assoc) = top
        .associations
        .iter()
        .find(|a| a.intent != IntentKind::Noise)
    {
        recs.push(format!(
            "Смежный спрос: «{}» ({} показов) — рассмотрите для допродажи или расширения семантики.",
            assoc.phrase,
            format_int(assoc.count)
        ));
    }
    recs
}

fn sanitize_mermaid_label(raw: &str) -> String {
    raw.replace(['"', '\n', '\r'], " ").trim().to_owned()
}

fn short_chart_date(raw: &str) -> String {
    let day = raw.split('T').next().unwrap_or(raw);
    if day.len() >= 7 {
        day[..7].to_owned()
    } else {
        day.to_owned()
    }
}

/// Renders [`DemandReport`] as concise Markdown with ready-to-render `mermaid` charts.
#[must_use]
pub fn render_report_markdown(report: &DemandReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Отчёт по спросу: `{}`\n", report.phrase);
    let _ = writeln!(out, "| Метрика | Значение |");
    let _ = writeln!(out, "| --- | ---: |");
    let _ = writeln!(
        out,
        "| Общий спрос (totalCount) | {} |",
        report.top.total_count
    );
    let _ = writeln!(
        out,
        "| Адресуемый спрос (топ) | {} |",
        report.top.addressable_demand
    );
    let _ = writeln!(
        out,
        "| Доля шума в топе | {:.1}% ({}) |",
        report.top.noise_share_pct, report.top.noise_demand
    );
    let _ = writeln!(
        out,
        "| Стоимость отчёта | {:.2} ₽ (API: {}, кэш: {}) |\n",
        report.billing.total_cost_rub, report.billing.api_calls, report.billing.cache_hits
    );

    if let Some(t) = &report.frequency_tiers {
        let _ = writeln!(out, "## Частотность: базовая vs точная\n");
        let _ = writeln!(out, "| Срез | Запрос | Показы | Доля базы |");
        let _ = writeln!(out, "| --- | --- | ---: | ---: |");
        let _ = writeln!(
            out,
            "| Базовая | `{}` | {} | 100.0% |",
            t.broad_query,
            format_int(t.broad_count)
        );
        let _ = writeln!(
            out,
            "| Фразовая `\"\"` | `{}` | {} | {:.1}% |",
            t.quoted_query,
            format_int(t.quoted_count),
            t.quoted_share_pct
        );
        let _ = writeln!(
            out,
            "| Точная `\"!\"` | `{}` | {} | {:.1}% |",
            t.exact_query,
            format_int(t.exact_count),
            t.exact_share_pct
        );
        if let (Some(sq), Some(sc), Some(sp)) = (
            &t.strict_order_query,
            t.strict_order_count,
            t.strict_order_share_pct,
        ) {
            let _ = writeln!(
                out,
                "| Порядок `\"[]\"` | `{sq}` | {} | {sp:.1}% |",
                format_int(sc)
            );
        }
        let _ = writeln!(out, "\n{}\n", t.verdict);
    }

    if let Some(dev) = &report.device_split {
        let _ = writeln!(out, "## Устройства (`desktop` / `phone` / `tablet`)\n");
        let _ = writeln!(out, "| Устройство | Показы | Доля |");
        let _ = writeln!(out, "| --- | ---: | ---: |");
        let _ = writeln!(
            out,
            "| Смартфоны (`phone`) | {} | {:.1}% |",
            format_int(dev.phone_count),
            dev.phone_pct
        );
        let _ = writeln!(
            out,
            "| Десктопы (`desktop`) | {} | {:.1}% |",
            format_int(dev.desktop_count),
            dev.desktop_pct
        );
        let _ = writeln!(
            out,
            "| Планшеты (`tablet`) | {} | {:.1}% |\n",
            format_int(dev.tablet_count),
            dev.tablet_pct
        );
        let _ = writeln!(out, "{}\n", dev.verdict);
    }

    if !report.clusters.is_empty() {
        let _ = writeln!(out, "## Кластеры спроса\n");
        let _ = writeln!(
            out,
            "| Кластер | Интент | Тип страницы | Показы | Доля | Фраз | Черновик заголовка |"
        );
        let _ = writeln!(out, "| --- | --- | --- | ---: | ---: | ---: | --- |");
        for c in report.clusters.iter().take(8) {
            let _ = writeln!(
                out,
                "| {} | {:?} | {} | {} | {:.1}% | {} | {} |",
                c.name,
                c.dominant_intent,
                c.suggested_page_type,
                c.total_count,
                c.share_pct,
                c.phrase_count,
                c.suggested_headline
            );
        }
        out.push('\n');
    }

    let clean_assocs: Vec<_> = report
        .top
        .associations
        .iter()
        .filter(|a| a.intent != IntentKind::Noise)
        .take(10)
        .collect();
    if !clean_assocs.is_empty() {
        let _ = writeln!(out, "## Смежный спрос и точки допродажи (`0 ₽`)\n");
        let _ = writeln!(out, "| Похожий запрос | Показы | Интент |");
        let _ = writeln!(out, "| --- | ---: | --- |");
        for a in clean_assocs {
            let _ = writeln!(
                out,
                "| {} | {} | {:?} |",
                a.phrase.replace('|', "\\|"),
                format_int(a.count),
                a.intent
            );
        }
        out.push('\n');
    }

    if !report.top.minus_words_string.is_empty() {
        let _ = writeln!(
            out,
            "## Минус-слова\n\n```text\n{}\n```\n",
            report.top.minus_words_string
        );
    }

    if let Some(dyn_a) = &report.dynamics {
        let _ = writeln!(out, "## Сезонность и тренд\n\n{}\n", dyn_a.verdict);
        if report.dynamics_points.len() >= 2 {
            let start = report.dynamics_points.len().saturating_sub(24);
            let slice = &report.dynamics_points[start..];
            let labels: Vec<String> = slice
                .iter()
                .map(|p| format!("\"{}\"", short_chart_date(&p.date)))
                .collect();
            let vals: Vec<String> = slice.iter().map(|p| p.count.to_string()).collect();
            let max_y = slice.iter().map(|p| p.count).max().unwrap_or(1).max(1);
            let _ = writeln!(out, "```mermaid");
            let _ = writeln!(out, "xychart-beta");
            let _ = writeln!(out, "    title \"Динамика спроса\"");
            let _ = writeln!(out, "    x-axis [{}]", labels.join(", "));
            let _ = writeln!(out, "    y-axis \"Показы\" 0 --> {max_y}");
            let _ = writeln!(out, "    line [{}]", vals.join(", "));
            let _ = writeln!(out, "```\n");
        }
    }

    if let Some(reg) = &report.regions
        && !reg.top_by_volume.is_empty()
    {
        let _ = writeln!(out, "## Топ регионов\n");
        let _ = writeln!(out, "| Регион | Показы | Доля | Affinity |");
        let _ = writeln!(out, "| --- | ---: | ---: | ---: |");
        for r in reg.top_by_volume.iter().take(10) {
            let _ = writeln!(
                out,
                "| {} ({}) | {} | {:.2}% | {:.0}% |",
                r.region_name, r.region_id, r.count, r.share, r.affinity_index
            );
        }
        if reg.top_by_volume.len() >= 2 {
            let top8: Vec<_> = reg.top_by_volume.iter().take(8).collect();
            let labels: Vec<String> = top8
                .iter()
                .map(|r| format!("\"{}\"", sanitize_mermaid_label(&r.region_name)))
                .collect();
            let vals: Vec<String> = top8.iter().map(|r| r.count.to_string()).collect();
            let max_y = top8.iter().map(|r| r.count).max().unwrap_or(1).max(1);
            let _ = writeln!(out, "\n```mermaid");
            let _ = writeln!(out, "xychart-beta");
            let _ = writeln!(out, "    title \"Спрос по регионам\"");
            let _ = writeln!(out, "    x-axis [{}]", labels.join(", "));
            let _ = writeln!(out, "    y-axis \"Показы\" 0 --> {max_y}");
            let _ = writeln!(out, "    bar [{}]", vals.join(", "));
            let _ = writeln!(out, "```");
        }
        out.push('\n');
    }

    if !report.recommendations.is_empty() {
        let _ = writeln!(out, "## Рекомендации\n");
        for rec in &report.recommendations {
            let _ = writeln!(out, "- {rec}");
        }
    }

    out
}

const fn html_verdict_label(label: VerdictLabel) -> (&'static str, &'static str) {
    match label {
        VerdictLabel::Rising => ("Растущий спрос", "badge-good"),
        VerdictLabel::Declining => ("Спад спроса", "badge-warn"),
        VerdictLabel::Seasonal => ("Сезонный спрос", "badge-blue"),
        VerdictLabel::Stable => ("Стабильный спрос", "badge-muted"),
        VerdictLabel::InsufficientData => ("Мало данных", "badge-muted"),
    }
}

const fn html_confidence_label(conf: VerdictConfidence) -> &'static str {
    match conf {
        VerdictConfidence::High => "уверенность: высокая",
        VerdictConfidence::Mid => "уверенность: средняя",
        VerdictConfidence::Low => "уверенность: низкая",
    }
}

const fn html_intent_badge(intent: IntentKind) -> (&'static str, &'static str) {
    match intent {
        IntentKind::Transactional => ("Транзакционный", "badge-good"),
        IntentKind::Commercial => ("Коммерческий", "badge-blue"),
        IntentKind::Informational => ("Информационный", "badge-muted"),
        IntentKind::Navigational => ("Навигационный", "badge-neutral"),
        IntentKind::Noise => ("Шум / нецелевой", "badge-warn"),
    }
}

fn format_fetched_at_ru(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((date_part, rest)) = trimmed.split_once('T') {
        let hhmm = rest.get(..5).unwrap_or(rest);
        return format!("{date_part} {hhmm} UTC");
    }
    trimmed.to_owned()
}

/// Renders [`DemandReport`] as a standalone, printable HTML report in the Resurf Minimalism style.
#[must_use]
pub fn render_report_html(report: &DemandReport) -> String {
    let phrase_esc = escape_xml(&report.phrase);
    let mut out = String::with_capacity(16384);
    out.push_str("<!DOCTYPE html>\n<html lang=\"ru\">\n<head>\n<meta charset=\"utf-8\" />\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n");
    let _ = writeln!(
        out,
        "<title>Отчёт по спросу: {phrase_esc} — yandex-wordstat-mcp</title>"
    );
    out.push_str(
        "<style>\
        :root{color-scheme:light;--bg:#f9f9f9;--surface:#f2f2f2;--surface-alt:#eaeaea;--card:#ffffff;--ink:#171717;--ink-secondary:#666666;--ink-muted:#8a8a8a;--border:rgba(0,0,0,0.07);--accent:#3b82f6;--font-sans:\"Onest\",-apple-system,BlinkMacSystemFont,\"SF Pro Text\",\"Segoe UI\",sans-serif;--font-mono:\"Geist Mono\",ui-monospace,\"SF Mono\",Menlo,monospace;}\
        *{box-sizing:border-box}\
        body{margin:0;padding:40px 24px 64px;background:var(--bg);color:var(--ink);font-family:var(--font-sans);font-size:14.5px;line-height:1.58;-webkit-font-smoothing:antialiased;}\
        main{max-width:960px;margin:0 auto;display:flex;flex-direction:column;gap:20px;}\
        .report-head{display:flex;flex-direction:column;gap:12px;padding-bottom:4px;}\
        .brand-row{display:flex;align-items:center;gap:8px;color:var(--ink);font-weight:600;font-size:13.5px;letter-spacing:-0.01em;}\
        .brand-sub{color:var(--ink-muted);font-weight:400;}\
        h1{margin:0;font-size:32px;font-weight:700;letter-spacing:-0.03em;line-height:1.15;}\
        .meta-pills{display:flex;flex-wrap:wrap;gap:8px;}\
        .pill{display:inline-flex;align-items:center;gap:6px;padding:4px 11px;border-radius:999px;background:var(--surface);border:1px solid var(--border);font-size:12.5px;color:var(--ink-secondary);font-family:var(--font-mono);}\
        .pill strong{color:var(--ink);font-weight:600;font-family:var(--font-sans);}\
        .card{background:var(--card);border:1px solid var(--border);border-radius:24px;padding:20px 22px;}\
        .sec-head{display:flex;flex-wrap:wrap;align-items:flex-start;justify-content:space-between;gap:12px;margin-bottom:14px;}\
        .sec-head h2{margin:0;font-size:19px;font-weight:650;letter-spacing:-0.02em;}\
        .sec-desc{margin:4px 0 0;color:var(--ink-secondary);font-size:13.5px;max-width:68ch;}\
        .badge-group{display:flex;flex-wrap:wrap;gap:6px;align-items:center;}\
        .badge{display:inline-flex;align-items:center;padding:3px 10px;border-radius:999px;font-size:12px;font-weight:500;white-space:nowrap;border:1px solid transparent;}\
        .badge-blue{background:rgba(59,130,246,0.1);color:#1d4ed8;border-color:rgba(59,130,246,0.18);}\
        .badge-good{background:rgba(22,163,74,0.1);color:#15803d;border-color:rgba(22,163,74,0.18);}\
        .badge-warn{background:rgba(220,38,38,0.09);color:#b91c1c;border-color:rgba(220,38,38,0.16);}\
        .badge-muted{background:var(--surface);color:var(--ink-secondary);border-color:var(--border);}\
        .badge-neutral{background:var(--surface-alt);color:var(--ink);border-color:var(--border);}\
        .verdict-summary{margin:0 0 16px;padding:12px 14px;border-radius:10px;background:var(--surface);font-size:14px;color:var(--ink);}\
        .action-list{list-style:none;margin:0;padding:0;display:flex;flex-direction:column;gap:10px;}\
        .action-list li{display:flex;align-items:flex-start;gap:12px;font-size:14px;color:var(--ink);}\
        .step-num{flex:0 0 24px;height:24px;border-radius:999px;background:var(--surface);border:1px solid var(--border);display:inline-flex;align-items:center;justify-content:center;font-family:var(--font-mono);font-size:12px;font-weight:600;color:var(--ink);margin-top:1px;}\
        .kpi-grid{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px;}\
        .kpi{background:var(--surface);border:1px solid var(--border);border-radius:18px;padding:16px 18px;display:flex;flex-direction:column;gap:4px;}\
        .kpi-label{font-size:12.5px;color:var(--ink-secondary);font-weight:500;}\
        .kpi-val{font-size:24px;font-weight:700;letter-spacing:-0.03em;font-variant-numeric:tabular-nums;color:var(--ink);}\
        .kpi-hint{font-size:12px;line-height:1.4;color:var(--ink-muted);margin-top:2px;}\
        .chart-wrap{margin:8px 0 0;width:100%;overflow:hidden;}\
        .chart-wrap svg{width:100%;height:auto;display:block;}\
        .dev-bar{display:flex;height:10px;border-radius:999px;overflow:hidden;background:var(--surface);margin:0 0 16px;gap:2px;}\
        .dev-seg-phone{background:var(--accent);}.dev-seg-desk{background:var(--ink);}.dev-seg-tab{background:#a3a3a3;}\
        .table-wrap{overflow-x:auto;border:1px solid var(--border);border-radius:10px;margin-top:12px;}\
        table{width:100%;border-collapse:collapse;font-size:13.5px;background:var(--card);}\
        th,td{padding:10px 14px;border-bottom:1px solid var(--border);text-align:left;vertical-align:top;}\
        tr:last-child td{border-bottom:0;}\
        th{background:var(--surface);font-weight:600;font-size:12px;color:var(--ink-secondary);letter-spacing:0.01em;}\
        td.num,th.num{text-align:right;white-space:nowrap;font-variant-numeric:tabular-nums;font-family:var(--font-mono);font-size:13px;}\
        td code{font-family:var(--font-mono);font-size:12.5px;background:var(--surface);padding:2px 6px;border-radius:5px;}\
        .footnote{margin:12px 0 0;font-size:13.5px;color:var(--ink-secondary);}\
        .term-window{border-radius:10px;overflow:hidden;background:#16171a;color:#f4f4f5;margin-top:12px;border:1px solid rgba(255,255,255,0.08);}\
        .term-head{display:flex;align-items:center;justify-content:space-between;padding:9px 14px;border-bottom:1px solid rgba(255,255,255,0.08);font-family:var(--font-mono);font-size:12px;color:rgba(255,255,255,0.58);}\
        .term-pre{margin:0;padding:14px 16px;font-family:var(--font-mono);font-size:12.5px;line-height:1.65;white-space:pre-wrap;word-break:break-word;}\
        .calc-presets{display:flex;flex-wrap:wrap;gap:6px;margin-bottom:14px;}\
        .calc-preset{appearance:none;border:1px solid var(--border);background:var(--surface);color:var(--ink-secondary);padding:4px 11px;border-radius:999px;font-size:12px;font-weight:500;cursor:pointer;font-family:inherit;transition:background .15s,color .15s,border-color .15s;}\
        .calc-preset:hover{color:var(--ink);border-color:rgba(0,0,0,0.16);}\
        .calc-preset.is-on{background:var(--ink);color:#fff;border-color:var(--ink);}\
        .calc-inputs{display:grid;grid-template-columns:repeat(5,minmax(0,1fr));gap:10px;margin-bottom:12px;}\
        .calc-field{display:flex;flex-direction:column;gap:4px;background:var(--surface);border:1px solid var(--border);border-radius:10px;padding:10px 12px;}\
        .calc-field label{font-size:11.5px;color:var(--ink-secondary);font-weight:500;}\
        .calc-field input{width:100%;border:0;background:transparent;font-family:var(--font-mono);font-size:15px;font-weight:600;color:var(--ink);outline:none;padding:0;}\
        .calc-field:focus-within{border-color:var(--accent);background:#fff;}\
        .calc-outputs{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px;}\
        .calc-out{background:var(--surface);border:1px solid var(--border);border-radius:10px;padding:12px 14px;}\
        .calc-out-label{font-size:11.5px;color:var(--ink-secondary);}\
        .calc-out-val{font-size:18px;font-weight:700;font-variant-numeric:tabular-nums;font-family:var(--font-mono);color:var(--ink);margin-top:2px;}\
        .glossary-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px 18px;margin-top:10px;}\
        .glossary-item{padding:10px 12px;border-radius:10px;background:var(--surface);font-size:13px;color:var(--ink-secondary);}\
        .glossary-item strong{display:block;color:var(--ink);font-size:13px;margin-bottom:2px;}\
        @media (max-width:780px){.kpi-grid,.glossary-grid,.calc-inputs,.calc-outputs{grid-template-columns:repeat(2,minmax(0,1fr));}}\
        @media (max-width:520px){body{padding:20px 14px;}.kpi-grid,.glossary-grid,.calc-inputs,.calc-outputs{grid-template-columns:1fr;}}\
        @media print{body{background:#fff;padding:0;font-size:12.5px;}.card{break-inside:avoid;border-color:#e5e7eb;}.calc-presets{display:none;}.kpi,.term-window,.glossary-item,.calc-field,.calc-out{break-inside:avoid;}}\
        </style>\n</head>\n<body>\n<main>\n",
    );

    // Header
    out.push_str("<header class=\"report-head\">\n");
    out.push_str(
        "  <div class=\"brand-row\">\
        <svg width=\"18\" height=\"18\" viewBox=\"0 0 32 32\" fill=\"none\" aria-hidden=\"true\">\
        <path d=\"M6 13.4Q16.5 11.8 26 5.4\" stroke=\"currentColor\" stroke-width=\"4.3\" stroke-linecap=\"round\"/>\
        <line x1=\"6\" y1=\"22.2\" x2=\"6\" y2=\"26.4\" stroke=\"currentColor\" stroke-width=\"4.3\" stroke-linecap=\"round\"/>\
        <line x1=\"16\" y1=\"19.5\" x2=\"16\" y2=\"26.4\" stroke=\"currentColor\" stroke-width=\"4.3\" stroke-linecap=\"round\"/>\
        <line x1=\"26\" y1=\"14.2\" x2=\"26\" y2=\"26.4\" stroke=\"currentColor\" stroke-width=\"4.3\" stroke-linecap=\"round\"/>\
        </svg>\
        <span>yandex-wordstat-mcp</span>\
        <span class=\"brand-sub\">· Консультационный отчёт</span>\
        </div>\n",
    );
    let _ = writeln!(out, "  <h1>Отчёт по спросу: «{phrase_esc}»</h1>");
    out.push_str("  <div class=\"meta-pills\">\n");
    let _ = writeln!(
        out,
        "    <span class=\"pill\"><strong>Стоимость:</strong> {:.2} ₽ (API: {}, кэш: {})</span>",
        report.billing.total_cost_rub, report.billing.api_calls, report.billing.cache_hits
    );
    if let Some(fetched) = &report.fetched_at {
        let _ = writeln!(
            out,
            "    <span class=\"pill\"><strong>Актуальность:</strong> {}</span>",
            escape_xml(&format_fetched_at_ru(fetched))
        );
    }
    let reg_meta = if report.region_ids.is_empty() {
        "Все регионы".to_owned()
    } else {
        format!("ID: {}", report.region_ids.join(", "))
    };
    let _ = writeln!(
        out,
        "    <span class=\"pill\"><strong>География:</strong> {}</span>",
        escape_xml(&reg_meta)
    );
    out.push_str("  </div>\n</header>\n");

    // Verdict card
    if report.dynamics.is_some() || !report.recommendations.is_empty() {
        out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Вердикт и что делать</h2>\n      <p class=\"sec-desc\">Главные выводы и практические действия для рекламы, контента и SEO.</p>\n    </div>\n");
        if let Some(d) = &report.dynamics {
            let (v_ru, v_cls) = html_verdict_label(d.structured_verdict.label);
            let conf_ru = html_confidence_label(d.structured_verdict.confidence);
            out.push_str("    <div class=\"badge-group\">\n");
            let _ = writeln!(out, "      <span class=\"badge {v_cls}\">{v_ru}</span>");
            let _ = writeln!(
                out,
                "      <span class=\"badge badge-muted\">{conf_ru}</span>"
            );
            if let Some(mom) = d.mom_change_pct {
                let _ = writeln!(out, "      <span class=\"pill\">MoM {mom:+.1}%</span>");
            }
            if let Some(yoy) = d.yoy_change_pct {
                let _ = writeln!(out, "      <span class=\"pill\">YoY {yoy:+.1}%</span>");
            }
            if let Some(py) = d.peak_yoy_change_pct {
                let cls = if py.abs() >= 50.0 {
                    "badge badge-warn"
                } else {
                    "badge badge-muted"
                };
                let _ = writeln!(out, "      <span class=\"{cls}\">Пик YoY {py:+.1}%</span>");
            }
            out.push_str("    </div>\n");
        }
        out.push_str("  </div>\n");
        if let Some(d) = &report.dynamics {
            let _ = writeln!(
                out,
                "  <p class=\"verdict-summary\">{}</p>",
                escape_xml(&d.verdict)
            );
        }
        if !report.recommendations.is_empty() {
            out.push_str("  <ol class=\"action-list\">\n");
            for (idx, rec) in report.recommendations.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "    <li><span class=\"step-num\">{}</span><span>{}</span></li>",
                    idx + 1,
                    escape_xml(rec)
                );
            }
            out.push_str("  </ol>\n");
        }
        out.push_str("</section>\n");
    }

    // 4 KPI Bento tiles with plain-Russian explanations
    out.push_str("<section class=\"kpi-grid\">\n");
    for (label, val, hint) in [
        (
            "Общий спрос (30 д.)",
            format_int(report.top.total_count),
            "Все показы фразы за месяц, включая шлейфы и любые словоформы",
        ),
        (
            "Адресуемый спрос (топ)",
            format_int(report.top.addressable_demand),
            "Сумма показов по целевым фразам из топа после очистки от мусора",
        ),
        (
            "Шум в топе",
            format!(
                "{:.1}% · {}",
                report.top.noise_share_pct,
                format_int(report.top.noise_demand)
            ),
            "Доля нецелевых запросов (бесплатно, своими руками, б/у, рефераты)",
        ),
        (
            "Кластеры намерений",
            report.clusters.len().to_string(),
            "Группы запросов для отдельных посадочных страниц и рекламных групп",
        ),
    ] {
        let _ = writeln!(
            out,
            "  <div class=\"kpi\"><div class=\"kpi-label\">{}</div><div class=\"kpi-val\">{}</div><div class=\"kpi-hint\">{}</div></div>",
            escape_xml(label),
            escape_xml(&val),
            escape_xml(hint)
        );
    }
    out.push_str("</section>\n");

    // Demand dynamics chart (charts-rs)
    if !report.dynamics_points.is_empty() {
        let svg = render_dynamics_svg_embedded(&report.dynamics_points);
        out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Динамика спроса</h2>\n      <p class=\"sec-desc\">Сезонность показывает, во сколько раз пиковый месяц выше самого слабого; MoM — сдвиг за последний месяц, YoY — рост или спад год к году.</p>\n    </div>\n");
        if let Some(d) = &report.dynamics {
            out.push_str("    <div class=\"badge-group\">\n");
            if let Some(r) = d.seasonality_ratio {
                let _ = writeln!(out, "      <span class=\"pill\">Сезонность {r:.2}x</span>");
            }
            if let Some(mom) = d.mom_change_pct {
                let _ = writeln!(out, "      <span class=\"pill\">MoM {mom:+.1}%</span>");
            }
            if let Some(yoy) = d.yoy_change_pct {
                let _ = writeln!(out, "      <span class=\"pill\">YoY {yoy:+.1}%</span>");
            }
            if let Some(py) = d.peak_yoy_change_pct {
                let cls = if py.abs() >= 50.0 {
                    "badge badge-warn"
                } else {
                    "badge badge-muted"
                };
                let _ = writeln!(out, "      <span class=\"{cls}\">Пик YoY {py:+.1}%</span>");
            }
            out.push_str("    </div>\n");
        }
        out.push_str("  </div>\n  <div class=\"chart-wrap\">\n");
        out.push_str(&svg);
        out.push_str("  </div>\n</section>\n");
    }

    // Frequency tiers ("Матрёшка")
    if let Some(t) = &report.frequency_tiers {
        out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Матрёшка частотности</h2>\n      <p class=\"sec-desc\">Сравнение широкого спроса и точных операторов: показывает, какая доля показов приходится именно на ваш запрос без лишних хвостов и других падежей.</p>\n    </div>\n");
        if let Some(ratio) = t.inflation_ratio {
            let _ = writeln!(
                out,
                "    <span class=\"badge badge-blue\">Раздутие в {ratio:.1} раза</span>"
            );
        }
        out.push_str("  </div>\n  <div class=\"table-wrap\"><table><thead><tr><th>Срез</th><th>Запрос</th><th>Что измеряет</th><th class=\"num\">Показы</th><th class=\"num\">Доля базы</th></tr></thead><tbody>\n");
        let _ = writeln!(
            out,
            "<tr><td><strong>Базовая</strong></td><td><code>{}</code></td><td>Все словоформы и вложенные хвосты</td><td class=\"num\">{}</td><td class=\"num\">100.0%</td></tr>",
            escape_xml(&t.broad_query),
            escape_xml(&format_int(t.broad_count))
        );
        let _ = writeln!(
            out,
            "<tr><td><strong>Фразовая</strong></td><td><code>{}</code></td><td>Ровно эти слова без лишних хвостов</td><td class=\"num\">{}</td><td class=\"num\">{:.1}%</td></tr>",
            escape_xml(&t.quoted_query),
            escape_xml(&format_int(t.quoted_count)),
            t.quoted_share_pct
        );
        let _ = writeln!(
            out,
            "<tr><td><strong>Точная «!»</strong></td><td><code>{}</code></td><td>Строго эта словоформа (падеж и число)</td><td class=\"num\">{}</td><td class=\"num\">{:.1}%</td></tr>",
            escape_xml(&t.exact_query),
            escape_xml(&format_int(t.exact_count)),
            t.exact_share_pct
        );
        if let (Some(sq), Some(sc), Some(sp)) = (
            &t.strict_order_query,
            t.strict_order_count,
            t.strict_order_share_pct,
        ) {
            let _ = writeln!(
                out,
                "<tr><td><strong>Порядок «[! ]»</strong></td><td><code>{}</code></td><td>Точная словоформа + фиксированный порядок слов</td><td class=\"num\">{}</td><td class=\"num\">{sp:.1}%</td></tr>",
                escape_xml(sq),
                escape_xml(&format_int(sc))
            );
        }
        let _ = writeln!(
            out,
            "</tbody></table></div>\n  <p class=\"footnote\">{}</p>\n</section>",
            escape_xml(&t.verdict)
        );
    }

    // Device split
    if let Some(dev) = &report.device_split {
        out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Срез по устройствам</h2>\n      <p class=\"sec-desc\">Соотношение показов со смартфонов, ПК и планшетов за 30 дней — помогает правильно выбрать формат посадочной страницы.</p>\n    </div>\n  </div>\n");
        let _ = writeln!(
            out,
            "  <div class=\"dev-bar\" aria-hidden=\"true\"><div class=\"dev-seg-phone\" style=\"width:{:.1}%\"></div><div class=\"dev-seg-desk\" style=\"width:{:.1}%\"></div><div class=\"dev-seg-tab\" style=\"width:{:.1}%\"></div></div>",
            dev.phone_pct, dev.desktop_pct, dev.tablet_pct
        );
        out.push_str("  <div class=\"table-wrap\"><table><thead><tr><th>Устройство</th><th class=\"num\">Показы</th><th class=\"num\">Доля</th></tr></thead><tbody>\n");
        for (name, count, pct) in [
            ("Смартфоны (phone)", dev.phone_count, dev.phone_pct),
            ("Десктопы (desktop)", dev.desktop_count, dev.desktop_pct),
            ("Планшеты (tablet)", dev.tablet_count, dev.tablet_pct),
        ] {
            let _ = writeln!(
                out,
                "<tr><td>{name}</td><td class=\"num\">{}</td><td class=\"num\">{pct:.1}%</td></tr>",
                escape_xml(&format_int(count))
            );
        }
        let _ = writeln!(
            out,
            "</tbody></table></div>\n  <p class=\"footnote\">{}</p>\n</section>",
            escape_xml(&dev.verdict)
        );
    }

    // Clusters mapped to page types
    if !report.clusters.is_empty() {
        out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Карта кластеров и посадочных страниц</h2>\n      <p class=\"sec-desc\">Автоматическая группировка запросов по модификаторам (0 ₽): тип намерения и рекомендуемый формат страницы под каждую группу.</p>\n    </div>\n  </div>\n  <div class=\"table-wrap\"><table><thead><tr><th>Кластер</th><th>Намерение</th><th>Тип страницы</th><th class=\"num\">Показы</th><th class=\"num\">Доля</th><th>Черновик заголовка</th></tr></thead><tbody>\n");
        for c in report.clusters.iter().take(12) {
            let (int_ru, int_cls) = html_intent_badge(c.dominant_intent);
            let _ = writeln!(
                out,
                "<tr><td><strong>{}</strong></td><td><span class=\"badge {int_cls}\">{int_ru}</span></td><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{:.1}%</td><td>{}</td></tr>",
                escape_xml(&c.name),
                escape_xml(&c.suggested_page_type),
                escape_xml(&format_int(c.total_count)),
                c.share_pct,
                escape_xml(&c.suggested_headline)
            );
        }
        out.push_str("</tbody></table></div>\n</section>\n");
    }

    // Regions (charts-rs horizontal bar chart + table)
    if let Some(reg) = &report.regions
        && !reg.top_by_volume.is_empty()
    {
        out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Региональный спрос</h2>\n      <p class=\"sec-desc\">Где ищут чаще всего. Индекс интереса (Affinity): 100% — средний уровень по стране, выше 130% — заметно повышенный локальный спрос относительно населения региона.</p>\n    </div>\n  </div>\n");
        let bar_items: Vec<_> = reg.top_by_volume.iter().take(8).collect();
        if bar_items.len() >= 2 {
            let labels: Vec<String> = bar_items.iter().map(|r| r.region_name.clone()).collect();
            let vals: Vec<f32> = bar_items.iter().map(|r| r.count as f32).collect();
            let reg_svg = render_horizontal_bars_svg(&labels, &vals);
            if !reg_svg.is_empty() {
                out.push_str("  <div class=\"chart-wrap\">\n");
                out.push_str(&reg_svg);
                out.push_str("  </div>\n");
            }
        }
        out.push_str("  <div class=\"table-wrap\"><table><thead><tr><th>Регион</th><th class=\"num\">Показы</th><th class=\"num\">Доля от всех</th><th class=\"num\">Индекс интереса (Affinity)</th></tr></thead><tbody>\n");
        for r in reg.top_by_volume.iter().take(12) {
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{:.2}%</td><td class=\"num\">{:.0}%</td></tr>",
                escape_xml(&r.region_name),
                escape_xml(&format_int(r.count)),
                r.share,
                r.affinity_index
            );
        }
        out.push_str("</tbody></table></div>\n</section>\n");
    }

    // Associations
    let clean_assocs: Vec<_> = report
        .top
        .associations
        .iter()
        .filter(|a| a.intent != IntentKind::Noise)
        .take(10)
        .collect();
    if !clean_assocs.is_empty() {
        out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Смежный спрос и точки допродажи (0 ₽)</h2>\n      <p class=\"sec-desc\">Похожие темы из правой колонки Вордстата (associations) — показывают, какие смежные товары или услуги ищут вместе с вашей темой.</p>\n    </div>\n  </div>\n  <div class=\"table-wrap\"><table><thead><tr><th>Похожий запрос</th><th class=\"num\">Показы</th><th>Намерение</th></tr></thead><tbody>\n");
        for a in clean_assocs {
            let (int_ru, int_cls) = html_intent_badge(a.intent);
            let _ = writeln!(
                out,
                "<tr><td>{}</td><td class=\"num\">{}</td><td><span class=\"badge {int_cls}\">{int_ru}</span></td></tr>",
                escape_xml(&a.phrase),
                escape_xml(&format_int(a.count))
            );
        }
        out.push_str("</tbody></table></div>\n</section>\n");
    }

    // Negative words block
    if !report.top.minus_words_string.is_empty() {
        let word_count = report.top.minus_words.len();
        let _ = writeln!(
            out,
            "<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Минус-слова для Яндекс Директа</h2>\n      <p class=\"sec-desc\">Автоматически отобранные стоп-слова (бесплатно, б/у, ремонт, инструкции) — вставьте в кампанию на поиске, чтобы отсечь нецелевые клики.</p>\n    </div>\n  </div>\n  <div class=\"term-window\">\n    <div class=\"term-head\"><span>Список для вставки · {word_count} {}</span><span>0 ₽ оффлайн</span></div>\n    <pre class=\"term-pre\">{}</pre>\n  </div>\n</section>",
            plural_ru_words(word_count),
            escape_xml(&report.top.minus_words_string)
        );
    }

    // Offline interactive funnel & budget calculator
    render_funnel_calculator_section(report, &mut out);

    // Metrics glossary (12 items / 6x2)
    out.push_str("<section class=\"card\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Словарь метрик</h2>\n      <p class=\"sec-desc\">Краткая расшифровка терминов, использованных в этом отчёте.</p>\n    </div>\n  </div>\n  <div class=\"glossary-grid\">\n");
    for (term, desc) in [
        (
            "Общий спрос (totalCount)",
            "Все поисковые запросы в Яндексе с вашей фразой за 30 дней, включая любые окончания и добавленные слова.",
        ),
        (
            "Адресуемый спрос",
            "Показы по очищенным коммерческим и информационным фразам из топа выдачи (за вычетом выявленного шума).",
        ),
        (
            "Шум в топе",
            "Запросы с нецелевыми маркерами: бесплатно, скачать, своими руками, б/у, авито, вакансия, реферат.",
        ),
        (
            "Матрёшка частотности",
            "Три-четыре среза спроса от широкой фразы до точных операторов «\"!...\"» и «\"[!...]\"» — показывает реальное ядро без шлейфа.",
        ),
        (
            "Сезонность (x)",
            "Отношение самого высокого месяца к самому низкому: 2.0x означает, что спрос на пике вдвое выше, чем в спаде.",
        ),
        (
            "MoM и YoY",
            "MoM — изменение последнего месяца к предыдущему; YoY — изменение того же месяца к прошлому году.",
        ),
        (
            "Пик YoY (волатильность)",
            "Сравнение самого сильного месяца с тем же месяцем год назад — выявляет погодные или событийные всплески.",
        ),
        (
            "Индекс интереса (Affinity)",
            "Доля фразы в регионе относительно средней доли по стране: 100% — норма, от 130% и выше — высокий локальный интерес.",
        ),
        (
            "Интент и тип страницы",
            "Намерение пользователя (купить, выбрать, узнать, найти бренд) и подходящий формат посадочной под кластер.",
        ),
        (
            "Смежный спрос (associations)",
            "Блок «что ещё искали люди» (правая колонка Вордстата) — приходит вместе с основным запросом за 0 ₽.",
        ),
        (
            "Минус-слова",
            "Токены из нецелевых фраз, отформатированные с префиксом «-» для быстрой вставки в Яндекс Директ.",
        ),
        (
            "CPL и ROAS",
            "CPL — стоимость одной заявки из рекламы; ROAS — отношение прогнозируемой выручки к рекламному бюджету.",
        ),
    ] {
        let _ = writeln!(
            out,
            "    <div class=\"glossary-item\"><strong>{}</strong>{}</div>",
            escape_xml(term),
            escape_xml(desc)
        );
    }
    out.push_str("  </div>\n</section>\n");

    out.push_str("</main>\n");
    out.push_str(FUNNEL_CALC_SCRIPT);
    out.push_str("</body>\n</html>\n");
    out
}

const fn plural_ru_words(n: usize) -> &'static str {
    let m100 = n % 100;
    if m100 >= 11 && m100 <= 14 {
        "слов"
    } else {
        match n % 10 {
            1 => "слово",
            2..=4 => "слова",
            _ => "слов",
        }
    }
}

const FUNNEL_CALC_SCRIPT: &str = "\
<script>\
(function(){\
var r=document.getElementById('funnel-calc');if(!r)return;\
var gi=function(id){return document.getElementById(id);};\
var f=function(n){return Math.round(n).toString().replace(/\\B(?=(\\d{3})+(?!\\d))/g,' ');};\
function recalc(){\
var im=Math.max(0,parseFloat(gi('fc-impr').value)||0);\
var ctr=Math.max(0,parseFloat(gi('fc-ctr').value)||0);\
var cr=Math.max(0,parseFloat(gi('fc-cr').value)||0);\
var chk=Math.max(0,parseFloat(gi('fc-check').value)||0);\
var cpc=Math.max(0,parseFloat(gi('fc-cpc').value)||0);\
var cl=Math.round(im*(ctr/100));\
var ld=cl*(cr/100);\
var rev=Math.round(ld*chk);\
var bud=Math.round(cl*cpc);\
gi('fc-clicks').textContent=f(cl);\
gi('fc-leads').textContent=ld>=10?f(ld):ld.toFixed(1).replace(/\\.0$/,'');\
gi('fc-rev').textContent=f(rev)+' ₽';\
gi('fc-budget').textContent=f(bud)+' ₽';\
gi('fc-cpl').textContent=ld>0?f(bud/ld)+' ₽':'—';\
gi('fc-roas').textContent=bud>0?(rev/bud).toFixed(1)+'x':'—';\
}\
var ps=r.querySelectorAll('.calc-preset');\
for(var i=0;i<ps.length;i++){\
ps[i].addEventListener('click',function(){\
for(var j=0;j<ps.length;j++)ps[j].classList.remove('is-on');\
this.classList.add('is-on');\
gi('fc-impr').value=this.getAttribute('data-impr')||'0';\
recalc();\
});\
}\
['fc-impr','fc-ctr','fc-cr','fc-check','fc-cpc'].forEach(function(id){\
var el=gi(id);if(el)el.addEventListener('input',recalc);\
});\
})();\
</script>\n";

fn render_funnel_calculator_section(report: &DemandReport, out: &mut String) {
    let default_impr = report
        .frequency_tiers
        .as_ref()
        .map(|t| t.exact_count)
        .filter(|&c| c > 0)
        .or_else(|| (report.top.addressable_demand > 0).then_some(report.top.addressable_demand))
        .unwrap_or(report.top.total_count)
        .max(0);

    let mut presets: Vec<(&str, i64)> = Vec::new();
    if let Some(t) = &report.frequency_tiers {
        if let Some(sc) = t.strict_order_count
            && sc > 0
        {
            presets.push(("Точный «[!]»", sc));
        }
        if t.exact_count > 0 {
            presets.push(("Точный «!»", t.exact_count));
        }
    }
    if report.top.addressable_demand > 0 {
        presets.push(("Адресуемый", report.top.addressable_demand));
    }
    if let Some(d) = &report.dynamics
        && d.max_count > 0
    {
        presets.push(("Пик динамики", d.max_count));
    }
    if report.top.total_count > 0 {
        presets.push(("Общий", report.top.total_count));
    }

    let ctr = 8.0_f64;
    let cr = 5.0_f64;
    let avg_check = 15_000.0_f64;
    let cpc = 45.0_f64;
    let clicks = (default_impr as f64 * (ctr / 100.0)).round() as i64;
    let leads = clicks as f64 * (cr / 100.0);
    let rev = (leads * avg_check).round() as i64;
    let budget = (clicks as f64 * cpc).round() as i64;
    let leads_str = if leads >= 10.0 {
        format_int(leads.round() as i64)
    } else {
        format!("{leads:.1}").trim_end_matches(".0").to_owned()
    };
    let cpl_str = if leads > 0.0 {
        format!("{} ₽", format_int((budget as f64 / leads).round() as i64))
    } else {
        "—".to_owned()
    };
    let roas_str = if budget > 0 {
        format!("{:.1}x", rev as f64 / budget as f64)
    } else {
        "—".to_owned()
    };

    out.push_str("<section class=\"card\" id=\"funnel-calc\">\n  <div class=\"sec-head\">\n    <div>\n      <h2>Калькулятор трафика и выручки (0 ₽)</h2>\n      <p class=\"sec-desc\">Локальный расчёт воронки на основе замеров Вордстата: выберите базовый срез показов и скорректируйте предположения под вашу нишу.</p>\n    </div>\n    <span class=\"pill\">Оффлайн · JS</span>\n  </div>\n");
    if !presets.is_empty() {
        out.push_str("  <div class=\"calc-presets\">\n");
        let mut active_set = false;
        for (label, val) in presets {
            let is_on = !active_set && val == default_impr;
            if is_on {
                active_set = true;
            }
            let cls = if is_on {
                "calc-preset is-on"
            } else {
                "calc-preset"
            };
            let _ = writeln!(
                out,
                "    <button type=\"button\" class=\"{cls}\" data-impr=\"{val}\">{}: {}</button>",
                escape_xml(label),
                escape_xml(&format_int(val))
            );
        }
        out.push_str("  </div>\n");
    }
    let _ = writeln!(
        out,
        "  <div class=\"calc-inputs\">\n\
        <div class=\"calc-field\"><label for=\"fc-impr\">Показы / мес</label><input id=\"fc-impr\" type=\"number\" min=\"0\" step=\"100\" value=\"{default_impr}\" /></div>\n\
        <div class=\"calc-field\"><label for=\"fc-ctr\">CTR (%)</label><input id=\"fc-ctr\" type=\"number\" min=\"0\" max=\"100\" step=\"0.5\" value=\"8.0\" /></div>\n\
        <div class=\"calc-field\"><label for=\"fc-cr\">Конверсия CR (%)</label><input id=\"fc-cr\" type=\"number\" min=\"0\" max=\"100\" step=\"0.5\" value=\"5.0\" /></div>\n\
        <div class=\"calc-field\"><label for=\"fc-check\">Средний чек (₽)</label><input id=\"fc-check\" type=\"number\" min=\"0\" step=\"500\" value=\"15000\" /></div>\n\
        <div class=\"calc-field\"><label for=\"fc-cpc\">Цена клика CPC (₽)</label><input id=\"fc-cpc\" type=\"number\" min=\"0\" step=\"5\" value=\"45\" /></div>\n\
        </div>"
    );
    let _ = writeln!(
        out,
        "  <div class=\"calc-outputs\">\n\
        <div class=\"calc-out\"><div class=\"calc-out-label\">Клики / мес</div><div class=\"calc-out-val\" id=\"fc-clicks\">{}</div></div>\n\
        <div class=\"calc-out\"><div class=\"calc-out-label\">Заявки / мес</div><div class=\"calc-out-val\" id=\"fc-leads\">{leads_str}</div></div>\n\
        <div class=\"calc-out\"><div class=\"calc-out-label\">Прогноз выручки</div><div class=\"calc-out-val\" id=\"fc-rev\">{} ₽</div></div>\n\
        <div class=\"calc-out\"><div class=\"calc-out-label\">Бюджет на клики</div><div class=\"calc-out-val\" id=\"fc-budget\">{} ₽</div></div>\n\
        <div class=\"calc-out\"><div class=\"calc-out-label\">Цена заявки (CPL)</div><div class=\"calc-out-val\" id=\"fc-cpl\">{cpl_str}</div></div>\n\
        <div class=\"calc-out\"><div class=\"calc-out-label\">Окупаемость (ROAS)</div><div class=\"calc-out-val\" id=\"fc-roas\">{roas_str}</div></div>\n\
        </div>",
        escape_xml(&format_int(clicks)),
        escape_xml(&format_int(rev)),
        escape_xml(&format_int(budget)),
    );
    out.push_str("  <p class=\"footnote\">Расчёт полностью локальный (0 ₽): CTR, конверсия сайта, средний чек и CPC — ориентировочные допущения, подставьте фактические показатели из Яндекс Директа и CRM.</p>\n</section>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::{
        AnalyzedPhrase, EnrichedRegionRow, IntentBreakdown, MinusWordCandidate, StructuredVerdict,
        VerdictConfidence, VerdictLabel,
    };

    #[test]
    fn renders_concise_markdown_report_mermaid_and_compare() {
        assert_eq!(
            strip_unsupported_dynamics_ops("\"купить !авто\" -бесплатно"),
            "купить авто"
        );
        let (b, q, ex) = build_frequency_tier_queries("\"купить !кофемашину\" -бу").expect("tiers");
        assert_eq!(b, "купить кофемашину");
        assert_eq!(q, "\"купить кофемашину\"");
        assert_eq!(ex, "\"!купить !кофемашину\"");
        assert_eq!(
            build_strict_order_query("\"купить !кофемашину\" -бу").expect("strict"),
            "\"[!купить !кофемашину]\""
        );
        assert!(build_frequency_tier_queries("-бесплатно").is_err());
        assert!(build_strict_order_query("-бесплатно").is_err());

        let top = TopAnalysis {
            total_count: 1000,
            addressable_demand: 800,
            raw_results_sum: 950,
            noise_demand: 150,
            noise_share_pct: 15.8,
            clean_phrases: vec![],
            noise_phrases: vec![],
            associations: vec![AnalyzedPhrase {
                phrase: "фильтр для кофемашины".into(),
                count: 120,
                intent: IntentKind::Commercial,
                noise_reasons: vec![],
            }],
            intent_breakdown: IntentBreakdown::default(),
            minus_words: vec![
                MinusWordCandidate {
                    token: "бесплатно".into(),
                    occurrences: 1,
                    impact_count: 100,
                },
                MinusWordCandidate {
                    token: "вакансия".into(),
                    occurrences: 1,
                    impact_count: 50,
                },
            ],
            minus_words_string: "-бесплатно -вакансия".into(),
        };
        let tiers = FrequencyTiers {
            base_phrase: "купить авто".into(),
            broad_query: "купить авто".into(),
            broad_count: 1000,
            quoted_query: "\"купить авто\"".into(),
            quoted_count: 350,
            exact_query: "\"!купить !авто\"".into(),
            exact_count: 200,
            quoted_share_pct: 35.0,
            exact_share_pct: 20.0,
            inflation_ratio: Some(5.0),
            verdict: "Сильное раздутие базовой частотности.".into(),
            strict_order_query: Some("\"[!купить !авто]\"".into()),
            strict_order_count: Some(120),
            strict_order_share_pct: Some(12.0),
        };
        let devs = DeviceSplit {
            phrase: "купить авто".into(),
            desktop_count: 300,
            phone_count: 650,
            tablet_count: 50,
            total_count: 1000,
            desktop_pct: 30.0,
            phone_pct: 65.0,
            tablet_pct: 5.0,
            verdict: "Мобильная ниша (65.0% смартфоны).".into(),
        };
        let report = DemandReport {
            phrase: "купить авто".into(),
            region_ids: vec!["213".into()],
            devices: vec!["all".into()],
            top,
            clusters: vec![PhraseCluster {
                name: "бу".into(),
                dominant_intent: IntentKind::Commercial,
                suggested_page_type: "Категория / подборка".into(),
                total_count: 300,
                share_pct: 31.5,
                phrase_count: 2,
                suggested_headline: "Купить авто — бу".into(),
                phrases: vec![],
            }],
            dynamics: Some(DynamicsAnalysis {
                points_count: 2,
                total_count: 280,
                avg_count: 140.0,
                min_count: 100,
                min_date: "2026-01-01".into(),
                max_count: 180,
                max_date: "2026-04-01".into(),
                seasonality_ratio: Some(1.8),
                peak_dates: vec!["2026-04-01".into()],
                trough_dates: vec!["2026-01-01".into()],
                trend_first_to_last_pct: Some(15.0),
                mom_change_pct: Some(80.0),
                yoy_change_pct: Some(12.0),
                peak_yoy_change_pct: Some(62.0),
                peak_yoy_prior_date: Some("2025-04-01".into()),
                structured_verdict: StructuredVerdict {
                    label: VerdictLabel::Seasonal,
                    confidence: VerdictConfidence::High,
                    reasons: vec!["Сезонность: 1.80x".into()],
                },
                verdict: "Выраженная сезонность (x1.80).".into(),
            }),
            dynamics_points: vec![
                DynamicsPoint {
                    date: "2026-01-01T00:00:00Z".into(),
                    count: 100,
                    share: 0.01,
                },
                DynamicsPoint {
                    date: "2026-02-01T00:00:00Z".into(),
                    count: 180,
                    share: 0.02,
                },
            ],
            regions: Some(EnrichedRegions {
                total_rows: 2,
                top_by_volume: vec![
                    EnrichedRegionRow {
                        region_id: "213".into(),
                        region_name: "Москва".into(),
                        path: vec![],
                        count: 500,
                        share: 0.5,
                        affinity_index: 120.0,
                    },
                    EnrichedRegionRow {
                        region_id: "2".into(),
                        region_name: "Санкт-Петербург".into(),
                        path: vec![],
                        count: 250,
                        share: 0.3,
                        affinity_index: 110.0,
                    },
                ],
                top_by_affinity: vec![],
            }),
            frequency_tiers: Some(tiers.clone()),
            device_split: Some(devs.clone()),
            recommendations: vec!["Проверьте минус-слова.".into()],
            fetched_at: Some("2026-12-30T10:00:00Z".into()),
            billing: ReportBillingSummary {
                api_calls: 2,
                cache_hits: 1,
                total_cost_kopecks: 4,
                total_cost_rub: 0.04,
                steps: vec![],
            },
        };
        let md = render_report_markdown(&report);
        assert!(md.contains("# Отчёт по спросу: `купить авто`"));
        assert!(md.contains("## Частотность: базовая vs точная"));
        assert!(md.contains("[!купить !авто]"));
        assert!(md.contains("## Устройства (`desktop` / `phone` / `tablet`)"));
        assert!(md.contains("## Смежный спрос и точки допродажи"));
        assert!(md.contains("```mermaid"));
        assert!(md.contains("xychart-beta"));
        assert!(md.contains("line [100, 180]"));
        assert!(md.contains("bar [500, 250]"));
        assert!(md.contains("0.04 ₽"));

        let html = render_report_html(&report);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<style>"));
        assert!(html.contains("Вердикт и что делать"));
        assert!(html.contains("Сезонный спрос"));
        assert!(html.contains("уверенность: высокая"));
        assert!(html.contains("Пик YoY +62.0%"));
        assert!(html.contains("Список для вставки · 2 слова"));
        assert!(!html.contains("minus.txt"));
        assert!(html.contains("Калькулятор трафика и выручки"));
        assert!(html.contains("Словарь метрик"));
        assert!(html.contains("Пик YoY (волатильность)"));
        assert!(html.contains("CPL и ROAS"));
        assert!(html.contains("2026-12-30 10:00 UTC"));
        assert!(html.contains("<svg "));
        assert!(html.contains("Категория / подборка"));
        assert!(html.contains("-бесплатно -вакансия"));
        assert!(html.contains("</html>"));
        assert_eq!(plural_ru_words(0), "слов");
        assert_eq!(plural_ru_words(1), "слово");
        assert_eq!(plural_ru_words(11), "слов");
        assert_eq!(plural_ru_words(24), "слова");

        let mut zero_report = report.clone();
        zero_report.top.total_count = 0;
        zero_report.top.addressable_demand = 0;
        zero_report.frequency_tiers = None;
        zero_report.dynamics = None;
        zero_report.dynamics_points.clear();
        let zero_html = render_report_html(&zero_report);
        assert!(zero_html.contains("id=\"fc-cpl\">—<"));
        assert!(zero_html.contains("id=\"fc-roas\">—<"));

        let mut small_report = report.clone();
        small_report.top.total_count = 50;
        small_report.top.addressable_demand = 40;
        small_report.frequency_tiers = None;
        small_report.dynamics = None;
        let small_html = render_report_html(&small_report);
        assert!(small_html.contains("Калькулятор трафика и выручки"));

        let cmp = CompareReport {
            items: vec![
                CompareItem {
                    phrase: "DeLonghi".into(),
                    total_count: 600,
                    share_of_search_pct: 60.0,
                    exact_count: Some(200),
                    exact_share_pct: Some(66.7),
                    yoy_change_pct: Some(15.0),
                    seasonality_ratio: Some(1.4),
                    error: None,
                },
                CompareItem {
                    phrase: "Jura".into(),
                    total_count: 400,
                    share_of_search_pct: 40.0,
                    exact_count: Some(100),
                    exact_share_pct: Some(33.3),
                    yoy_change_pct: Some(-5.0),
                    seasonality_ratio: Some(1.2),
                    error: None,
                },
            ],
            total_demand: 1000,
            leader: Some("DeLonghi".into()),
            fastest_growing: Some("DeLonghi".into()),
            verdict: "Лидер спроса — «DeLonghi».".into(),
            billing: ReportBillingSummary {
                api_calls: 2,
                cache_hits: 0,
                total_cost_kopecks: 4,
                total_cost_rub: 0.04,
                steps: vec![],
            },
        };
        let cmp_md = render_compare_markdown(&cmp);
        assert!(cmp_md.contains("Share of Search"));
        assert!(cmp_md.contains("bar [60.0, 40.0]"));

        let def = DemandReportOptions::default();
        assert_eq!(def.num_phrases, 100);
        assert_eq!(def.months, 24);
        assert!(!def.include_exact);
        assert!(!def.include_devices);

        let mut decl_top = report.top.clone();
        decl_top.noise_share_pct = 2.0;
        let mut decl_dyn = report.dynamics.clone().expect("dyn");
        decl_dyn.yoy_change_pct = Some(-10.0);
        let recs = derive_recommendations(
            &decl_top,
            Some(&decl_dyn),
            report.regions.as_ref(),
            &[],
            Some(&tiers),
            Some(&devs),
        );
        assert!(recs.iter().any(|r| r.contains("снижается")));
        assert!(recs.iter().any(|r| r.contains("Смежный спрос")));
    }

    #[tokio::test]
    async fn compares_regions_report_and_validates_edge_inputs() {
        use std::collections::HashMap;
        use std::sync::Arc;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v2/wordstat/topRequests"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "totalCount": "300",
                "results": [],
                "associations": []
            })))
            .mount(&server)
            .await;

        let env = HashMap::from([
            ("WORDSTAT_API_KEY".into(), "test-key".into()),
            ("WORDSTAT_FOLDER_ID".into(), "fld".into()),
            ("WORDSTAT_API_BASE".into(), server.uri()),
        ]);
        let cfg = crate::config::Config::from_env_map(&env).expect("cfg");
        let clock = Arc::new(crate::rate_limit::SystemClock);
        let store = Arc::new(crate::store::StateStore::open_in_memory(clock.clone()).expect("mem"));
        let limiter = Arc::new(crate::rate_limit::SlidingWindowLimiter::new(
            20,
            200,
            clock.clone(),
        ));
        let client = WordstatClient::with_parts(cfg, store, limiter, clock).expect("cli");

        assert!(
            build_compare_regions_report(
                &client,
                &CompareRegionsOptions {
                    phrase: "   ".into(),
                    regions: vec![("213".into(), "Москва".into()), ("2".into(), "".into())],
                    devices: vec![],
                    include_dynamics: false,
                    months: 12,
                    include_exact: false,
                    no_cache: false,
                },
            )
            .await
            .is_err()
        );
        assert!(
            build_compare_regions_report(
                &client,
                &CompareRegionsOptions {
                    phrase: "кофе".into(),
                    regions: vec![("213".into(), "Москва".into())],
                    devices: vec![],
                    include_dynamics: false,
                    months: 12,
                    include_exact: false,
                    no_cache: false,
                },
            )
            .await
            .is_err()
        );

        let ok_rep = build_compare_regions_report(
            &client,
            &CompareRegionsOptions {
                phrase: "кофе".into(),
                regions: vec![("213".into(), "Москва".into()), ("2".into(), "".into())],
                devices: vec![],
                include_dynamics: false,
                months: 12,
                include_exact: false,
                no_cache: false,
            },
        )
        .await
        .expect("reg compare ok");
        assert_eq!(ok_rep.items.len(), 2);
        assert!(ok_rep.verdict.contains("Лидер по регионам для «кофе»"));

        let yoy_cmp = finalize_compare_report(
            vec![
                CompareItem {
                    phrase: "Бренд А".into(),
                    total_count: 400,
                    share_of_search_pct: 60.0,
                    exact_count: None,
                    exact_share_pct: None,
                    yoy_change_pct: Some(5.0),
                    seasonality_ratio: None,
                    error: None,
                },
                CompareItem {
                    phrase: "Бренд Б".into(),
                    total_count: 250,
                    share_of_search_pct: 40.0,
                    exact_count: None,
                    exact_share_pct: None,
                    yoy_change_pct: Some(25.0),
                    seasonality_ratio: None,
                    error: None,
                },
            ],
            vec![],
            650,
            Some("кофе"),
        );
        assert_eq!(yoy_cmp.fastest_growing.as_deref(), Some("Бренд Б"));
        assert!(yoy_cmp.verdict.contains("быстрее всех растёт"));

        let empty_cmp = finalize_compare_report(vec![], vec![], 0, None);
        assert!(empty_cmp.verdict.contains("Не удалось получить данные"));
    }
}
