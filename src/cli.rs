//! Full `wordstat` CLI parser, batch input loader, and command dispatcher.

use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use clap::{Args, CommandFactory, Parser, Subcommand};
use clap_complete::{Shell, generate};
use serde_json::{Value, json};

use crate::analytics::{
    AnalyzeOptions, analyze_dynamics, analyze_top, cluster_phrases, enrich_regions,
};
use crate::client::{BatchItem, WordstatClient};
use crate::config::Config;
use crate::error::WordstatError;
use crate::format::{OutputFormat, TableData, format_output};
use crate::mcp::server::McpServer;
use crate::operators::{BuildPhraseInput, PhraseTarget, build_phrase, validate_phrase};
use crate::regions::{RegionIndex, children_of, trim_tree};
use crate::report::{DemandReportOptions, build_demand_report, render_report_markdown};
use crate::types::{
    BillingMeta, Device, DynamicsParams, Period, PhraseCount, RegionMode, RegionsParams,
    TopRequestsApiResponse, TopRequestsParams, parse_region_id_str,
};

/// Fast native CLI and MCP server for Yandex Wordstat (Search API v2).
#[derive(Debug, Parser)]
#[command(name = "wordstat", version, about)]
pub struct Cli {
    /// Output format.
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Json)]
    pub format: OutputFormat,

    /// Bypass SQLite cache and fetch fresh responses from Yandex Cloud.
    #[arg(long, global = true)]
    pub no_cache: bool,

    /// Override SQLite cache and budget ledger database path.
    #[arg(long, global = true, value_name = "PATH")]
    pub db: Option<PathBuf>,

    /// Suppress non-essential stderr hints.
    #[arg(long, short, global = true)]
    pub quiet: bool,

    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Command,
}

/// Top-level CLI subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Fetch top and associated queries with local intent/noise analysis.
    Top(TopArgs),
    /// Fetch time-series demand dynamics with seasonality/YoY metrics.
    Dynamics(DynamicsArgs),
    /// Fetch regional demand distribution with names and affinity ranking.
    Regions(RegionsArgs),
    /// Free region tree lookup and hierarchy navigation.
    Region {
        /// Region subcommand.
        #[command(subcommand)]
        action: RegionAction,
    },
    /// Group phrases into ad-group clusters locally (online or from JSON file).
    Cluster(ClusterArgs),
    /// Generate a comprehensive consulting demand report.
    Report(ReportArgs),
    /// Validate or build Wordstat query operators offline.
    Operator {
        /// Operator subcommand.
        #[command(subcommand)]
        action: OperatorAction,
    },
    /// Execute a raw POST request against `/v2/wordstat/*`.
    Raw(RawArgs),
    /// Inspect or clean the persistent SQLite response cache.
    Cache {
        /// Cache subcommand.
        #[command(subcommand)]
        action: CacheAction,
    },
    /// Show rolling 1h / 24h spend from the SQLite budget ledger.
    Budget(BudgetArgs),
    /// Verify redacted configuration, storage, and optional live API connectivity.
    Doctor(DoctorArgs),
    /// Generate shell completion script.
    Completions {
        /// Target shell.
        #[arg(value_enum)]
        shell: Shell,
    },
    /// Run the MCP server over stdio JSON-RPC 2.0.
    Mcp,
}

/// Arguments for `wordstat top`.
#[derive(Debug, Args)]
pub struct TopArgs {
    /// One or more search phrases.
    pub phrases: Vec<String>,
    /// Number of phrases to request (1..=2000).
    #[arg(long, default_value_t = 50)]
    pub num_phrases: u16,
    /// Region ID filter (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Device filter (all, desktop, phone, tablet).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Minimum impression count threshold.
    #[arg(long, default_value_t = 0)]
    pub min_count: i64,
    /// Disable whitespace/case deduplication.
    #[arg(long)]
    pub no_dedupe: bool,
    /// Exclude associations from analysis output.
    #[arg(long)]
    pub no_associations: bool,
    /// Extra tokens flagged as noise (repeatable).
    #[arg(long = "exclude")]
    pub exclude_tokens: Vec<String>,
    /// Brand tokens classified as navigational (repeatable).
    #[arg(long = "brand")]
    pub brand_tokens: Vec<String>,
    /// Return raw API fields without intent/noise breakdown.
    #[arg(long)]
    pub raw: bool,
    /// Read phrases line-by-line from a text file.
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// Read phrases line-by-line from stdin.
    #[arg(long)]
    pub stdin: bool,
}

/// Arguments for `wordstat dynamics`.
#[derive(Debug, Args)]
pub struct DynamicsArgs {
    /// One or more search phrases (only `+` operator supported).
    pub phrases: Vec<String>,
    /// Aggregation period: daily, weekly, monthly.
    #[arg(long, default_value = "monthly")]
    pub period: String,
    /// Start date (RFC3339, YYYY-MM-DD, or -24m/-12w/-30d).
    #[arg(long)]
    pub from: Option<String>,
    /// End date (RFC3339, YYYY-MM-DD, or today).
    #[arg(long)]
    pub to: Option<String>,
    /// Disable automatic alignment to period boundaries.
    #[arg(long)]
    pub no_align: bool,
    /// Region ID filter (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Return raw points without seasonality/YoY metrics.
    #[arg(long)]
    pub raw: bool,
    /// Read phrases line-by-line from file.
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// Read phrases line-by-line from stdin.
    #[arg(long)]
    pub stdin: bool,
}

