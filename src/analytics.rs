// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Local zero-API-cost demand analytics: intent/noise classification, minus-words,
//! seasonality/YoY metrics, phrase clustering, and region enrichment.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::regions::{RegionIndex, descendant_ids};
use crate::types::{
    DynamicsPoint, Period, PhraseCount, RegionDistributionRow, RegionNode, TopRequestsApiResponse,
};

/// Search intent bucket assigned to a keyword phrase.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IntentKind {
    /// Immediate purchase/order intent.
    Transactional,
    /// Product/service research with commercial potential.
    Commercial,
    /// Informational/review/comparison query.
    Informational,
    /// Brand, login, or contact navigation.
    Navigational,
    /// Non-target traffic (free, DIY, jobs, education, secondhand, custom exclude).
    Noise,
}

/// Specific reason a phrase was flagged as noise.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NoiseCategory {
    /// Free/torrent/download intent.
    FreeDownload,
    /// DIY / homemade / manual instruction intent.
    DiyHowto,
    /// Vacancies, salary, or job-seeking intent.
    JobsHr,
    /// Academic essays, wikipedia, textbook queries.
    EducationDocs,
    /// Secondhand / broken / classifieds queries.
    UsedSecondhand,
    /// Matched user-supplied `--exclude` token.
    CustomExclude,
}

/// Options controlling local [`analyze_top`] behavior.
#[derive(Debug, Clone, Default)]
pub struct AnalyzeOptions {
    /// Base query phrase (tokens present here will not trigger false noise hits).
    pub base_phrase: String,
    /// Minimum impression count filter (`0` disables filtering).
    pub min_count: i64,
    /// Deduplicate whitespace/case-identical phrases keeping highest count.
    pub dedupe: bool,
    /// Extra negative tokens provided by caller.
    pub exclude_tokens: Vec<String>,
    /// Brand or navigational tokens provided by caller.
    pub brand_tokens: Vec<String>,
}

/// Classified keyword entry returned by [`analyze_top`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzedPhrase {
    /// Phrase text.
    pub phrase: String,
    /// Impression count.
    pub count: i64,
    /// Classified search intent.
    pub intent: IntentKind,
    /// Non-empty when classified as noise.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub noise_reasons: Vec<NoiseCategory>,
}

/// Aggregated counts and impressions by search intent.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IntentBreakdown {
    /// Transactional impressions.
    pub transactional_count: i64,
    /// Commercial impressions.
    pub commercial_count: i64,
    /// Informational impressions.
    pub informational_count: i64,
    /// Navigational impressions.
    pub navigational_count: i64,
    /// Noise impressions.
    pub noise_count: i64,
    /// Number of non-noise phrases.
    pub clean_phrase_count: usize,
    /// Number of noise phrases.
    pub noise_phrase_count: usize,
}

/// Candidate negative keyword ranked by filtered noise impressions.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MinusWordCandidate {
    /// Token without leading `-`.
    pub token: String,
    /// Number of noise phrases containing this token.
    pub occurrences: usize,
    /// Sum of impressions of noise phrases containing this token.
    pub impact_count: i64,
}

/// Complete local semantic analysis of a `topRequests` response.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopAnalysis {
    /// API-reported total demand across all matching queries.
    pub total_count: i64,
    /// Sum of impressions in filtered non-noise top results.
    pub addressable_demand: i64,
    /// Sum of impressions across all retained top results.
    pub raw_results_sum: i64,
    /// Sum of impressions flagged as noise.
    pub noise_demand: i64,
    /// Share of noise in `raw_results_sum` (`0.0..=100.0`).
    pub noise_share_pct: f64,
    /// Target non-noise phrases sorted by descending count.
    pub clean_phrases: Vec<AnalyzedPhrase>,
    /// Noise phrases sorted by descending count.
    pub noise_phrases: Vec<AnalyzedPhrase>,
    /// Classified associative phrases.
    pub associations: Vec<AnalyzedPhrase>,
    /// Breakdown across intent categories.
    pub intent_breakdown: IntentBreakdown,
    /// Top recommended negative keywords.
    pub minus_words: Vec<MinusWordCandidate>,
    /// Ready-to-paste negative keywords string (e.g. `"-бесплатно -вакансия"`).
    pub minus_words_string: String,
}

