// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Executive Wordstat demand consulting report, Share of Search comparison,
//! frequency tiers ("матрёшка"), device split, and Mermaid `xychart-beta` rendering.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::analytics::{
    AnalyzeOptions, DynamicsAnalysis, EnrichedRegions, IntentKind, PhraseCluster, TopAnalysis,
    analyze_dynamics, analyze_top, cluster_phrases, enrich_regions,
};
use crate::client::WordstatClient;
use crate::error::WordstatError;
use crate::format::format_int;
use crate::regions::RegionIndex;
use crate::types::{
    BillingMeta, Device, DynamicsParams, DynamicsPoint, Period, RegionMode, RegionsParams,
    TopRequestsParams,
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
    /// Exact cost & cache summary.
    pub billing: ReportBillingSummary,
}

fn summarize_billing(steps: Vec<BillingMeta>) -> ReportBillingSummary {
    let api_calls: u32 = steps.iter().map(|b| b.api_calls).sum();
    let cache_hits: u32 = steps.iter().filter(|b| b.cached).count() as u32;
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

/// Builds clean `(broad, quoted, exact)` query strings from a raw phrase.
pub fn build_frequency_tier_queries(
    phrase: &str,
) -> Result<(String, String, String), WordstatError> {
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

/// Fetches broad, `"quoted"`, and `"!exact"` counts to measure demand inflation ("матрёшка").
pub async fn fetch_frequency_tiers(
    client: &WordstatClient,
    phrase: &str,
    region_ids: &[String],
    devices: &[Device],
    no_cache: bool,
) -> Result<(FrequencyTiers, Vec<BillingMeta>), WordstatError> {
    let (broad_query, quoted_query, exact_query) = build_frequency_tier_queries(phrase)?;
    let make_params = |q: &str| TopRequestsParams {
        phrase: q.to_owned(),
        num_phrases: 1,
        region_ids: region_ids.to_vec(),
        devices: devices.to_vec(),
    };
    let p_broad = make_params(&broad_query);
    let p_quoted = make_params(&quoted_query);
    let p_exact = make_params(&exact_query);
    let ((broad_r, b1), (quoted_r, b2), (exact_r, b3)) = tokio::try_join!(
        client.top_requests(&p_broad, no_cache),
        client.top_requests(&p_quoted, no_cache),
        client.top_requests(&p_exact, no_cache),
    )?;

    let broad_count = broad_r.total_count;
    let quoted_count = quoted_r.total_count;
    let exact_count = exact_r.total_count;
    let quoted_share_pct = round_pct(quoted_count, broad_count);
    let exact_share_pct = round_pct(exact_count, broad_count);
    let inflation_ratio = (exact_count > 0)
        .then(|| ((broad_count as f64 / exact_count as f64) * 10.0).round() / 10.0);

    let verdict = match inflation_ratio {
        Some(r) if r >= 5.0 => format!(
            "Сильное раздутие базовой частотности (×{r:.1}): чистый точный спрос составляет {exact_share_pct:.1}% — опирайтесь на «\"!форма\"»."
        ),
        Some(r) if r >= 2.0 => format!(
            "Умеренный шлейф вложенных запросов (×{r:.1}): точный спрос {exact_share_pct:.1}%, обязательна минус-проработка."
        ),
        Some(_) => {
            "Высокая чистота спроса: базовая частотность близка к точной словоформе.".to_owned()
        }
        None => {
            "Нулевой точный спрос по словоформам — проверьте написание или снимите «!».".to_owned()
        }
    };

    Ok((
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
        },
        vec![b1, b2, b3],
    ))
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
    let total_exact: i64 = exact_results
        .as_ref()
        .map(|ex| {
            ex.iter()
                .filter_map(|i| i.data.as_ref().map(|d| d.total_count))
                .fold(0_i64, i64::saturating_add)
        })
        .unwrap_or(0);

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

    let verdict = match (rows.first(), fastest_growing.as_deref()) {
        (Some(top), Some(fast)) if top.error.is_none() => format!(
            "Лидер спроса — «{}» ({:.1}% Share of Search, {} показов); быстрее всех растёт «{}».",
            top.phrase,
            top.share_of_search_pct,
            format_int(top.total_count),
            fast
        ),
        (Some(top), _) if top.error.is_none() => format!(
            "Лидер спроса — «{}» ({:.1}% Share of Search, {} из {} показов).",
            top.phrase,
            top.share_of_search_pct,
            format_int(top.total_count),
            format_int(total_demand)
        ),
        _ => "Не удалось получить данные для сравнения фраз.".to_owned(),
    };

    Ok(CompareReport {
        items: rows,
        total_demand,
        leader,
        fastest_growing,
        verdict,
        billing: summarize_billing(steps),
    })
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

/// Runs `top_requests` plus optional dynamics, regions, frequency tiers, and device split.
pub async fn build_demand_report(
    client: &WordstatClient,
    opts: &DemandReportOptions,
) -> Result<DemandReport, WordstatError> {
    let mut billing_steps = Vec::new();

    let (top_raw, top_bill) = client
        .top_requests(
            &TopRequestsParams {
                phrase: opts.phrase.clone(),
                num_phrases: opts.num_phrases,
                region_ids: opts.region_ids.clone(),
                devices: opts.devices.clone(),
            },
            opts.no_cache,
        )
        .await?;
    billing_steps.push(top_bill);

    let top_analysis = analyze_top(
        &top_raw,
        &AnalyzeOptions {
            base_phrase: opts.phrase.clone(),
            min_count: 0,
            dedupe: true,
            exclude_tokens: opts.exclude_tokens.clone(),
            brand_tokens: Vec::new(),
        },
    );
    let clusters = cluster_phrases(&top_raw.results, &opts.phrase, 12);

    let (dynamics, dynamics_points) = if opts.include_dynamics {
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
            Ok((dyn_raw, _range, dyn_bill)) => {
                billing_steps.push(dyn_bill);
                let analysis = analyze_dynamics(&dyn_raw.results, Period::Monthly);
                (Some(analysis), dyn_raw.results)
            }
            Err(WordstatError::Validation(_)) => (None, Vec::new()),
            Err(err) => return Err(err),
        }
    } else {
        (None, Vec::new())
    };

    let regions = if opts.include_regions {
        let (reg_raw, reg_bill) = client
            .regions(
                &RegionsParams {
                    phrase: opts.phrase.clone(),
                    region_mode: RegionMode::All,
                    devices: opts.devices.clone(),
                },
                opts.no_cache,
            )
            .await?;
        billing_steps.push(reg_bill);

        let (tree, tree_bill) = client.regions_tree(false).await?;
        billing_steps.push(tree_bill);
        let idx = RegionIndex::from_tree(&tree);
        let filter = (!opts.region_ids.is_empty()).then_some(opts.region_ids.as_slice());
        Some(enrich_regions(&reg_raw.results, &tree, &idx, filter, 15))
    } else {
        None
    };

    let frequency_tiers = if opts.include_exact {
        let (tiers, tier_bills) = fetch_frequency_tiers(
            client,
            &opts.phrase,
            &opts.region_ids,
            &opts.devices,
            opts.no_cache,
        )
        .await?;
        billing_steps.extend(tier_bills);
        Some(tiers)
    } else {
        None
    };

    let device_split = if opts.include_devices {
        let (split, dev_bills) =
            fetch_device_split(client, &opts.phrase, &opts.region_ids, opts.no_cache).await?;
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
        billing: summarize_billing(billing_steps),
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
            top.noise_share_pct, top.noise_demand
        ));
    }
    if let Some(first_cluster) = clusters.first() {
        recs.push(format!(
            "Главный кластер спроса «{}» ({:.1}% выборки, {} показов) вынесите в отдельную группу объявлений.",
            first_cluster.name, first_cluster.share_pct, first_cluster.total_count
        ));
    }
    if let Some(t) = tiers
        && t.inflation_ratio.is_some_and(|r| r >= 3.0)
    {
        recs.push(format!(
            "Базовый спрос раздут в ×{:.1} раза ({} против {} по «!»): планируйте бюджет от точной частотности.",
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
    }
    if let Some(reg) = regions
        && let Some(hot) = reg.top_by_affinity.first()
    {
        recs.push(format!(
            "Наивысшая концентрация интереса в регионе «{}» (affinity {:.0}%, {} показов) — проверьте отдельный гео-таргетинг.",
            hot.region_name, hot.affinity_index, hot.count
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
            "| Точная `\"!\"` | `{}` | {} | {:.1}% |\n",
            t.exact_query,
            format_int(t.exact_count),
            t.exact_share_pct
        );
        let _ = writeln!(out, "{}\n", t.verdict);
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
            "| Кластер | Показы | Доля | Фраз | Черновик заголовка |"
        );
        let _ = writeln!(out, "| --- | ---: | ---: | ---: | --- |");
        for c in report.clusters.iter().take(8) {
            let _ = writeln!(
                out,
                "| {} | {} | {:.1}% | {} | {} |",
                c.name, c.total_count, c.share_pct, c.phrase_count, c.suggested_headline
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::{AnalyzedPhrase, EnrichedRegionRow, IntentBreakdown};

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
        assert!(build_frequency_tier_queries("-бесплатно").is_err());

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
            minus_words: vec![],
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
                yoy_change_pct: Some(12.0),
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
        assert!(md.contains("## Устройства (`desktop` / `phone` / `tablet`)"));
        assert!(md.contains("## Смежный спрос и точки допродажи"));
        assert!(md.contains("```mermaid"));
        assert!(md.contains("xychart-beta"));
        assert!(md.contains("line [100, 180]"));
        assert!(md.contains("bar [500, 250]"));
        assert!(md.contains("0.04 ₽"));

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
}