/// Arguments for `wordstat regions`.
#[derive(Debug, Args)]
pub struct RegionsArgs {
    /// One or more search phrases.
    pub phrases: Vec<String>,
    /// Grouping mode: all, cities, regions.
    #[arg(long, default_value = "all")]
    pub mode: String,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Restrict results to descendants of these region IDs (repeatable).
    #[arg(long = "filter-region")]
    pub filter_regions: Vec<String>,
    /// Max rows in top volume list.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    /// Skip region name enrichment from `getRegionsTree`.
    #[arg(long)]
    pub no_names: bool,
    /// Return raw distribution without volume/affinity split.
    #[arg(long)]
    pub raw: bool,
    /// Read phrases line-by-line from file.
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// Read phrases line-by-line from stdin.
    #[arg(long)]
    pub stdin: bool,
}

/// Subcommands for `wordstat region`.
#[derive(Debug, Subcommand)]
pub enum RegionAction {
    /// Find region IDs by label or ancestor substring.
    Find {
        /// Search query (e.g. "Москва", "Королёв").
        query: String,
        /// Maximum results.
        #[arg(long, default_value_t = 15)]
        limit: usize,
    },
    /// Show region hierarchy trimmed to depth.
    Tree {
        /// Tree depth (1..=5).
        #[arg(long, default_value_t = 2)]
        depth: usize,
        /// Force refresh from API.
        #[arg(long)]
        refresh: bool,
    },
    /// Show direct/nested children of a region ID.
    Children {
        /// Parent region ID.
        id: String,
        /// Descendant depth (1..=5).
        #[arg(long, default_value_t = 2)]
        depth: usize,
    },
    /// Force refresh the free region tree cache.
    Refresh,
}

/// Arguments for `wordstat cluster`.
#[derive(Debug, Args)]
pub struct ClusterArgs {
    /// Phrase to fetch if `--from-file` is not supplied.
    pub phrase: Option<String>,
    /// Optional base phrase to strip during modifier extraction.
    #[arg(long)]
    pub base_phrase: Option<String>,
    /// Pre-fetched JSON file (`topRequests` output or phrase array) for zero-cost clustering.
    #[arg(long)]
    pub from_file: Option<PathBuf>,
    /// Phrases to request when fetching online.
    #[arg(long, default_value_t = 100)]
    pub num_phrases: u16,
    /// Region ID filter (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Maximum number of clusters to emit.
    #[arg(long, default_value_t = 15)]
    pub max_clusters: usize,
}

/// Arguments for `wordstat report`.
#[derive(Debug, Args)]
pub struct ReportArgs {
    /// Target phrase for full demand consultation report.
    pub phrase: String,
    /// Region ID filter (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Top phrases depth.
    #[arg(long, default_value_t = 100)]
    pub num_phrases: u16,
    /// Months of historical dynamics (default 24).
    #[arg(long, default_value_t = 24)]
    pub months: u16,
    /// Skip dynamics query.
    #[arg(long)]
    pub no_dynamics: bool,
    /// Skip regional distribution query.
    #[arg(long)]
    pub no_regions: bool,
    /// Extra tokens treated as noise (repeatable).
    #[arg(long = "exclude")]
    pub exclude_tokens: Vec<String>,
}

/// Subcommands for `wordstat operator`.
#[derive(Debug, Subcommand)]
pub enum OperatorAction {
    /// Validate syntax and method compatibility offline.
    Validate {
        /// Search phrase to check.
        phrase: String,
        /// Target method: top, dynamics, regions.
        #[arg(long, default_value = "top")]
        target: String,
    },
    /// Build a valid operator-annotated phrase from plain text and flags.
    Build {
        /// Base phrase.
        base_phrase: String,
        /// Target method: top, dynamics, regions.
        #[arg(long, default_value = "top")]
        target: String,
        /// Wrap in `"..."` for exact word count.
        #[arg(long)]
        exact: bool,
        /// Wrap in `[...]` for fixed word order.
        #[arg(long)]
        order: bool,
        /// Alternative terms for `(...)` grouping (repeatable).
        #[arg(long = "alt")]
        alternatives: Vec<String>,
        /// Words whose grammatical form should be fixed with `!` (repeatable).
        #[arg(long = "fix")]
        fixed_forms: Vec<String>,
        /// Stop words forced with `+` (repeatable).
        #[arg(long = "stop")]
        stop_words: Vec<String>,
        /// Negative words prefixed with `-` (repeatable).
        #[arg(long = "exclude")]
        exclude_words: Vec<String>,
    },
}

/// Arguments for `wordstat raw`.
#[derive(Debug, Args)]
pub struct RawArgs {
    /// Relative Search API Wordstat path (e.g. `v2/wordstat/topRequests`).
    pub path: String,
    /// JSON object payload.
    #[arg(long)]
    pub body: Option<String>,
}

/// Subcommands for `wordstat cache`.
#[derive(Debug, Subcommand)]
pub enum CacheAction {
    /// Show SQLite response cache statistics.
    Stats,
    /// Delete cached responses (all or filtered by endpoint).
    Clear {
        /// Optional endpoint path filter.
        #[arg(long)]
        endpoint: Option<String>,
    },
    /// Prune expired cache rows.
    Prune,
}

/// Arguments for `wordstat budget`.
#[derive(Debug, Args)]
pub struct BudgetArgs {
    /// Aggregate across all folders instead of current `WORDSTAT_FOLDER_ID`.
    #[arg(long)]
    pub all_folders: bool,
}

/// Arguments for `wordstat doctor`.
#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Perform a free live `getRegionsTree` call to verify credentials and network.
    #[arg(long)]
    pub live: bool,
}