const NOISE_FREE: &[&str] = &[
    "бесплатно",
    "бесплатный",
    "даром",
    "скачать",
    "торрент",
    "кряк",
    "взлом",
    "crack",
    "torrent",
    "free",
    "download",
];
const NOISE_DIY: &[&str] = &[
    "своими",
    "самостоятельно",
    "самому",
    "инструкция",
    "схема",
    "чертеж",
    "чертёж",
    "пошагово",
    "diy",
];
const NOISE_JOBS: &[&str] = &[
    "вакансия",
    "вакансии",
    "работа",
    "резюме",
    "зарплата",
    "собеседование",
    "hh",
    "трудоустройство",
];
const NOISE_EDU: &[&str] = &[
    "реферат",
    "курсовая",
    "диплом",
    "википедия",
    "wikipedia",
    "презентация",
    "доклад",
    "учебник",
    "гдз",
    "решебник",
];
const NOISE_USED: &[&str] = &["б/у", "авито", "юла", "разбор", "разборка", "запчасти"];
const TRANSACTIONAL_STEMS: &[&str] = &[
    "куп",
    "заказ",
    "цен",
    "стоимост",
    "прайс",
    "доставк",
    "недорог",
    "дешев",
    "скидк",
    "акци",
    "под ключ",
    "аренд",
    "услуг",
    "монтаж",
    "ремонт",
    "подключ",
    "оформ",
    "кредит",
    "рассрочк",
    "buy",
    "price",
    "order",
];
const INFO_PREFIXES: &[&str] = &[
    "как",
    "почему",
    "зачем",
    "что",
    "где",
    "когда",
    "отзыв",
    "обзор",
    "рейтинг",
    "сравнен",
    "какой",
    "выбр",
    "плюс",
    "минус",
    "отлич",
    "вред",
    "польз",
];
const STOP_WORDS: &[&str] = &[
    "и",
    "в",
    "во",
    "на",
    "с",
    "со",
    "по",
    "к",
    "ко",
    "из",
    "за",
    "от",
    "до",
    "для",
    "без",
    "под",
    "над",
    "о",
    "об",
    "при",
    "про",
    "у",
    "через",
    "или",
    "не",
    "ли",
    "что",
    "как",
    "а",
    "но",
];

/// Performs local intent/noise classification and minus-word extraction on `topRequests` data.
///
/// ```
/// use yandex_wordstat_mcp::analytics::{analyze_top, AnalyzeOptions};
/// use yandex_wordstat_mcp::types::{PhraseCount, TopRequestsApiResponse};
///
/// let raw = TopRequestsApiResponse {
///     total_count: 500,
///     results: vec![
///         PhraseCount { phrase: "купить велосипед".into(), count: 300 },
///         PhraseCount { phrase: "велосипед бесплатно".into(), count: 100 },
///     ],
///     associations: vec![],
/// };
/// let analysis = analyze_top(&raw, &AnalyzeOptions { base_phrase: "велосипед".into(), dedupe: true, ..Default::default() });
/// assert_eq!(analysis.addressable_demand, 300);
/// assert_eq!(analysis.noise_demand, 100);
/// ```
#[must_use]
pub fn analyze_top(resp: &TopRequestsApiResponse, opts: &AnalyzeOptions) -> TopAnalysis {
    let base_tokens = tokenize_normalized(&opts.base_phrase);
    let custom_excludes: HashSet<String> = opts
        .exclude_tokens
        .iter()
        .flat_map(|s| tokenize_normalized(s))
        .collect();
    let brand_tokens: HashSet<String> = opts
        .brand_tokens
        .iter()
        .flat_map(|s| tokenize_normalized(s))
        .collect();

    let results = normalize_phrase_list(&resp.results, opts.min_count, opts.dedupe);
    let assoc_items = normalize_phrase_list(&resp.associations, opts.min_count, opts.dedupe);

    let mut clean_phrases = Vec::new();
    let mut noise_phrases = Vec::new();
    let mut breakdown = IntentBreakdown::default();
    let mut minus_acc: HashMap<String, (usize, i64)> = HashMap::new();
    let mut raw_results_sum = 0i64;
    let mut addressable_demand = 0i64;
    let mut noise_demand = 0i64;

    for item in results {
        raw_results_sum = raw_results_sum.saturating_add(item.count);
        let analyzed = classify_phrase(
            &item.phrase,
            item.count,
            &base_tokens,
            &custom_excludes,
            &brand_tokens,
        );
        match analyzed.intent {
            IntentKind::Transactional => {
                breakdown.transactional_count += item.count;
                breakdown.clean_phrase_count += 1;
                addressable_demand += item.count;
                clean_phrases.push(analyzed);
            }
            IntentKind::Commercial => {
                breakdown.commercial_count += item.count;
                breakdown.clean_phrase_count += 1;
                addressable_demand += item.count;
                clean_phrases.push(analyzed);
            }
            IntentKind::Informational => {
                breakdown.informational_count += item.count;
                breakdown.clean_phrase_count += 1;
                addressable_demand += item.count;
                clean_phrases.push(analyzed);
            }
            IntentKind::Navigational => {
                breakdown.navigational_count += item.count;
                breakdown.clean_phrase_count += 1;
                addressable_demand += item.count;
                clean_phrases.push(analyzed);
            }
            IntentKind::Noise => {
                breakdown.noise_count += item.count;
                breakdown.noise_phrase_count += 1;
                noise_demand += item.count;
                for tok in tokenize_normalized(&analyzed.phrase) {
                    if !base_tokens.contains(&tok)
                        && !STOP_WORDS.contains(&tok.as_str())
                        && tok.chars().count() >= 3
                        && is_noise_token(&tok, &custom_excludes)
                    {
                        let entry = minus_acc.entry(tok).or_insert((0, 0));
                        entry.0 += 1;
                        entry.1 = entry.1.saturating_add(item.count);
                    }
                }
                noise_phrases.push(analyzed);
            }
        }
    }

    let associations = assoc_items
        .into_iter()
        .map(|item| {
            classify_phrase(
                &item.phrase,
                item.count,
                &base_tokens,
                &custom_excludes,
                &brand_tokens,
            )
        })
        .collect();

    let mut minus_words: Vec<MinusWordCandidate> = minus_acc
        .into_iter()
        .map(|(token, (occurrences, impact_count))| MinusWordCandidate {
            token,
            occurrences,
            impact_count,
        })
        .collect();
    minus_words.sort_by(|a, b| {
        b.impact_count
            .cmp(&a.impact_count)
            .then_with(|| b.occurrences.cmp(&a.occurrences))
            .then_with(|| a.token.cmp(&b.token))
    });
    minus_words.truncate(30);

    let minus_words_string = minus_words
        .iter()
        .map(|m| format!("-{}", m.token))
        .collect::<Vec<_>>()
        .join(" ");

    let noise_share_pct = if raw_results_sum > 0 {
        round2((noise_demand as f64 / raw_results_sum as f64) * 100.0)
    } else {
        0.0
    };

    TopAnalysis {
        total_count: resp.total_count,
        addressable_demand,
        raw_results_sum,
        noise_demand,
        noise_share_pct,
        clean_phrases,
        noise_phrases,
        associations,
        intent_breakdown: breakdown,
        minus_words,
        minus_words_string,
    }
}

