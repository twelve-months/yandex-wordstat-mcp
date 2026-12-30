//! Executive Wordstat demand consulting report builder and Markdown renderer.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::analytics::{
    AnalyzeOptions, DynamicsAnalysis, EnrichedRegions, PhraseCluster, TopAnalysis,
    analyze_dynamics, analyze_top, cluster_phrases, enrich_regions,
};
use crate::client::WordstatClient;
use crate::error::WordstatError;
use crate::regions::RegionIndex;
use crate::types::{
    BillingMeta, Device, DynamicsParams, Period, RegionMode, RegionsParams, TopRequestsParams,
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
            months: 24,
            exclude_tokens: Vec::new(),
            no_cache: false,
        }
    }
}

/// Aggregated billing & cache footprint for a full consulting report.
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
    /// Optional regional breakdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub regions: Option<EnrichedRegions>,
    /// Actionable Russian recommendations derived deterministically from metrics.
    pub recommendations: Vec<String>,
    /// Exact cost & cache summary.
    pub billing: ReportBillingSummary,
}

/// Runs `top_requests` plus optional `dynamics` and `regions`, producing a structured consulting report.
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

    let dynamics = if opts.include_dynamics {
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
                Some(analyze_dynamics(&dyn_raw.results, Period::Monthly))
            }
            Err(WordstatError::Validation(_)) => None,
            Err(err) => return Err(err),
        }
    } else {
        None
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

    let recommendations = derive_recommendations(
        &top_analysis,
        dynamics.as_ref(),
        regions.as_ref(),
        &clusters,
    );

    let api_calls: u32 = billing_steps.iter().map(|b| b.api_calls).sum();
    let cache_hits: u32 = billing_steps.iter().filter(|b| b.cached).count() as u32;
    let total_cost_kopecks: i64 = billing_steps.iter().map(|b| b.cost_kopecks).sum();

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
        regions,
        recommendations,
        billing: ReportBillingSummary {
            api_calls,
            cache_hits,
            total_cost_kopecks,
            total_cost_rub: total_cost_kopecks as f64 / 100.0,
            steps: billing_steps,
        },
    })
}

fn strip_unsupported_dynamics_ops(phrase: &str) -> String {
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
    recs
}

/// Renders [`DemandReport`] as crisp, concise Markdown suitable for chat or CLI output.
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

    if !report.top.minus_words_string.is_empty() {
        let _ = writeln!(
            out,
            "## Минус-слова\n\n```text\n{}\n```\n",
            report.top.minus_words_string
        );
    }

    if let Some(dyn_a) = &report.dynamics {
        let _ = writeln!(out, "## Сезонность и тренд\n\n{}\n", dyn_a.verdict);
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
    use crate::analytics::IntentBreakdown;

    #[test]
    fn renders_concise_markdown_report_and_strips_dynamics_ops() {
        assert_eq!(
            strip_unsupported_dynamics_ops("\"купить !авто\" -бесплатно"),
            "купить авто"
        );
        let top = TopAnalysis {
            total_count: 1000,
            addressable_demand: 800,
            raw_results_sum: 950,
            noise_demand: 150,
            noise_share_pct: 15.8,
            clean_phrases: vec![],
            noise_phrases: vec![],
            associations: vec![],
            intent_breakdown: IntentBreakdown::default(),
            minus_words: vec![],
            minus_words_string: "-бесплатно -вакансия".into(),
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
                points_count: 12,
                total_count: 1200,
                avg_count: 100.0,
                min_count: 60,
                min_date: "2026-01-01".into(),
                max_count: 180,
                max_date: "2026-04-01".into(),
                seasonality_ratio: Some(3.0),
                peak_dates: vec!["2026-04-01".into()],
                trough_dates: vec!["2026-01-01".into()],
                trend_first_to_last_pct: Some(15.0),
                yoy_change_pct: Some(12.0),
                verdict:
                    "Выраженная сезонность (x3.00): пик 2026-04-01, спад 2026-01-01; YoY +12.0%."
                        .into(),
            }),
            regions: None,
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
        assert!(md.contains("-бесплатно -вакансия"));
        assert!(md.contains("## Кластеры спроса"));
        assert!(md.contains("0.04 ₽"));

        let def = DemandReportOptions::default();
        assert_eq!(def.num_phrases, 100);
        assert_eq!(def.months, 24);

        let mut decl_top = report.top.clone();
        decl_top.noise_share_pct = 2.0;
        let mut decl_dyn = report.dynamics.clone().expect("dyn");
        decl_dyn.yoy_change_pct = Some(-10.0);
        let recs = derive_recommendations(&decl_top, Some(&decl_dyn), None, &[]);
        assert!(recs.iter().any(|r| r.contains("снижается")));
    }
}