/// Executes the CLI against OS `env_args_os` and standard stdio.
pub async fn run_cli() -> i32 {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut stderr = std::io::stderr();
    run_cli_with_io(
        std::env::args_os(),
        stdin.lock(),
        &mut stdout,
        &mut stderr,
        false,
    )
    .await
}

/// Executes the CLI with explicit arguments and I/O streams (used directly in tests).
pub async fn run_cli_with_io<I, T, R, W, E>(
    args: I,
    mut stdin_reader: R,
    stdout: &mut W,
    stderr: &mut E,
    in_memory_mcp_for_test: bool,
) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    R: BufRead,
    W: Write,
    E: Write,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(c) => c,
        Err(err) => {
            let code = err.exit_code();
            let _ = write!(stderr, "{err}");
            return code;
        }
    };

    let mut config = Config::load_or_degraded_from_env();
    if let Some(db) = &cli.db {
        config.db_path.clone_from(db);
    }

    if let Command::Mcp = &cli.command {
        let client = match WordstatClient::new(config) {
            Ok(c) => Arc::new(c),
            Err(err) => {
                let _ = writeln!(stderr, "Критическая ошибка инициализации MCP: {err}");
                return err.exit_code();
            }
        };
        let mut server = McpServer::new(client);
        if in_memory_mcp_for_test {
            let mut input = String::new();
            let _ = stdin_reader.read_to_string(&mut input);
            for line in input.lines() {
                if let Some(reply) = server.handle_line(line.trim()).await {
                    let _ = writeln!(stdout, "{reply}");
                }
            }
            return 0;
        }
        drop(stdin_reader);
        let tokio_in = tokio::io::BufReader::new(tokio::io::stdin());
        let tokio_out = tokio::io::stdout();
        return match server.serve(tokio_in, tokio_out).await {
            Ok(()) => 0,
            Err(err) => {
                let _ = writeln!(stderr, "Ошибка MCP транспорта: {err}");
                err.exit_code()
            }
        };
    }

    let client = match WordstatClient::new(config) {
        Ok(c) => c,
        Err(err) => {
            emit_error(cli.format, stderr, &err);
            return err.exit_code();
        }
    };

    match dispatch_command(&cli, &client, &mut stdin_reader).await {
        Ok((output, cost_hint)) => {
            if !output.is_empty() {
                let _ = writeln!(stdout, "{output}");
            }
            if let Some(hint) = cost_hint {
                emit_cost_hint(&cli, &client, stderr, hint);
            }
            0
        }
        Err(err) => {
            emit_error(cli.format, stderr, &err);
            err.exit_code()
        }
    }
}

struct CostHint {
    cost_kopecks: i64,
    api_calls: u32,
    cache_hits: u32,
}

impl CostHint {
    fn from_billing(b: &BillingMeta) -> Self {
        Self {
            cost_kopecks: b.cost_kopecks,
            api_calls: b.api_calls,
            cache_hits: u32::from(b.cached),
        }
    }

    fn from_batch<T>(items: &[BatchItem<T>]) -> Self {
        let mut cost_kopecks = 0_i64;
        let mut api_calls = 0_u32;
        let mut cache_hits = 0_u32;
        for item in items {
            if let Some(b) = &item.billing {
                cost_kopecks = cost_kopecks.saturating_add(b.cost_kopecks);
                api_calls = api_calls.saturating_add(b.api_calls);
                cache_hits = cache_hits.saturating_add(u32::from(b.cached));
            }
        }
        Self {
            cost_kopecks,
            api_calls,
            cache_hits,
        }
    }
}

fn format_spend_pair(spent_kopecks: i64, limit_kopecks: Option<i64>) -> String {
    let spent = spent_kopecks as f64 / 100.0;
    match limit_kopecks {
        Some(limit) => format!("{spent:.2}/{:.2} ₽", limit as f64 / 100.0),
        None => format!("{spent:.2} ₽"),
    }
}

fn emit_cost_hint<E: Write>(cli: &Cli, client: &WordstatClient, stderr: &mut E, hint: CostHint) {
    if cli.quiet {
        return;
    }
    let cost_rub = hint.cost_kopecks as f64 / 100.0;
    let folder = client.config().folder_id.as_deref();
    let suffix = match client.store().budget_status(folder, client.config().budget) {
        Ok(st) => format!(
            " | траты 1ч: {}, 24ч: {}",
            format_spend_pair(st.spent_hour_kopecks, st.limit_hour_kopecks),
            format_spend_pair(st.spent_day_kopecks, st.limit_day_kopecks),
        ),
        Err(_) => String::new(),
    };
    let _ = writeln!(
        stderr,
        "[wordstat] стоимость: {cost_rub:.2} ₽ (API: {}, кэш: {}){suffix}",
        hint.api_calls, hint.cache_hits
    );
}

fn emit_error<E: Write>(format: OutputFormat, stderr: &mut E, err: &WordstatError) {
    if matches!(
        format,
        OutputFormat::Json | OutputFormat::Pretty | OutputFormat::Jsonl
    ) {
        let payload = json!({
            "error": {
                "kind": err.kind(),
                "message": err.to_string(),
                "httpStatus": err.http_status(),
            }
        });
        let _ = writeln!(stderr, "{payload}");
    } else {
        let _ = writeln!(stderr, "Ошибка: {err}");
    }
}