fn normalize_phrase_list(items: &[PhraseCount], min_count: i64, dedupe: bool) -> Vec<PhraseCount> {
    let mut filtered: Vec<PhraseCount> = items
        .iter()
        .filter(|item| item.count >= min_count)
        .map(|item| PhraseCount {
            phrase: collapse_ws(&item.phrase),
            count: item.count,
        })
        .filter(|item| !item.phrase.is_empty())
        .collect();

    filtered.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.phrase.cmp(&b.phrase)));

    if !dedupe {
        return filtered;
    }

    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(filtered.len());
    for item in filtered {
        let key = item.phrase.to_lowercase();
        if seen.insert(key) {
            out.push(item);
        }
    }
    out
}

fn classify_phrase(
    phrase: &str,
    count: i64,
    base_tokens: &HashSet<String>,
    custom_excludes: &HashSet<String>,
    brand_tokens: &HashSet<String>,
) -> AnalyzedPhrase {
    let lower = phrase.to_lowercase();
    let tokens = tokenize_normalized(phrase);
    let mut noise_reasons = Vec::new();

    for tok in &tokens {
        if base_tokens.contains(tok) {
            continue;
        }
        if custom_excludes.contains(tok) {
            push_unique(&mut noise_reasons, NoiseCategory::CustomExclude);
        }
        if NOISE_FREE.contains(&tok.as_str()) {
            push_unique(&mut noise_reasons, NoiseCategory::FreeDownload);
        }
        if NOISE_DIY.contains(&tok.as_str()) {
            push_unique(&mut noise_reasons, NoiseCategory::DiyHowto);
        }
        if NOISE_JOBS.contains(&tok.as_str()) {
            push_unique(&mut noise_reasons, NoiseCategory::JobsHr);
        }
        if NOISE_EDU.contains(&tok.as_str()) {
            push_unique(&mut noise_reasons, NoiseCategory::EducationDocs);
        }
        if NOISE_USED.contains(&tok.as_str()) || (tok == "бу" && !base_tokens.contains("бу")) {
            push_unique(&mut noise_reasons, NoiseCategory::UsedSecondhand);
        }
    }

    if lower.contains("б у") && !base_tokens.contains("б") {
        push_unique(&mut noise_reasons, NoiseCategory::UsedSecondhand);
    }

    if !noise_reasons.is_empty() {
        return AnalyzedPhrase {
            phrase: phrase.to_owned(),
            count,
            intent: IntentKind::Noise,
            noise_reasons,
        };
    }

    let intent = if tokens.iter().any(|t| brand_tokens.contains(t))
        || tokens
            .iter()
            .any(|t| matches!(t.as_str(), "вход" | "кабинет" | "официальный" | "контакты"))
    {
        IntentKind::Navigational
    } else if tokens
        .iter()
        .any(|t| TRANSACTIONAL_STEMS.iter().any(|s| t.starts_with(s)))
    {
        IntentKind::Transactional
    } else if tokens
        .iter()
        .any(|t| INFO_PREFIXES.iter().any(|p| t.starts_with(p)))
    {
        IntentKind::Informational
    } else {
        IntentKind::Commercial
    };

    AnalyzedPhrase {
        phrase: phrase.to_owned(),
        count,
        intent,
        noise_reasons,
    }
}