async fn dispatch_command<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    stdin_reader: &mut R,
) -> Result<(String, Option<CostHint>), WordstatError> {
    match &cli.command {
        Command::Top(args) => cmd_top(cli, client, args, stdin_reader).await,
        Command::Dynamics(args) => cmd_dynamics(cli, client, args, stdin_reader).await,
        Command::Regions(args) => cmd_regions(cli, client, args, stdin_reader).await,
        Command::Region { action } => cmd_region(cli, client, action).await.map(|s| (s, None)),
        Command::Cluster(args) => cmd_cluster(cli, client, args).await,
        Command::Report(args) => cmd_report(cli, client, args).await,
        Command::Operator { action } => cmd_operator(cli, action).map(|s| (s, None)),
        Command::Raw(args) => cmd_raw(cli, client, args).await,
        Command::Cache { action } => cmd_cache(cli, client, action).map(|s| (s, None)),
        Command::Budget(args) => cmd_budget(cli, client, args).map(|s| (s, None)),
        Command::Doctor(args) => cmd_doctor(cli, client, args).await.map(|s| (s, None)),
        Command::Completions { shell } => {
            let mut buf = Vec::new();
            let mut cmd = Cli::command();
            generate(*shell, &mut cmd, "wordstat", &mut buf);
            Ok((String::from_utf8_lossy(&buf).into_owned(), None))
        }
        Command::Mcp => Ok((String::new(), None)),
    }
}

async fn cmd_top<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    args: &TopArgs,
    stdin_reader: &mut R,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let phrases =
        collect_batch_phrases(&args.phrases, args.file.as_ref(), args.stdin, stdin_reader)?;
    let region_ids = parse_region_args(&args.regions)?;
    let devices = parse_device_args(&args.devices)?;
    let template = TopRequestsParams {
        phrase: phrases[0].clone(),
        num_phrases: args.num_phrases,
        region_ids,
        devices,
    };

    if phrases.len() == 1 {
        let (mut resp, billing) = client.top_requests(&template, cli.no_cache).await?;
        if args.no_associations {
            resp.associations.clear();
        }
        if args.raw {
            let rows: Vec<Vec<String>> = resp
                .results
                .iter()
                .map(|r| vec![r.phrase.clone(), r.count.to_string()])
                .collect();
            let jsonl_items: Vec<Value> = resp
                .results
                .iter()
                .map(|r| json!({ "phrase": r.phrase, "count": r.count }))
                .collect();
            let table = TableData {
                headers: vec!["phrase".into(), "count".into()],
                rows,
                jsonl_items,
                markdown_override: None,
            };
            let payload = json!({
                "phrase": template.phrase,
                "totalCount": resp.total_count,
                "results": resp.results,
                "associations": resp.associations,
                "billing": billing,
            });
            let hint = CostHint::from_billing(&billing);
            return format_output(cli.format, &payload, Some(&table)).map(|s| (s, Some(hint)));
        }

        let analysis = analyze_top(
            &resp,
            &AnalyzeOptions {
                base_phrase: template.phrase.clone(),
                min_count: args.min_count,
                dedupe: !args.no_dedupe,
                exclude_tokens: args.exclude_tokens.clone(),
                brand_tokens: args.brand_tokens.clone(),
            },
        );
        let rows: Vec<Vec<String>> = analysis
            .clean_phrases
            .iter()
            .chain(analysis.noise_phrases.iter())
            .map(|p| {
                vec![
                    p.phrase.clone(),
                    p.count.to_string(),
                    serde_json::to_string(&p.intent)
                        .unwrap_or_default()
                        .trim_matches('"')
                        .to_owned(),
                ]
            })
            .collect();
        let jsonl_items: Vec<Value> = analysis
            .clean_phrases
            .iter()
            .chain(analysis.noise_phrases.iter())
            .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
            .collect();
        let table = TableData {
            headers: vec!["phrase".into(), "count".into(), "intent".into()],
            rows,
            jsonl_items,
            markdown_override: None,
        };
        let payload = json!({
            "phrase": template.phrase,
            "totalCount": resp.total_count,
            "analysis": analysis,
            "billing": billing,
        });
        let hint = CostHint::from_billing(&billing);
        return format_output(cli.format, &payload, Some(&table)).map(|s| (s, Some(hint)));
    }

    let items = client.batch_top(&phrases, &template, cli.no_cache).await;
    let hint = CostHint::from_batch(&items);
    let mut rows = Vec::new();
    let mut jsonl_items = Vec::new();
    for item in &items {
        jsonl_items.push(serde_json::to_value(item).unwrap_or(Value::Null));
        if let Some(d) = &item.data {
            rows.push(vec![
                item.phrase.clone(),
                d.total_count.to_string(),
                d.results.len().to_string(),
                "ok".into(),
            ]);
        } else {
            rows.push(vec![
                item.phrase.clone(),
                "-".into(),
                "0".into(),
                item.error
                    .as_ref()
                    .map_or_else(|| "err".into(), |e| e.message.clone()),
            ]);
        }
    }
    let table = TableData {
        headers: vec![
            "phrase".into(),
            "totalCount".into(),
            "results".into(),
            "status".into(),
        ],
        rows,
        jsonl_items,
        markdown_override: None,
    };
    format_output(cli.format, &json!({ "items": items }), Some(&table)).map(|s| (s, Some(hint)))
}

async fn cmd_dynamics<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    args: &DynamicsArgs,
    stdin_reader: &mut R,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let phrases =
        collect_batch_phrases(&args.phrases, args.file.as_ref(), args.stdin, stdin_reader)?;
    let period: Period = args.period.parse()?;
    let region_ids = parse_region_args(&args.regions)?;
    let devices = parse_device_args(&args.devices)?;
    let template = DynamicsParams {
        phrase: phrases[0].clone(),
        period,
        from_date: args.from.clone(),
        to_date: args.to.clone(),
        auto_align_dates: !args.no_align,
        region_ids,
        devices,
    };

    if phrases.len() == 1 {
        let (resp, range, billing) = client.dynamics(&template, cli.no_cache).await?;
        let analysis = (!args.raw).then(|| analyze_dynamics(&resp.results, period));
        let rows: Vec<Vec<String>> = resp
            .results
            .iter()
            .map(|p| {
                vec![
                    p.date.clone(),
                    p.count.to_string(),
                    format!("{:.6}", p.share),
                ]
            })
            .collect();
        let jsonl_items: Vec<Value> = resp
            .results
            .iter()
            .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
            .collect();
        let table = TableData {
            headers: vec!["date".into(), "count".into(), "share".into()],
            rows,
            jsonl_items,
            markdown_override: None,
        };
        let payload = json!({
            "phrase": template.phrase,
            "period": period.short_name(),
            "range": range,
            "points": resp.results,
            "analysis": analysis,
            "billing": billing,
        });
        let hint = CostHint::from_billing(&billing);
        return format_output(cli.format, &payload, Some(&table)).map(|s| (s, Some(hint)));
    }

    let items = client
        .batch_dynamics(&phrases, &template, cli.no_cache)
        .await;
    let hint = CostHint::from_batch(&items);
    let jsonl_items: Vec<Value> = items
        .iter()
        .map(|i| serde_json::to_value(i).unwrap_or(Value::Null))
        .collect();
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|i| {
            if let Some((resp, _)) = &i.data {
                vec![
                    i.phrase.clone(),
                    resp.results.len().to_string(),
                    "ok".into(),
                ]
            } else {
                vec![
                    i.phrase.clone(),
                    "0".into(),
                    i.error
                        .as_ref()
                        .map_or_else(|| "err".into(), |e| e.message.clone()),
                ]
            }
        })
        .collect();
    let table = TableData {
        headers: vec!["phrase".into(), "points".into(), "status".into()],
        rows,
        jsonl_items,
        markdown_override: None,
    };
    format_output(cli.format, &json!({ "items": items }), Some(&table)).map(|s| (s, Some(hint)))
}

async fn cmd_regions<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    args: &RegionsArgs,
    stdin_reader: &mut R,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let phrases =
        collect_batch_phrases(&args.phrases, args.file.as_ref(), args.stdin, stdin_reader)?;
    let region_mode: RegionMode = args.mode.parse()?;
    let devices = parse_device_args(&args.devices)?;
    let filter_ids = parse_region_args(&args.filter_regions)?;

    let (tree, index) = if !args.no_names || !filter_ids.is_empty() {
        match client.regions_tree(false).await {
            Ok((t, _)) => {
                let idx = RegionIndex::from_tree(&t);
                (t, idx)
            }
            Err(_) => (Vec::new(), RegionIndex::default()),
        }
    } else {
        (Vec::new(), RegionIndex::default())
    };
    let filter_slice = (!filter_ids.is_empty()).then_some(filter_ids.as_slice());

    let template = RegionsParams {
        phrase: phrases[0].clone(),
        region_mode,
        devices,
    };

    if phrases.len() == 1 {
        let (resp, billing) = client.regions(&template, cli.no_cache).await?;
        if args.raw {
            let rows: Vec<Vec<String>> = resp
                .results
                .iter()
                .take(args.limit)
                .map(|r| {
                    vec![
                        r.region.clone(),
                        r.count.to_string(),
                        format!("{:.4}", r.share),
                        format!("{:.1}", r.affinity_index),
                    ]
                })
                .collect();
            let jsonl_items: Vec<Value> = resp
                .results
                .iter()
                .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
                .collect();
            let table = TableData {
                headers: vec![
                    "region".into(),
                    "count".into(),
                    "share".into(),
                    "affinity".into(),
                ],
                rows,
                jsonl_items,
                markdown_override: None,
            };
            let hint = CostHint::from_billing(&billing);
            return format_output(
                cli.format,
                &json!({ "phrase": template.phrase, "results": resp.results, "billing": billing }),
                Some(&table),
            )
            .map(|s| (s, Some(hint)));
        }

        let enriched = enrich_regions(&resp.results, &tree, &index, filter_slice, args.limit);
        let rows: Vec<Vec<String>> = enriched
            .top_by_volume
            .iter()
            .map(|r| {
                vec![
                    r.region_id.clone(),
                    r.region_name.clone(),
                    r.count.to_string(),
                    format!("{:.2}%", r.share),
                    format!("{:.0}%", r.affinity_index),
                ]
            })
            .collect();
        let jsonl_items: Vec<Value> = enriched
            .top_by_volume
            .iter()
            .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
            .collect();
        let table = TableData {
            headers: vec![
                "id".into(),
                "region".into(),
                "count".into(),
                "share".into(),
                "affinity".into(),
            ],
            rows,
            jsonl_items,
            markdown_override: None,
        };
        let payload = json!({
            "phrase": template.phrase,
            "regionMode": region_mode.short_name(),
            "regions": enriched.top_by_volume,
            "topByAffinity": enriched.top_by_affinity,
            "totalRows": enriched.total_rows,
            "billing": billing,
        });
        let hint = CostHint::from_billing(&billing);
        return format_output(cli.format, &payload, Some(&table)).map(|s| (s, Some(hint)));
    }

    let items = client
        .batch_regions(&phrases, &template, cli.no_cache)
        .await;
    let hint = CostHint::from_batch(&items);
    let jsonl_items: Vec<Value> = items
        .iter()
        .map(|i| serde_json::to_value(i).unwrap_or(Value::Null))
        .collect();
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|i| {
            if let Some(resp) = &i.data {
                vec![
                    i.phrase.clone(),
                    resp.results.len().to_string(),
                    "ok".into(),
                ]
            } else {
                vec![
                    i.phrase.clone(),
                    "0".into(),
                    i.error
                        .as_ref()
                        .map_or_else(|| "err".into(), |e| e.message.clone()),
                ]
            }
        })
        .collect();
    let table = TableData {
        headers: vec!["phrase".into(), "rows".into(), "status".into()],
        rows,
        jsonl_items,
        markdown_override: None,
    };
    format_output(cli.format, &json!({ "items": items }), Some(&table)).map(|s| (s, Some(hint)))
}