fn is_noise_token(tok: &str, custom_excludes: &HashSet<String>) -> bool {
    custom_excludes.contains(tok)
        || NOISE_FREE.contains(&tok)
        || NOISE_DIY.contains(&tok)
        || NOISE_JOBS.contains(&tok)
        || NOISE_EDU.contains(&tok)
        || NOISE_USED.contains(&tok)
        || tok == "бу"
        || tok == "руками"
}

fn push_unique<T: PartialEq>(vec: &mut Vec<T>, val: T) {
    if !vec.contains(&val) {
        vec.push(val);
    }
}

/// Time-series summary returned by [`analyze_dynamics`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DynamicsAnalysis {
    /// Number of time-series points analyzed.
    pub points_count: usize,
    /// Sum of counts across all points.
    pub total_count: i64,
    /// Mean count per period.
    pub avg_count: f64,
    /// Minimum count observed.
    pub min_count: i64,
    /// Date label of minimum count.
    pub min_date: String,
    /// Maximum count observed.
    pub max_count: i64,
    /// Date label of maximum count.
    pub max_date: String,
    /// Peak-to-trough ratio (`max / min`) when `min > 0`.
    pub seasonality_ratio: Option<f64>,
    /// Dates within top 15% of maximum demand.
    pub peak_dates: Vec<String>,
    /// Dates within 15% above minimum demand.
    pub trough_dates: Vec<String>,
    /// Percentage change from first point to last point.
    pub trend_first_to_last_pct: Option<f64>,
    /// Year-over-year change percentage when sufficient history exists.
    pub yoy_change_pct: Option<f64>,
    /// Concise Russian analytical verdict.
    pub verdict: String,
}

/// Computes seasonality, peak/trough windows, and trend/YoY metrics over dynamics points.
#[must_use]
pub fn analyze_dynamics(points: &[DynamicsPoint], period: Period) -> DynamicsAnalysis {
    if points.is_empty() {
        return DynamicsAnalysis {
            points_count: 0,
            total_count: 0,
            avg_count: 0.0,
            min_count: 0,
            min_date: String::new(),
            max_count: 0,
            max_date: String::new(),
            seasonality_ratio: None,
            peak_dates: Vec::new(),
            trough_dates: Vec::new(),
            trend_first_to_last_pct: None,
            yoy_change_pct: None,
            verdict: "Недостаточно точек для расчёта динамики.".to_owned(),
        };
    }

    let mut total_count = 0i64;
    let mut min_pt = &points[0];
    let mut max_pt = &points[0];
    for pt in points {
        total_count = total_count.saturating_add(pt.count);
        if pt.count < min_pt.count {
            min_pt = pt;
        }
        if pt.count > max_pt.count {
            max_pt = pt;
        }
    }

    let avg_count = round2(total_count as f64 / points.len() as f64);
    let seasonality_ratio = if min_pt.count > 0 {
        Some(round2(max_pt.count as f64 / min_pt.count as f64))
    } else {
        None
    };

    #[allow(clippy::cast_possible_truncation)]
    let peak_threshold = (max_pt.count as f64 * 0.85).round() as i64;
    #[allow(clippy::cast_possible_truncation)]
    let trough_threshold = (min_pt.count as f64 * 1.15).ceil() as i64;

    let mut peak_dates: Vec<String> = points
        .iter()
        .filter(|p| p.count >= peak_threshold)
        .map(|p| short_date(&p.date))
        .collect();
    peak_dates.truncate(4);

    let mut trough_dates: Vec<String> = points
        .iter()
        .filter(|p| p.count <= trough_threshold)
        .map(|p| short_date(&p.date))
        .collect();
    trough_dates.truncate(4);

    let trend_first_to_last_pct = if points.len() >= 2 && points[0].count > 0 {
        let first = points[0].count as f64;
        let last = points[points.len() - 1].count as f64;
        Some(round2(((last - first) / first) * 100.0))
    } else {
        None
    };

    let yoy_change_pct = compute_yoy_pct(points, period);
    let verdict = build_dynamics_verdict(
        seasonality_ratio,
        &short_date(&max_pt.date),
        &short_date(&min_pt.date),
        yoy_change_pct,
        trend_first_to_last_pct,
    );

    DynamicsAnalysis {
        points_count: points.len(),
        total_count,
        avg_count,
        min_count: min_pt.count,
        min_date: short_date(&min_pt.date),
        max_count: max_pt.count,
        max_date: short_date(&max_pt.date),
        seasonality_ratio,
        peak_dates,
        trough_dates,
        trend_first_to_last_pct,
        yoy_change_pct,
        verdict,
    }
}