async fn cmd_region(
    cli: &Cli,
    client: &WordstatClient,
    action: &RegionAction,
) -> Result<String, WordstatError> {
    match action {
        RegionAction::Find { query, limit } => {
            if query.trim().is_empty() {
                return Err(WordstatError::Validation(
                    "query не должен быть пустым".to_owned(),
                ));
            }
            let (index, billing) = client.region_index(false).await?;
            let matches = index.find(query, *limit);
            let rows: Vec<Vec<String>> = matches
                .iter()
                .map(|m| {
                    vec![
                        m.id.clone(),
                        m.label.clone(),
                        m.path.join(" / "),
                        serde_json::to_string(&m.match_type)
                            .unwrap_or_default()
                            .trim_matches('"')
                            .to_owned(),
                    ]
                })
                .collect();
            let jsonl_items: Vec<Value> = matches
                .iter()
                .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
                .collect();
            let table = TableData {
                headers: vec!["id".into(), "label".into(), "path".into(), "match".into()],
                rows,
                jsonl_items,
                markdown_override: None,
            };
            format_output(
                cli.format,
                &json!({ "query": query, "matches": matches, "billing": billing }),
                Some(&table),
            )
        }
        RegionAction::Tree { depth, refresh } => {
            let d = (*depth).clamp(1, 5);
            let (tree, billing) = client.regions_tree(*refresh).await?;
            let trimmed = trim_tree(&tree, d);
            format_output(
                cli.format,
                &json!({ "depth": d, "regions": trimmed, "billing": billing }),
                None,
            )
        }
        RegionAction::Children { id, depth } => {
            let clean_id = parse_region_id_str(id)?;
            let d = (*depth).clamp(1, 5);
            let (tree, billing) = client.regions_tree(false).await?;
            let Some((node, children)) = children_of(&tree, &clean_id, d) else {
                return Err(WordstatError::Validation(format!(
                    "Регион {clean_id} не найден"
                )));
            };
            format_output(
                cli.format,
                &json!({
                    "region": { "id": node.id, "label": node.label },
                    "children": children,
                    "billing": billing
                }),
                None,
            )
        }
        RegionAction::Refresh => {
            let (tree, billing) = client.regions_tree(true).await?;
            let idx = RegionIndex::from_tree(&tree);
            format_output(
                cli.format,
                &json!({ "refreshed": true, "regionsCount": idx.len(), "billing": billing }),
                None,
            )
        }
    }
}

async fn cmd_cluster(
    cli: &Cli,
    client: &WordstatClient,
    args: &ClusterArgs,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let (items, base_phrase, billing, hint) = if let Some(path) = &args.from_file {
        let raw_text = std::fs::read_to_string(path)?;
        let val: Value = serde_json::from_str(&raw_text).map_err(|e| {
            WordstatError::Validation(format!("Некорректный JSON в файле {}: {e}", path.display()))
        })?;
        let (list, inferred_base) = extract_items_from_json(&val)?;
        let base = args
            .base_phrase
            .clone()
            .or_else(|| args.phrase.clone())
            .or(inferred_base)
            .unwrap_or_default();
        (
            list,
            base,
            json!({ "method": "LocalCluster", "costKopecks": 0, "estimatedCostRub": 0.0, "cached": true, "apiCalls": 0 }),
            CostHint {
                cost_kopecks: 0,
                api_calls: 0,
                cache_hits: 1,
            },
        )
    } else {
        let phrase = args.phrase.as_deref().ok_or_else(|| {
            WordstatError::Validation("Укажите фразу или --from-file <JSON>".to_owned())
        })?;
        let region_ids = parse_region_args(&args.regions)?;
        let devices = parse_device_args(&args.devices)?;
        let (resp, bill) = client
            .top_requests(
                &TopRequestsParams {
                    phrase: phrase.to_owned(),
                    num_phrases: args.num_phrases,
                    region_ids,
                    devices,
                },
                cli.no_cache,
            )
            .await?;
        let base = args
            .base_phrase
            .clone()
            .unwrap_or_else(|| phrase.to_owned());
        let hint = CostHint::from_billing(&bill);
        (
            resp.results,
            base,
            serde_json::to_value(bill).unwrap_or(Value::Null),
            hint,
        )
    };

    let clusters = cluster_phrases(&items, &base_phrase, args.max_clusters);
    let rows: Vec<Vec<String>> = clusters
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                c.total_count.to_string(),
                format!("{:.1}%", c.share_pct),
                c.phrase_count.to_string(),
                c.suggested_headline.clone(),
            ]
        })
        .collect();
    let jsonl_items: Vec<Value> = clusters
        .iter()
        .map(|c| serde_json::to_value(c).unwrap_or(Value::Null))
        .collect();
    let table = TableData {
        headers: vec![
            "cluster".into(),
            "count".into(),
            "share".into(),
            "phrases".into(),
            "headline".into(),
        ],
        rows,
        jsonl_items,
        markdown_override: None,
    };
    format_output(
        cli.format,
        &json!({ "basePhrase": base_phrase, "clusters": clusters, "billing": billing }),
        Some(&table),
    )
    .map(|s| (s, Some(hint)))
}

fn extract_items_from_json(
    val: &Value,
) -> Result<(Vec<PhraseCount>, Option<String>), WordstatError> {
    if val.is_array() {
        let list: Vec<PhraseCount> = serde_json::from_value(val.clone())
            .map_err(|e| WordstatError::Validation(format!("Некорректный массив фраз: {e}")))?;
        return Ok((list, None));
    }
    if let Some(obj) = val.as_object() {
        let base = obj.get("phrase").and_then(Value::as_str).map(str::to_owned);
        if let Some(results) = obj.get("results") {
            let list: Vec<PhraseCount> = serde_json::from_value(results.clone())
                .map_err(|e| WordstatError::Validation(format!("Некорректный results: {e}")))?;
            return Ok((list, base));
        }
        if let Some(items) = obj.get("items") {
            let list: Vec<PhraseCount> = serde_json::from_value(items.clone())
                .map_err(|e| WordstatError::Validation(format!("Некорректный items: {e}")))?;
            return Ok((list, base));
        }
        if let Ok(resp) = serde_json::from_value::<TopRequestsApiResponse>(val.clone()) {
            return Ok((resp.results, base));
        }
    }
    Err(WordstatError::Validation(
        "JSON должен быть массивом {phrase, count} или объектом с полем results/items".to_owned(),
    ))
}

async fn cmd_report(
    cli: &Cli,
    client: &WordstatClient,
    args: &ReportArgs,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let region_ids = parse_region_args(&args.regions)?;
    let devices = parse_device_args(&args.devices)?;
    let report = build_demand_report(
        client,
        &DemandReportOptions {
            phrase: args.phrase.clone(),
            region_ids,
            devices,
            num_phrases: args.num_phrases,
            include_dynamics: !args.no_dynamics,
            include_regions: !args.no_regions,
            months: args.months,
            exclude_tokens: args.exclude_tokens.clone(),
            no_cache: cli.no_cache,
        },
    )
    .await?;

    let md = render_report_markdown(&report);
    let rows = vec![
        vec!["totalCount".into(), report.top.total_count.to_string()],
        vec![
            "addressableDemand".into(),
            report.top.addressable_demand.to_string(),
        ],
        vec![
            "noiseSharePct".into(),
            format!("{:.1}%", report.top.noise_share_pct),
        ],
        vec![
            "costRub".into(),
            format!("{:.2}", report.billing.total_cost_rub),
        ],
    ];
    let table = TableData {
        headers: vec!["metric".into(), "value".into()],
        rows,
        jsonl_items: vec![serde_json::to_value(&report).unwrap_or(Value::Null)],
        markdown_override: Some(md),
    };
    let hint = CostHint {
        cost_kopecks: report.billing.total_cost_kopecks,
        api_calls: report.billing.api_calls,
        cache_hits: report.billing.cache_hits,
    };
    format_output(cli.format, &report, Some(&table)).map(|s| (s, Some(hint)))
}

fn cmd_operator(cli: &Cli, action: &OperatorAction) -> Result<String, WordstatError> {
    match action {
        OperatorAction::Validate { phrase, target } => {
            let t = PhraseTarget::parse(target)?;
            validate_phrase(phrase, t)?;
            format_output(
                cli.format,
                &json!({ "valid": true, "phrase": phrase, "target": t }),
                None,
            )
        }
        OperatorAction::Build {
            base_phrase,
            target,
            exact,
            order,
            alternatives,
            fixed_forms,
            stop_words,
            exclude_words,
        } => {
            let t = PhraseTarget::parse(target)?;
            let built = build_phrase(BuildPhraseInput {
                base_phrase: base_phrase.clone(),
                target: Some(t),
                exact_word_count: *exact,
                fixed_word_order: *order,
                alternatives: alternatives.clone(),
                fixed_forms: fixed_forms.clone(),
                required_stop_words: stop_words.clone(),
                exclude_words: exclude_words.clone(),
            })?;
            format_output(cli.format, &built, None)
        }
    }
}

async fn cmd_raw(
    cli: &Cli,
    client: &WordstatClient,
    args: &RawArgs,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let body =
        match &args.body {
            Some(raw) => Some(serde_json::from_str::<Value>(raw).map_err(|e| {
                WordstatError::Validation(format!("Некорректный JSON в --body: {e}"))
            })?),
            None => None,
        };
    let (data, billing) = client.raw_request(&args.path, body, cli.no_cache).await?;
    let hint = CostHint::from_billing(&billing);
    format_output(
        cli.format,
        &json!({ "data": data, "billing": billing }),
        None,
    )
    .map(|s| (s, Some(hint)))
}

fn cmd_cache(
    cli: &Cli,
    client: &WordstatClient,
    action: &CacheAction,
) -> Result<String, WordstatError> {
    match action {
        CacheAction::Stats => {
            let stats = client.store().cache_stats()?;
            format_output(cli.format, &stats, None)
        }
        CacheAction::Clear { endpoint } => {
            let removed = client.store().cache_clear(endpoint.as_deref())?;
            format_output(
                cli.format,
                &json!({ "removed": removed, "endpoint": endpoint }),
                None,
            )
        }
        CacheAction::Prune => {
            let removed = client.store().cache_prune()?;
            format_output(cli.format, &json!({ "pruned": removed }), None)
        }
    }
}

fn cmd_budget(
    cli: &Cli,
    client: &WordstatClient,
    args: &BudgetArgs,
) -> Result<String, WordstatError> {
    let folder = (!args.all_folders)
        .then_some(client.config().folder_id.as_deref())
        .flatten();
    let status = client
        .store()
        .budget_status(folder, client.config().budget)?;
    format_output(cli.format, &status, None)
}