fn compute_yoy_pct(points: &[DynamicsPoint], period: Period) -> Option<f64> {
    let lag = match period {
        Period::Monthly => 12,
        Period::Weekly => 52,
        Period::Daily => return None,
    };
    if points.len() >= lag * 2 {
        let split = points.len() - lag;
        let prev_sum: i64 = points[split - lag..split].iter().map(|p| p.count).sum();
        let curr_sum: i64 = points[split..].iter().map(|p| p.count).sum();
        if prev_sum > 0 {
            return Some(round2(
                ((curr_sum - prev_sum) as f64 / prev_sum as f64) * 100.0,
            ));
        }
    }
    if points.len() > lag {
        let prev = points[points.len() - 1 - lag].count;
        let curr = points[points.len() - 1].count;
        if prev > 0 {
            return Some(round2(((curr - prev) as f64 / prev as f64) * 100.0));
        }
    }
    None
}

fn build_dynamics_verdict(
    ratio: Option<f64>,
    peak: &str,
    trough: &str,
    yoy: Option<f64>,
    trend: Option<f64>,
) -> String {
    let season_part = match ratio {
        Some(r) if r >= 2.0 => {
            format!("Выраженная сезонность (x{r:.2}): пик {peak}, спад {trough}")
        }
        Some(r) if r >= 1.35 => {
            format!("Умеренная сезонность (x{r:.2}): пик {peak}, спад {trough}")
        }
        Some(r) => format!("Стабильный спрос (x{r:.2}): максимум {peak}, минимум {trough}"),
        None => format!("Максимум {peak}, минимум {trough}"),
    };
    if let Some(y) = yoy {
        let sign = if y >= 0.0 { "+" } else { "" };
        format!("{season_part}; YoY {sign}{y:.1}%.")
    } else if let Some(t) = trend {
        let sign = if t >= 0.0 { "+" } else { "" };
        format!("{season_part}; динамика за период {sign}{t:.1}%.")
    } else {
        format!("{season_part}.")
    }
}

/// Modifier-based semantic ad group cluster returned by [`cluster_phrases`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PhraseCluster {
    /// Human-readable cluster name (dominant modifier).
    pub name: String,
    /// Total impressions across phrases in this cluster.
    pub total_count: i64,
    /// Percentage share of total clustered impressions.
    pub share_pct: f64,
    /// Number of phrases inside this cluster.
    pub phrase_count: usize,
    /// Draft ad group headline.
    pub suggested_headline: String,
    /// Member phrases sorted by descending count.
    pub phrases: Vec<PhraseCount>,
}

/// Clusters phrases locally by dominant non-base modifier token into ad-group drafts.
#[must_use]
pub fn cluster_phrases(
    items: &[PhraseCount],
    base_phrase: &str,
    max_clusters: usize,
) -> Vec<PhraseCluster> {
    if items.is_empty() || max_clusters == 0 {
        return Vec::new();
    }
    let base_tokens = tokenize_normalized(base_phrase);
    let normalized = normalize_phrase_list(items, 0, true);
    let total_sum: i64 = normalized.iter().map(|i| i.count).sum();

    let mut groups: HashMap<String, (HashMap<String, i64>, Vec<PhraseCount>)> = HashMap::new();
    for item in normalized {
        let modifier = pick_cluster_modifier(&item.phrase, &base_tokens);
        let key = russian_light_stem(&modifier);
        let entry = groups
            .entry(key)
            .or_insert_with(|| (HashMap::new(), Vec::new()));
        *entry.0.entry(modifier).or_insert(0) += item.count;
        entry.1.push(item);
    }

    let mut clusters: Vec<PhraseCluster> = groups
        .into_values()
        .map(|(labels, mut phrases)| {
            phrases.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.phrase.cmp(&b.phrase)));
            let group_sum: i64 = phrases.iter().map(|p| p.count).sum();
            let best_label = labels
                .into_iter()
                .max_by(|(la, ca), (lb, cb)| ca.cmp(cb).then_with(|| lb.cmp(la)))
                .map_or_else(|| "базовый спрос".to_owned(), |(l, _)| l);
            let share_pct = if total_sum > 0 {
                round2((group_sum as f64 / total_sum as f64) * 100.0)
            } else {
                0.0
            };
            let headline = format_headline(base_phrase, &best_label);
            PhraseCluster {
                name: best_label,
                total_count: group_sum,
                share_pct,
                phrase_count: phrases.len(),
                suggested_headline: headline,
                phrases,
            }
        })
        .collect();

    clusters.sort_by(|a, b| {
        b.total_count
            .cmp(&a.total_count)
            .then_with(|| a.name.cmp(&b.name))
    });
    clusters.truncate(max_clusters);
    clusters
}

fn pick_cluster_modifier(phrase: &str, base_tokens: &HashSet<String>) -> String {
    for tok in tokenize_normalized(phrase) {
        if !base_tokens.contains(&tok)
            && !STOP_WORDS.contains(&tok.as_str())
            && tok.chars().count() >= 3
        {
            return tok;
        }
    }
    "базовый спрос".to_owned()
}

fn russian_light_stem(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() <= 5 {
        return word.to_owned();
    }
    let trim = if chars.len() >= 8 { 2 } else { 1 };
    chars[..chars.len() - trim].iter().collect()
}

fn format_headline(base_phrase: &str, cluster_name: &str) -> String {
    let base = collapse_ws(base_phrase);
    let raw = if base.is_empty() || cluster_name == "базовый спрос" {
        if base.is_empty() {
            cluster_name.to_owned()
        } else {
            base
        }
    } else {
        format!("{base} — {cluster_name}")
    };
    capitalize_first(&raw)
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Region demand row enriched with human-readable region name and path.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnrichedRegionRow {
    /// Region ID.
    pub region_id: String,
    /// Resolved region name or `Unknown (<id>)`.
    pub region_name: String,
    /// Full hierarchy path when available.
    pub path: Vec<String>,
    /// Impression count over last 30 days.
    pub count: i64,
    /// Regional share of all Yandex queries.
    pub share: f64,
    /// Affinity index (`>100` = higher interest than average).
    pub affinity_index: f64,
}

/// Ranked regional demand breakdown returned by [`enrich_regions`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnrichedRegions {
    /// Total matched regional rows before `limit`.
    pub total_rows: usize,
    /// Top regions sorted by descending volume.
    pub top_by_volume: Vec<EnrichedRegionRow>,
    /// Top regions sorted by descending affinity index (`affinityIndex > 100`).
    pub top_by_affinity: Vec<EnrichedRegionRow>,
}

/// Filters by ancestor IDs (if provided), joins region labels, and ranks by volume & affinity.
#[must_use]
pub fn enrich_regions(
    rows: &[RegionDistributionRow],
    tree: &[RegionNode],
    index: &RegionIndex,
    filter_ids: Option<&[String]>,
    limit: usize,
) -> EnrichedRegions {
    let allowed = filter_ids
        .filter(|ids| !ids.is_empty())
        .map(|ids| descendant_ids(tree, ids));

    let enriched: Vec<EnrichedRegionRow> = rows
        .iter()
        .filter(|row| allowed.as_ref().is_none_or(|set| set.contains(&row.region)))
        .map(|row| {
            let rec = index.get(&row.region);
            EnrichedRegionRow {
                region_id: row.region.clone(),
                region_name: rec
                    .map_or_else(|| format!("Регион {}", row.region), |r| r.label.clone()),
                path: rec.map_or_else(Vec::new, |r| r.path.clone()),
                count: row.count,
                share: row.share,
                affinity_index: row.affinity_index,
            }
        })
        .collect();

    let total_rows = enriched.len();

    let mut top_by_volume = enriched.clone();
    top_by_volume.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.region_id.cmp(&b.region_id))
    });
    top_by_volume.truncate(limit);

    let mut top_by_affinity: Vec<EnrichedRegionRow> = enriched
        .into_iter()
        .filter(|r| r.affinity_index > 100.0 && r.count > 0)
        .collect();
    top_by_affinity.sort_by(|a, b| {
        b.affinity_index
            .total_cmp(&a.affinity_index)
            .then_with(|| b.count.cmp(&a.count))
    });
    top_by_affinity.truncate(10);

    EnrichedRegions {
        total_rows,
        top_by_volume,
        top_by_affinity,
    }
}