async fn cmd_doctor(
    cli: &Cli,
    client: &WordstatClient,
    args: &DoctorArgs,
) -> Result<String, WordstatError> {
    let cfg = client.config();
    let cache = client.store().cache_stats()?;
    let budget = client
        .store()
        .budget_status(cfg.folder_id.as_deref(), cfg.budget)?;

    let live = if args.live {
        let started = Instant::now();
        let (tree, billing) = client.regions_tree(true).await?;
        let idx = RegionIndex::from_tree(&tree);
        Some(json!({
            "ok": true,
            "regionsCount": idx.len(),
            "latencyMs": u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            "billing": billing,
        }))
    } else {
        None
    };

    let payload = json!({
        "config": cfg.redacted_status(),
        "cache": cache,
        "budget": budget,
        "live": live,
    });
    format_output(cli.format, &payload, None)
}

fn collect_batch_phrases<R: BufRead>(
    positional: &[String],
    file: Option<&PathBuf>,
    from_stdin: bool,
    stdin_reader: &mut R,
) -> Result<Vec<String>, WordstatError> {
    let mut phrases = Vec::new();
    for p in positional {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            phrases.push(trimmed.to_owned());
        }
    }
    if let Some(path) = file {
        let content = std::fs::read_to_string(path)?;
        for line in content.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                phrases.push(trimmed.to_owned());
            }
        }
    }
    if from_stdin {
        let mut line = String::new();
        loop {
            line.clear();
            let n = stdin_reader.read_line(&mut line)?;
            if n == 0 {
                break;
            }
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                phrases.push(trimmed.to_owned());
            }
        }
    }
    if phrases.is_empty() {
        return Err(WordstatError::Validation(
            "Передайте минимум одну фразу (аргументом, --file или --stdin)".to_owned(),
        ));
    }
    Ok(phrases)
}

fn parse_region_args(raw: &[String]) -> Result<Vec<String>, WordstatError> {
    raw.iter().map(|s| parse_region_id_str(s)).collect()
}

fn parse_device_args(raw: &[String]) -> Result<Vec<Device>, WordstatError> {
    raw.iter().map(|s| s.parse::<Device>()).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[tokio::test]
    async fn completions_and_operator_validate_run_cleanly() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_cli_with_io(
            ["wordstat", "--db", ":memory:", "completions", "zsh"],
            Cursor::new(Vec::new()),
            &mut out,
            &mut err,
            false,
        )
        .await;
        assert_eq!(code, 0);
        assert!(String::from_utf8_lossy(&out).contains("#compdef wordstat"));

        out.clear();
        let code = run_cli_with_io(
            [
                "wordstat",
                "--db",
                ":memory:",
                "operator",
                "validate",
                "работа +из дома",
                "--target",
                "dynamics",
            ],
            Cursor::new(Vec::new()),
            &mut out,
            &mut err,
            false,
        )
        .await;
        assert_eq!(code, 0);
        assert!(String::from_utf8_lossy(&out).contains("\"valid\":true"));
    }

    #[tokio::test]
    async fn operator_validate_error_exits_with_code_2() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_cli_with_io(
            [
                "wordstat",
                "--db",
                ":memory:",
                "operator",
                "validate",
                "\"точная фраза\"",
                "--target",
                "dynamics",
            ],
            Cursor::new(Vec::new()),
            &mut out,
            &mut err,
            false,
        )
        .await;
        assert_eq!(code, 2);
        assert!(String::from_utf8_lossy(&err).contains("validation_error"));
    }

    #[tokio::test]
    async fn covers_in_memory_mcp_cli_parse_errors_and_extract_items() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mcp_input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n";
        let code = run_cli_with_io(
            ["wordstat", "--db", ":memory:", "mcp"],
            Cursor::new(mcp_input.to_vec()),
            &mut out,
            &mut err,
            true,
        )
        .await;
        assert_eq!(code, 0);
        assert!(String::from_utf8_lossy(&out).contains("\"id\":1"));

        out.clear();
        err.clear();
        let bad_flag = run_cli_with_io(
            ["wordstat", "--no-such-flag"],
            Cursor::new(Vec::new()),
            &mut out,
            &mut err,
            false,
        )
        .await;
        assert_eq!(bad_flag, 2);

        let missing_phrase = run_cli_with_io(
            ["wordstat", "--db", ":memory:", "top"],
            Cursor::new(Vec::new()),
            &mut out,
            &mut err,
            false,
        )
        .await;
        assert_eq!(missing_phrase, 2);

        let missing_cluster = run_cli_with_io(
            ["wordstat", "--db", ":memory:", "cluster"],
            Cursor::new(Vec::new()),
            &mut out,
            &mut err,
            false,
        )
        .await;
        assert_eq!(missing_cluster, 2);

        let (arr_items, arr_base) =
            extract_items_from_json(&json!([{"phrase": "а", "count": 5}])).expect("arr");
        assert_eq!(arr_items.len(), 1);
        assert!(arr_base.is_none());

        let (obj_items, obj_base) = extract_items_from_json(
            &json!({"phrase": "б", "items": [{"phrase": "в", "count": 1}]}),
        )
        .expect("items");
        assert_eq!(obj_items.len(), 1);
        assert_eq!(obj_base.as_deref(), Some("б"));

        let (fallback_items, _) = extract_items_from_json(&json!({})).expect("default");
        assert!(fallback_items.is_empty());
        assert!(extract_items_from_json(&json!("bad")).is_err());
    }
}