fn tokenize_normalized(s: &str) -> HashSet<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '/')
        .filter(|t| !t.is_empty())
        .map(|t| t.replace('ё', "е"))
        .collect()
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short_date(raw: &str) -> String {
    raw.split('T').next().unwrap_or(raw).to_owned()
}

fn round2(val: f64) -> f64 {
    (val * 100.0).round() / 100.0
}

/// Counts entries by [`IntentKind`] for reporting.
#[must_use]
pub fn intent_distribution_pct(breakdown: &IntentBreakdown) -> BTreeMap<&'static str, f64> {
    let total = breakdown.transactional_count
        + breakdown.commercial_count
        + breakdown.informational_count
        + breakdown.navigational_count
        + breakdown.noise_count;
    let mut map = BTreeMap::new();
    if total <= 0 {
        return map;
    }
    let t = total as f64;
    map.insert(
        "transactional",
        round2(breakdown.transactional_count as f64 / t * 100.0),
    );
    map.insert(
        "commercial",
        round2(breakdown.commercial_count as f64 / t * 100.0),
    );
    map.insert(
        "informational",
        round2(breakdown.informational_count as f64 / t * 100.0),
    );
    map.insert(
        "navigational",
        round2(breakdown.navigational_count as f64 / t * 100.0),
    );
    map.insert("noise", round2(breakdown.noise_count as f64 / t * 100.0));
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::tests::sample_tree;

    #[test]
    fn analyzes_intents_noise_and_minus_words_without_base_false_positives() {
        let resp = TopRequestsApiResponse {
            total_count: 10_000,
            results: vec![
                PhraseCount {
                    phrase: "увлажнитель воздуха купить".into(),
                    count: 1200,
                },
                PhraseCount {
                    phrase: "увлажнитель  воздуха  купить".into(),
                    count: 100,
                },
                PhraseCount {
                    phrase: "увлажнитель воздуха отзывы".into(),
                    count: 800,
                },
                PhraseCount {
                    phrase: "увлажнитель воздуха официальный сайт".into(),
                    count: 300,
                },
                PhraseCount {
                    phrase: "увлажнитель воздуха для квартиры".into(),
                    count: 900,
                },
                PhraseCount {
                    phrase: "увлажнитель воздуха своими руками".into(),
                    count: 400,
                },
                PhraseCount {
                    phrase: "увлажнитель воздуха скачать бесплатно".into(),
                    count: 200,
                },
                PhraseCount {
                    phrase: "увлажнитель воздуха работа".into(),
                    count: 100,
                },
            ],
            associations: vec![PhraseCount {
                phrase: "мойка воздуха".into(),
                count: 500,
            }],
        };
        let opts = AnalyzeOptions {
            base_phrase: "увлажнитель воздуха".into(),
            min_count: 50,
            dedupe: true,
            exclude_tokens: vec!["мойка".into()],
            brand_tokens: vec![],
        };
        let analysis = analyze_top(&resp, &opts);
        assert_eq!(analysis.clean_phrases.len(), 4);
        assert_eq!(analysis.noise_phrases.len(), 3);
        assert_eq!(analysis.addressable_demand, 3200);
        assert_eq!(analysis.noise_demand, 700);
        assert!(analysis.minus_words_string.contains("-своими"));
        assert!(analysis.minus_words_string.contains("-бесплатно"));

        let pct = intent_distribution_pct(&analysis.intent_breakdown);
        assert!(pct.get("transactional").copied().unwrap_or(0.0) > 25.0);
    }

    #[test]
    fn analyzes_dynamics_seasonality_and_yoy() {
        let mut pts = Vec::new();
        for m in 0..24 {
            let year = 2024 + (m / 12);
            let month = (m % 12) + 1;
            let base = if month == 12 { 300 } else { 100 };
            let count = if year == 2025 { base + 50 } else { base };
            pts.push(DynamicsPoint {
                date: format!("{year}-{month:02}-01T00:00:00Z"),
                count,
                share: 0.01,
            });
        }
        let dyn_a = analyze_dynamics(&pts, Period::Monthly);
        assert_eq!(dyn_a.points_count, 24);
        assert_eq!(dyn_a.max_count, 350);
        assert_eq!(dyn_a.min_count, 100);
        assert_eq!(dyn_a.seasonality_ratio, Some(3.5));
        assert!(dyn_a.yoy_change_pct.is_some());
        assert!(dyn_a.verdict.contains("Выраженная сезонность"));
    }

    #[test]
    fn clusters_and_enriches_regions() {
        let items = vec![
            PhraseCount {
                phrase: "кухни москва".into(),
                count: 500,
            },
            PhraseCount {
                phrase: "кухни москве".into(),
                count: 200,
            },
            PhraseCount {
                phrase: "кухни недорого".into(),
                count: 400,
            },
        ];
        let clusters = cluster_phrases(&items, "кухни", 10);
        assert_eq!(clusters.len(), 2);
        assert_eq!(clusters[0].total_count, 700);
        assert!(clusters[0].suggested_headline.starts_with("Кухни"));

        let tree = sample_tree();
        let idx = RegionIndex::from_tree(&tree);
        let rows = vec![
            RegionDistributionRow {
                region: "213".into(),
                count: 500,
                share: 0.5,
                affinity_index: 145.0,
            },
            RegionDistributionRow {
                region: "2".into(),
                count: 300,
                share: 0.3,
                affinity_index: 95.0,
            },
            RegionDistributionRow {
                region: "20728".into(),
                count: 50,
                share: 0.1,
                affinity_index: 180.0,
            },
        ];
        let enriched = enrich_regions(&rows, &tree, &idx, Some(&["3".to_owned()]), 10);
        assert_eq!(enriched.total_rows, 2);
        assert_eq!(enriched.top_by_volume[0].region_name, "Москва");
        assert_eq!(enriched.top_by_affinity[0].region_id, "20728");
    }

    #[test]
    fn covers_empty_single_point_brand_and_stable_analytics_paths() {
        let empty_top = TopRequestsApiResponse {
            total_count: 0,
            results: vec![],
            associations: vec![],
        };
        let empty_res = analyze_top(&empty_top, &AnalyzeOptions::default());
        assert_eq!(empty_res.noise_share_pct, 0.0);
        assert!(intent_distribution_pct(&empty_res.intent_breakdown).is_empty());

        let brand_top = TopRequestsApiResponse {
            total_count: 200,
            results: vec![
                PhraseCount {
                    phrase: "apple купить".into(),
                    count: 100,
                },
                PhraseCount {
                    phrase: "телефон б у".into(),
                    count: 50,
                },
                PhraseCount {
                    phrase: "apple".into(),
                    count: 50,
                },
            ],
            associations: vec![],
        };
        let analyzed = analyze_top(
            &brand_top,
            &AnalyzeOptions {
                base_phrase: "телефон".into(),
                brand_tokens: vec!["apple".into()],
                dedupe: false,
                ..Default::default()
            },
        );
        assert_eq!(analyzed.intent_breakdown.navigational_count, 150);
        assert_eq!(analyzed.intent_breakdown.noise_count, 50);

        let empty_dyn = analyze_dynamics(&[], Period::Daily);
        assert_eq!(empty_dyn.points_count, 0);

        let single_dyn = analyze_dynamics(
            &[DynamicsPoint {
                date: "2026-01-01T00:00:00Z".into(),
                count: 0,
                share: 0.0,
            }],
            Period::Daily,
        );
        assert_eq!(single_dyn.seasonality_ratio, None);

        let yoy_13: Vec<DynamicsPoint> = (0..13)
            .map(|i| DynamicsPoint {
                date: format!("2025-{:02}-01T00:00:00Z", (i % 12) + 1),
                count: if i == 12 { 110 } else { 100 },
                share: 0.01,
            })
            .collect();
        let stable_dyn = analyze_dynamics(&yoy_13, Period::Monthly);
        assert_eq!(stable_dyn.yoy_change_pct, Some(10.0));
        assert!(stable_dyn.verdict.contains("Стабильный спрос"));

        assert!(cluster_phrases(&[], "тест", 5).is_empty());
        let base_only = cluster_phrases(
            &[PhraseCount {
                phrase: "тест".into(),
                count: 10,
            }],
            "тест",
            5,
        );
        assert_eq!(base_only[0].name, "базовый спрос");
    }
}
