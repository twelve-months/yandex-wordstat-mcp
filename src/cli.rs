// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Full `wordstat` CLI parser, batch input loader, and command dispatcher.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anstyle::{Effects, Style};
use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use serde_json::{Value, json};

use crate::analytics::{
    AnalyzeOptions, IntentKind, analyze_dynamics, analyze_top, cluster_phrases,
    diff_region_snapshots, diff_top_snapshots, enrich_regions,
};
use crate::client::{BatchItem, CostEstimate, WordstatClient, build_regions_body, build_top_body};
use crate::config::Config;
use crate::error::WordstatError;
use crate::format::{
    CellTone, ColorChoice, ColumnAlign, OutputFormat, RichTable, StyledCell, TableData,
    apply_utf8_bom, format_int, format_output_with_color, render_bar, render_dynamics_svg,
    render_line_chart, render_sparkline, resolve_color,
};
use crate::mcp::server::McpServer;
use crate::operators::{BuildPhraseInput, PhraseTarget, build_phrase, validate_phrase};
use crate::regions::{MatchType, RegionIndex, children_of, trim_tree};
use crate::report::{
    CompareOptions, CompareRegionsOptions, CompareReport, DemandReportOptions,
    build_compare_regions_report, build_compare_report, build_demand_report,
    build_frequency_tier_queries, build_strict_order_query, fetch_device_split,
    fetch_frequency_tiers_with_options, render_compare_markdown, render_report_html,
    render_report_markdown, strip_unsupported_dynamics_ops,
};
use crate::store::StateStore;
use crate::types::{
    BillingMeta, Device, DynamicsParams, OperationKind, Period, PhraseCount, RegionMode,
    RegionsApiResponse, RegionsParams, TopRequestsApiResponse, TopRequestsParams,
    parse_region_id_str,
};

/// Help UI language (`ru` default, `en` English).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum UiLang {
    /// Russian help output.
    #[default]
    Ru,
    /// English help output.
    En,
}

/// Fast native CLI and MCP server for Yandex Wordstat (Search API v2).
#[derive(Debug, Parser)]
#[command(
    name = "wordstat",
    version,
    about = "Fast native CLI and MCP server for Yandex Wordstat (Search API v2)"
)]
pub struct Cli {
    /// Output format.
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Json)]
    pub format: OutputFormat,

    /// ANSI color mode for `--format table` and stderr cost hints.
    #[arg(long, global = true, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,

    /// CLI help language (`ru` default, `en` English).
    #[arg(long, global = true, value_enum, env = "WORDSTAT_LANG", default_value_t = UiLang::Ru)]
    pub lang: UiLang,

    /// Estimate cache hits and cost without executing paid API calls.
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// Prepend UTF-8 BOM to CSV/TSV output for Excel Cyrillic compatibility.
    #[arg(long, global = true)]
    pub bom: bool,

    /// Bypass SQLite cache and fetch fresh responses from Yandex Cloud.
    #[arg(long, global = true)]
    pub no_cache: bool,

    /// Override SQLite cache and budget ledger database path.
    #[arg(long, global = true, value_name = "PATH")]
    pub db: Option<PathBuf>,

    /// Override HTTP request timeout per attempt in milliseconds (>= 100).
    #[arg(long, global = true, value_name = "MS")]
    pub timeout_ms: Option<u64>,

    /// Write formatted command output to a file path, `auto`, or directory without overwriting.
    #[arg(long, short = 'o', global = true, value_name = "PATH")]
    pub output: Option<PathBuf>,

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
    /// Compare 2..=20 phrases/brands OR one phrase across `--by-region`.
    Compare(CompareArgs),
    /// Compare the two latest historical SQLite snapshots for a phrase or regions.
    Diff(DiffArgs),
    /// Check broad vs `"quoted"` vs `"!exact"` demand tiers ("матрёшка").
    Exact(ExactArgs),
    /// Compare demand split across desktop, smartphone, and tablet traffic.
    Devices(DevicesArgs),
    /// Export clustered ad groups & minus-words to Excel/Direct CSV.
    Export(ExportArgs),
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
    /// Run the MCP server over stdio or local Streamable HTTP.
    Mcp(McpArgs),
}

/// Arguments for `wordstat mcp`.
#[derive(Debug, Args)]
pub struct McpArgs {
    /// Serve local Streamable HTTP (`/mcp`, `/healthz`) instead of stdio JSON-RPC.
    #[arg(long)]
    pub http: bool,
    /// Bind host for `--http` (loopback required unless `--allow-non-loopback`).
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
    /// Bind TCP port for `--http`.
    #[arg(long, default_value_t = 8787)]
    pub port: u16,
    /// Explicit opt-in to bind `--http` to non-loopback interfaces.
    #[arg(long)]
    pub allow_non_loopback: bool,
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
    /// Collapse word-order permutations (`купить кофемашину` = `кофемашину купить`).
    #[arg(long)]
    pub dedupe_order: bool,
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
    /// Read phrases (strings or `{phrase, ...}` objects) from JSON preserving input metadata.
    #[arg(long, value_name = "PATH")]
    pub from_json: Option<PathBuf>,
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
    /// Export standalone responsive `charts-rs` SVG trend chart (file path, `auto`, or directory).
    #[arg(long, value_name = "PATH")]
    pub svg: Option<PathBuf>,
    /// Read phrases line-by-line from file.
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// Read phrases (strings or `{phrase, ...}` objects) from JSON preserving input metadata.
    #[arg(long, value_name = "PATH")]
    pub from_json: Option<PathBuf>,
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
    /// Restrict results to descendants of these regions (`--filter-region` / `--within-region`, ID or name).
    #[arg(long = "filter-region", alias = "within-region")]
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
    /// Read phrases (strings or `{phrase, ...}` objects) from JSON preserving input metadata.
    #[arg(long, value_name = "PATH")]
    pub from_json: Option<PathBuf>,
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
    /// Include broad / `"quoted"` / `"!exact"` frequency tiers (+0.04 RUB uncached).
    #[arg(long)]
    pub exact_check: bool,
    /// Include `desktop` / `phone` / `tablet` device split (+0.06 RUB uncached).
    #[arg(long)]
    pub devices_split: bool,
    /// Export standalone responsive `charts-rs` SVG trend chart (file path, `auto`, or directory).
    #[arg(long, value_name = "PATH")]
    pub svg: Option<PathBuf>,
    /// Export self-contained printable HTML consulting report (file path, `auto`, or directory).
    #[arg(long, value_name = "PATH")]
    pub html: Option<PathBuf>,
    /// Extra tokens treated as noise (repeatable).
    #[arg(long = "exclude")]
    pub exclude_tokens: Vec<String>,
}

/// Arguments for `wordstat compare`.
#[derive(Debug, Args)]
pub struct CompareArgs {
    /// Phrases/brands to compare (2..=20), or one phrase when `--by-region` is set.
    pub phrases: Vec<String>,
    /// Region ID or name filter applied to all phrases (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Compare a single phrase across these 2..=20 regions separately (repeatable).
    #[arg(long = "by-region")]
    pub by_regions: Vec<String>,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Also fetch monthly dynamics and YoY change per item.
    #[arg(long)]
    pub with_dynamics: bool,
    /// Months of history for `--with-dynamics` (default 12).
    #[arg(long, default_value_t = 12)]
    pub months: u16,
    /// Also compare strict `"!exact"` word-form demand.
    #[arg(long)]
    pub with_exact: bool,
    /// Read phrases line-by-line from file.
    #[arg(long)]
    pub file: Option<PathBuf>,
    /// Read phrases line-by-line from stdin.
    #[arg(long)]
    pub stdin: bool,
}

/// Arguments for `wordstat diff`.
#[derive(Debug, Args)]
pub struct DiffArgs {
    /// Search phrase whose historical snapshots should be compared.
    pub phrase: String,
    /// Diff mode: top (phrases) or regions.
    #[arg(long, default_value = "top")]
    pub mode: String,
    /// Region ID or name filter (repeatable, used for `--mode top`).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Phrase depth for `--mode top` (must match the stored snapshot).
    #[arg(long, default_value_t = 50)]
    pub num_phrases: u16,
    /// Grouping mode for `--mode regions`: all, cities, regions.
    #[arg(long, default_value = "all")]
    pub region_mode: String,
    /// Fetch a fresh live response first (no-cache) and diff against previous snapshot.
    #[arg(long)]
    pub refresh: bool,
    /// Maximum rows to include in each change section.
    #[arg(long, default_value_t = 15)]
    pub limit: usize,
}

/// Arguments for `wordstat exact`.
#[derive(Debug, Args)]
pub struct ExactArgs {
    /// Target phrase to measure across broad, `"quoted"`, and `"!exact"` modes.
    pub phrase: String,
    /// Region ID filter (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Also measure 4th fixed-order tier `"[!word1 !word2]"` (+0.02 RUB uncached).
    #[arg(long)]
    pub strict_order: bool,
}

/// Arguments for `wordstat devices`.
#[derive(Debug, Args)]
pub struct DevicesArgs {
    /// Target phrase to compare across desktop, smartphone, and tablet traffic.
    pub phrase: String,
    /// Region ID filter (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
}

/// Arguments for `wordstat export`.
#[derive(Debug, Args)]
pub struct ExportArgs {
    /// Phrase to fetch if `--from-file` is not supplied.
    pub phrase: Option<String>,
    /// Pre-fetched JSON file (`topRequests` output) for zero-cost export.
    #[arg(long)]
    pub from_file: Option<PathBuf>,
    /// Write UTF-8 BOM CSV file to disk (file path, `auto`, or directory).
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Optional path (`auto`, directory, or file) to write extracted negative keywords (one per line).
    #[arg(long)]
    pub minus_out: Option<PathBuf>,
    /// Phrases to request when fetching online.
    #[arg(long, default_value_t = 100)]
    pub num_phrases: u16,
    /// Region ID filter (repeatable).
    #[arg(long = "region")]
    pub regions: Vec<String>,
    /// Device filter (repeatable).
    #[arg(long = "device")]
    pub devices: Vec<String>,
    /// Maximum clusters to generate.
    #[arg(long, default_value_t = 15)]
    pub max_clusters: usize,
    /// Extra negative tokens (repeatable).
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
    let out_tty = stdout.is_terminal();
    let err_tty = stderr.is_terminal();
    run_cli_inner(
        std::env::args_os(),
        stdin.lock(),
        &mut stdout,
        &mut stderr,
        false,
        out_tty,
        err_tty,
    )
    .await
}

/// Executes the CLI with explicit arguments and I/O streams (used directly in tests).
pub async fn run_cli_with_io<I, T, R, W, E>(
    args: I,
    stdin_reader: R,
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
    run_cli_inner(
        args,
        stdin_reader,
        stdout,
        stderr,
        in_memory_mcp_for_test,
        false,
        false,
    )
    .await
}

async fn run_cli_inner<I, T, R, W, E>(
    args: I,
    mut stdin_reader: R,
    stdout: &mut W,
    stderr: &mut E,
    in_memory_mcp_for_test: bool,
    out_tty: bool,
    err_tty: bool,
) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    R: BufRead,
    W: Write,
    E: Write,
{
    let raw_args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let help_lang = detect_help_lang(&raw_args);
    let mut cmd = Cli::command();
    if help_lang == UiLang::Ru {
        cmd = localize_clap_ru(cmd);
    }
    let matches = match cmd.try_get_matches_from(&raw_args) {
        Ok(m) => m,
        Err(err) => {
            let code = err.exit_code();
            if err.use_stderr() {
                let _ = write!(stderr, "{err}");
            } else {
                let _ = write!(stdout, "{err}");
            }
            return code;
        }
    };
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(c) => c,
        Err(err) => {
            let code = err.exit_code();
            let _ = write!(stderr, "{err}");
            return code;
        }
    };

    let no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());
    let use_color = resolve_color(cli.color, out_tty, no_color);
    let use_err_color = resolve_color(cli.color, err_tty, no_color);

    let mut config = Config::load_or_degraded_from_env();
    if let Some(db) = &cli.db {
        config.db_path.clone_from(db);
    }
    if let Some(ms) = cli.timeout_ms {
        if ms < 100 {
            let err = WordstatError::Validation("--timeout-ms должен быть >= 100".to_owned());
            emit_error(cli.format, stderr, &err);
            return err.exit_code();
        }
        config.timeout_ms = ms;
    }

    if let Command::Mcp(mcp_args) = &cli.command {
        let client = match WordstatClient::new(config) {
            Ok(c) => Arc::new(c),
            Err(err) => {
                let _ = writeln!(stderr, "Критическая ошибка инициализации MCP: {err}");
                return err.exit_code();
            }
        };
        if mcp_args.http {
            let opts = crate::mcp::http::McpHttpOptions {
                host: mcp_args.host.clone(),
                port: mcp_args.port,
                allow_non_loopback: mcp_args.allow_non_loopback,
            };
            return match crate::mcp::http::serve_http(client, opts).await {
                Ok(()) => 0,
                Err(err) => {
                    let _ = writeln!(stderr, "Ошибка MCP HTTP: {err}");
                    err.exit_code()
                }
            };
        }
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

    match dispatch_command(&cli, &client, &mut stdin_reader, use_color).await {
        Ok((output, cost_hint)) => {
            if let Some(out_path) = &cli.output {
                let to_write =
                    if cli.bom || matches!(cli.format, OutputFormat::Csv | OutputFormat::Tsv) {
                        apply_utf8_bom(output, true)
                    } else {
                        output
                    };
                let (kind, phrase_hint, region_hint) = command_artifact_hints(&cli.command);
                let resolved_out = resolve_artifact_path(
                    out_path,
                    &phrase_hint,
                    region_hint.as_deref(),
                    kind,
                    format_extension(cli.format),
                );
                if let Err(err) = write_text_artifact(&resolved_out, &to_write) {
                    emit_error(cli.format, stderr, &err);
                    return err.exit_code();
                }
                if !cli.quiet {
                    let _ = writeln!(stderr, "[wordstat] сохранено в {}", resolved_out.display());
                }
            } else if !output.is_empty() {
                let _ = writeln!(stdout, "{output}");
            }
            if let Some(hint) = cost_hint {
                emit_cost_hint(&cli, &client, stderr, hint, use_err_color);
            }
            0
        }
        Err(err) => {
            emit_error(cli.format, stderr, &err);
            err.exit_code()
        }
    }
}

#[derive(Clone, Copy)]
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

fn emit_cost_hint<E: Write>(
    cli: &Cli,
    client: &WordstatClient,
    stderr: &mut E,
    hint: CostHint,
    use_color: bool,
) {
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
    if use_color {
        let dim = Style::new() | Effects::DIMMED;
        let bold = Style::new().bold();
        let _ = writeln!(
            stderr,
            "{dim}[wordstat]{dim:#} стоимость: {bold}{cost_rub:.2} ₽{bold:#} (API: {}, кэш: {}){suffix}",
            hint.api_calls, hint.cache_hits
        );
    } else {
        let _ = writeln!(
            stderr,
            "[wordstat] стоимость: {cost_rub:.2} ₽ (API: {}, кэш: {}){suffix}",
            hint.api_calls, hint.cache_hits
        );
    }
}

fn emit_cli<T: serde::Serialize>(
    cli: &Cli,
    use_color: bool,
    payload: &T,
    table: Option<&TableData>,
) -> Result<String, WordstatError> {
    let rendered = format_output_with_color(cli.format, payload, table, use_color)?;
    Ok(apply_utf8_bom(
        rendered,
        cli.bom && matches!(cli.format, OutputFormat::Csv | OutputFormat::Tsv),
    ))
}

fn detect_help_lang(raw_args: &[OsString]) -> UiLang {
    let mut i = 0;
    while i < raw_args.len() {
        let s = raw_args[i].to_string_lossy();
        if let Some(val) = s.strip_prefix("--lang=") {
            return if val.eq_ignore_ascii_case("en") {
                UiLang::En
            } else {
                UiLang::Ru
            };
        }
        if s == "--lang"
            && let Some(next) = raw_args.get(i + 1)
        {
            return if next.to_string_lossy().eq_ignore_ascii_case("en") {
                UiLang::En
            } else {
                UiLang::Ru
            };
        }
        i += 1;
    }
    match std::env::var("WORDSTAT_LANG") {
        Ok(v) if v.trim().eq_ignore_ascii_case("en") => UiLang::En,
        _ => UiLang::Ru,
    }
}

fn localize_clap_ru(cmd: clap::Command) -> clap::Command {
    const SUB_ABOUT: &[(&str, &str)] = &[
        (
            "top",
            "Популярные и похожие запросы + анализ интента и минус-слов",
        ),
        (
            "dynamics",
            "Динамика спроса по периодам + кривая, сезонность и YoY",
        ),
        (
            "regions",
            "Распределение спроса по регионам/городам + affinityIndex",
        ),
        ("region", "Бесплатный поиск ID регионов и дерево регионов"),
        (
            "cluster",
            "Локальная кластеризация фраз по модификаторам в группы",
        ),
        (
            "report",
            "Комплексный консультационный отчёт (Markdown + Mermaid)",
        ),
        (
            "compare",
            "Сравнение 2–20 фраз/брендов или фразы по регионам (--by-region)",
        ),
        (
            "diff",
            "Сравнение с прошлым сохранённым снимком в SQLite (рост, спад, новые фразы)",
        ),
        (
            "exact",
            "Матрёшка частотности: базовая vs \"фразовая\" vs \"!точная\"",
        ),
        (
            "devices",
            "Распределение спроса по устройствам (desktop / phone / tablet)",
        ),
        (
            "export",
            "Экспорт кластеров и минус-слов для Excel (UTF-8 BOM) и Директа",
        ),
        ("operator", "Оффлайн-проверка и сборка операторов Вордстата"),
        (
            "raw",
            "Прямой POST-запрос на /v2/wordstat/* с защитой от SSRF",
        ),
        ("cache", "Статистика и очистка SQLite-кэша ответов"),
        ("budget", "Траты за 1 час / 24 часа и лимиты расходов (₽)"),
        (
            "doctor",
            "Диагностика конфигурации, базы SQLite и подключения к API",
        ),
        (
            "completions",
            "Генерация автодополнения для оболочки (zsh, bash, fish)",
        ),
        (
            "mcp",
            "Запуск MCP-сервера (stdio JSON-RPC или --http на 127.0.0.1)",
        ),
    ];
    const ARG_HELP: &[(&str, &str)] = &[
        (
            "format",
            "Формат вывода (json, pretty, jsonl, csv, tsv, table, markdown)",
        ),
        ("color", "Цвета ANSI в терминале (--format table и stderr)"),
        ("lang", "Язык справки --help (ru или en)"),
        (
            "dry_run",
            "Оценить число API-вызовов и стоимость без платных запросов",
        ),
        (
            "bom",
            "Добавить UTF-8 BOM для корректного открытия CSV/TSV в Excel",
        ),
        (
            "no_cache",
            "Пропустить локальный кэш SQLite и запросить свежие данные",
        ),
        ("db", "Путь к SQLite-файлу кэша и журнала бюджета"),
        (
            "timeout_ms",
            "Таймаут HTTP-запроса на попытку в мс (>= 100)",
        ),
        (
            "output",
            "Сохранить вывод в файл, `auto` или каталог (без перезаписи)",
        ),
        (
            "svg",
            "Сохранить SVG-график (`charts-rs`) в файл, `auto` или каталог",
        ),
        (
            "html",
            "Сохранить печатный HTML-отчёт в файл, `auto` или каталог",
        ),
        (
            "out",
            "Сохранить CSV с UTF-8 BOM в файл, `auto` или каталог",
        ),
        (
            "minus_out",
            "Сохранить минус-слова в файл, `auto` или каталог",
        ),
        (
            "filter_regions",
            "Ограничить выдачу дочерними регионами (--within-region, ID или название)",
        ),
        (
            "dedupe_order",
            "Схлопывать перестановки слов («купить Х» = «Х купить»)",
        ),
        (
            "strict_order",
            "Добавить 4-й срез с фиксированным порядком слов «[!...]»",
        ),
        ("quiet", "Скрыть строку стоимости и трат в stderr"),
    ];

    let mut out = cmd
        .about("Быстрый нативный CLI и MCP-сервер для Яндекс Вордстата (Search API v2)")
        .mut_args(|a| {
            let id = a.get_id().as_str();
            if let Some((_, txt)) = ARG_HELP.iter().find(|(k, _)| *k == id) {
                a.help(*txt)
            } else {
                a
            }
        });
    for (name, txt) in SUB_ABOUT {
        out = out.mut_subcommand(name, |sub| sub.about(*txt));
    }
    out
}

fn emit_dry_run(
    cli: &Cli,
    client: &WordstatClient,
    use_color: bool,
    op: OperationKind,
    payloads: &[Value],
) -> Result<(String, Option<CostHint>), WordstatError> {
    let est = client.estimate_requests(op, payloads, cli.no_cache)?;
    render_dry_run(cli, use_color, &est)
}

fn emit_multi_dry_run(
    cli: &Cli,
    client: &WordstatClient,
    use_color: bool,
    label: &str,
    groups: &[(OperationKind, Vec<Value>)],
) -> Result<(String, Option<CostHint>), WordstatError> {
    let mut total_requests = 0_usize;
    let mut cache_hits = 0_usize;
    let mut api_calls = 0_usize;
    let mut estimated_cost_kopecks = 0_i64;

    for (op, payloads) in groups {
        if payloads.is_empty() {
            continue;
        }
        let part = client.estimate_requests(*op, payloads, cli.no_cache)?;
        total_requests = total_requests.saturating_add(part.total_requests);
        cache_hits = cache_hits.saturating_add(part.cache_hits);
        api_calls = api_calls.saturating_add(part.api_calls);
        estimated_cost_kopecks = estimated_cost_kopecks.saturating_add(part.estimated_cost_kopecks);
    }

    let folder = client.config().folder_id.as_deref();
    let status = client
        .store()
        .budget_status(folder, client.config().budget)?;
    let (within_budget, budget_warning) =
        crate::client::evaluate_budget_cap(&status, client.config().budget, estimated_cost_kopecks);

    let est = CostEstimate {
        operation: label.to_owned(),
        total_requests,
        cache_hits,
        api_calls,
        estimated_cost_kopecks,
        estimated_cost_rub: estimated_cost_kopecks as f64 / 100.0,
        spent_hour_rub: status.spent_hour_rub,
        spent_day_rub: status.spent_day_rub,
        within_budget,
        budget_warning,
    };
    render_dry_run(cli, use_color, &est)
}

fn render_dry_run(
    cli: &Cli,
    use_color: bool,
    est: &CostEstimate,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let rich_rows = vec![
        vec![
            StyledCell::plain("Операция"),
            StyledCell::plain(&est.operation),
        ],
        vec![
            StyledCell::plain("Всего запросов"),
            StyledCell::new(
                format_int(i64::try_from(est.total_requests).unwrap_or(i64::MAX)),
                CellTone::Strong,
            ),
        ],
        vec![
            StyledCell::plain("В кэше (0 ₽)"),
            StyledCell::new(
                format_int(i64::try_from(est.cache_hits).unwrap_or(i64::MAX)),
                CellTone::Good,
            ),
        ],
        vec![
            StyledCell::plain("Новых в API"),
            StyledCell::new(
                format_int(i64::try_from(est.api_calls).unwrap_or(i64::MAX)),
                CellTone::Accent,
            ),
        ],
        vec![
            StyledCell::plain("Оценка стоимости"),
            StyledCell::new(format!("{:.2} ₽", est.estimated_cost_rub), CellTone::Strong),
        ],
        vec![
            StyledCell::plain("Проходит ли бюджет"),
            StyledCell::new(
                if est.within_budget { "да" } else { "нет" },
                if est.within_budget {
                    CellTone::Good
                } else {
                    CellTone::Warn
                },
            ),
        ],
    ];
    let csv_rows = vec![
        vec!["operation".into(), est.operation.clone()],
        vec!["totalRequests".into(), est.total_requests.to_string()],
        vec!["cacheHits".into(), est.cache_hits.to_string()],
        vec!["apiCalls".into(), est.api_calls.to_string()],
        vec![
            "estimatedCostRub".into(),
            format!("{:.2}", est.estimated_cost_rub),
        ],
        vec!["withinBudget".into(), est.within_budget.to_string()],
    ];
    let table = TableData {
        headers: vec!["metric".into(), "value".into()],
        rows: csv_rows,
        jsonl_items: vec![serde_json::to_value(est).unwrap_or(Value::Null)],
        markdown_override: None,
        rich: Some(RichTable {
            title: Some("Предпросмотр стоимости (--dry-run, сеть не вызывалась)".into()),
            chart: None,
            headers: vec!["Метрика".into(), "Значение".into()],
            alignments: vec![ColumnAlign::Left, ColumnAlign::Right],
            rows: rich_rows,
            footer: est.budget_warning.clone(),
        }),
    };
    emit_cli(cli, use_color, est, Some(&table)).map(|s| (s, None))
}

const fn intent_meta(intent: IntentKind) -> (&'static str, CellTone) {
    match intent {
        IntentKind::Transactional => ("transactional", CellTone::Good),
        IntentKind::Commercial => ("commercial", CellTone::Accent),
        IntentKind::Informational => ("informational", CellTone::Warn),
        IntentKind::Navigational => ("navigational", CellTone::Strong),
        IntentKind::Noise => ("noise", CellTone::Muted),
    }
}

fn emit_error<E: Write>(format: OutputFormat, stderr: &mut E, err: &WordstatError) {
    if matches!(
        format,
        OutputFormat::Json | OutputFormat::Pretty | OutputFormat::Jsonl
    ) {
        let retry_after = match err {
            WordstatError::RateLimit {
                retry_after_secs, ..
            } => Some(*retry_after_secs),
            _ => None,
        };
        let mut error_map = serde_json::Map::new();
        error_map.insert("kind".into(), Value::String(err.kind().to_owned()));
        error_map.insert("message".into(), Value::String(err.to_string()));
        if let Some(status) = err.http_status() {
            error_map.insert("httpStatus".into(), Value::Number(status.into()));
        }
        if let Some(secs) = retry_after {
            error_map.insert("retryAfterSec".into(), Value::Number(secs.into()));
        }
        let payload = json!({ "error": Value::Object(error_map) });
        let _ = writeln!(stderr, "{payload}");
    } else {
        let _ = writeln!(stderr, "Ошибка: {err}");
    }
}

async fn dispatch_command<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    stdin_reader: &mut R,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    match &cli.command {
        Command::Top(args) => cmd_top(cli, client, args, stdin_reader, use_color).await,
        Command::Dynamics(args) => cmd_dynamics(cli, client, args, stdin_reader, use_color).await,
        Command::Regions(args) => cmd_regions(cli, client, args, stdin_reader, use_color).await,
        Command::Region { action } => cmd_region(cli, client, action, use_color)
            .await
            .map(|s| (s, None)),
        Command::Cluster(args) => cmd_cluster(cli, client, args, use_color).await,
        Command::Report(args) => cmd_report(cli, client, args, use_color).await,
        Command::Compare(args) => cmd_compare(cli, client, args, stdin_reader, use_color).await,
        Command::Diff(args) => cmd_diff(cli, client, args, use_color).await,
        Command::Exact(args) => cmd_exact(cli, client, args, use_color).await,
        Command::Devices(args) => cmd_devices(cli, client, args, use_color).await,
        Command::Export(args) => cmd_export(cli, client, args, use_color).await,
        Command::Operator { action } => cmd_operator(cli, action, use_color).map(|s| (s, None)),
        Command::Raw(args) => cmd_raw(cli, client, args, use_color).await,
        Command::Cache { action } => cmd_cache(cli, client, action, use_color).map(|s| (s, None)),
        Command::Budget(args) => cmd_budget(cli, client, args, use_color).map(|s| (s, None)),
        Command::Doctor(args) => cmd_doctor(cli, client, args, use_color)
            .await
            .map(|s| (s, None)),
        Command::Completions { shell } => {
            let mut buf = Vec::new();
            let mut cmd = Cli::command();
            generate(*shell, &mut cmd, "wordstat", &mut buf);
            Ok((String::from_utf8_lossy(&buf).into_owned(), None))
        }
        Command::Mcp(_) => Ok((String::new(), None)),
    }
}

async fn cmd_top<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    args: &TopArgs,
    stdin_reader: &mut R,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let inputs = collect_batch_inputs(
        &args.phrases,
        args.file.as_ref(),
        args.from_json.as_ref(),
        args.stdin,
        stdin_reader,
    )?;
    let phrases: Vec<String> = inputs.iter().map(|i| i.phrase.clone()).collect();
    let region_ids = resolve_region_args(client, &args.regions).await?;
    let devices = parse_device_args(&args.devices)?;
    let template = TopRequestsParams {
        phrase: phrases[0].clone(),
        num_phrases: args.num_phrases,
        region_ids,
        devices,
    };

    if cli.dry_run {
        let mut payloads = Vec::with_capacity(phrases.len());
        for phrase in &phrases {
            let mut p = template.clone();
            p.phrase.clone_from(phrase);
            payloads.push(build_top_body(&p)?);
        }
        return emit_dry_run(cli, client, use_color, OperationKind::Top, &payloads);
    }

    if inputs.len() == 1 && args.from_json.is_none() {
        let (mut resp, billing) = client.top_requests(&template, cli.no_cache).await?;
        if args.no_associations {
            resp.associations.clear();
        }
        if args.raw {
            let max_raw = resp
                .results
                .iter()
                .map(|r| r.count)
                .max()
                .unwrap_or(0)
                .max(1);
            let rows: Vec<Vec<String>> = resp
                .results
                .iter()
                .map(|r| vec![r.phrase.clone(), r.count.to_string()])
                .collect();
            let rich_rows: Vec<Vec<StyledCell>> = resp
                .results
                .iter()
                .map(|r| {
                    vec![
                        StyledCell::plain(&r.phrase),
                        StyledCell::new(format_int(r.count), CellTone::Strong),
                        StyledCell::new(
                            render_bar(r.count as f64 / max_raw as f64, 8),
                            CellTone::Accent,
                        ),
                    ]
                })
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
                rich: Some(RichTable {
                    title: Some(format!(
                        "Фраза: «{}»  |  Общий спрос: {}",
                        template.phrase,
                        format_int(resp.total_count)
                    )),
                    chart: None,
                    headers: vec!["Фраза".into(), "Показы".into(), "Доля".into()],
                    alignments: vec![ColumnAlign::Left, ColumnAlign::Right, ColumnAlign::Left],
                    rows: rich_rows,
                    footer: None,
                }),
            };
            let payload = json!({
                "phrase": template.phrase,
                "totalCount": resp.total_count,
                "results": resp.results,
                "associations": resp.associations,
                "billing": billing,
            });
            let hint = CostHint::from_billing(&billing);
            return emit_cli(cli, use_color, &payload, Some(&table)).map(|s| (s, Some(hint)));
        }

        let analysis = analyze_top(
            &resp,
            &AnalyzeOptions {
                base_phrase: template.phrase.clone(),
                min_count: args.min_count,
                dedupe: !args.no_dedupe,
                dedupe_order: args.dedupe_order,
                exclude_tokens: args.exclude_tokens.clone(),
                brand_tokens: args.brand_tokens.clone(),
            },
        );
        let max_item = analysis
            .clean_phrases
            .iter()
            .chain(analysis.noise_phrases.iter())
            .map(|p| p.count)
            .max()
            .unwrap_or(0)
            .max(1);
        let rows: Vec<Vec<String>> = analysis
            .clean_phrases
            .iter()
            .chain(analysis.noise_phrases.iter())
            .map(|p| {
                vec![
                    p.phrase.clone(),
                    p.count.to_string(),
                    intent_meta(p.intent).0.to_owned(),
                ]
            })
            .collect();
        let rich_rows: Vec<Vec<StyledCell>> = analysis
            .clean_phrases
            .iter()
            .chain(analysis.noise_phrases.iter())
            .map(|p| {
                let (label, tone) = intent_meta(p.intent);
                let muted = p.intent == IntentKind::Noise;
                vec![
                    StyledCell::new(
                        &p.phrase,
                        if muted {
                            CellTone::Muted
                        } else {
                            CellTone::Normal
                        },
                    ),
                    StyledCell::new(
                        format_int(p.count),
                        if muted {
                            CellTone::Muted
                        } else {
                            CellTone::Strong
                        },
                    ),
                    StyledCell::new(
                        render_bar(p.count as f64 / max_item as f64, 8),
                        if muted {
                            CellTone::Muted
                        } else {
                            CellTone::Accent
                        },
                    ),
                    StyledCell::new(label, tone),
                ]
            })
            .collect();
        let jsonl_items: Vec<Value> = analysis
            .clean_phrases
            .iter()
            .chain(analysis.noise_phrases.iter())
            .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
            .collect();
        let footer = (!analysis.minus_words_string.is_empty())
            .then(|| format!("Минус-слова: {}", analysis.minus_words_string));
        let table = TableData {
            headers: vec!["phrase".into(), "count".into(), "intent".into()],
            rows,
            jsonl_items,
            markdown_override: None,
            rich: Some(RichTable {
                title: Some(format!(
                    "Фраза: «{}»  |  Общий: {}  |  Адресуемый: {}  |  Шум: {:.1}%",
                    template.phrase,
                    format_int(analysis.total_count),
                    format_int(analysis.addressable_demand),
                    analysis.noise_share_pct
                )),
                chart: None,
                headers: vec![
                    "Фраза".into(),
                    "Показы".into(),
                    "График".into(),
                    "Интент".into(),
                ],
                alignments: vec![
                    ColumnAlign::Left,
                    ColumnAlign::Right,
                    ColumnAlign::Left,
                    ColumnAlign::Left,
                ],
                rows: rich_rows,
                footer,
            }),
        };
        let payload = json!({
            "phrase": template.phrase,
            "totalCount": resp.total_count,
            "analysis": analysis,
            "billing": billing,
        });
        let hint = CostHint::from_billing(&billing);
        return emit_cli(cli, use_color, &payload, Some(&table)).map(|s| (s, Some(hint)));
    }

    let items = client.batch_top(&phrases, &template, cli.no_cache).await;
    let hint = CostHint::from_batch(&items);
    let mut rows = Vec::new();
    let jsonl_items = merge_batch_inputs_into_json(&items, &inputs);
    for item in &items {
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
        jsonl_items: jsonl_items.clone(),
        markdown_override: None,
        rich: None,
    };
    emit_cli(
        cli,
        use_color,
        &json!({ "items": jsonl_items }),
        Some(&table),
    )
    .map(|s| (s, Some(hint)))
}

async fn cmd_dynamics<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    args: &DynamicsArgs,
    stdin_reader: &mut R,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let inputs = collect_batch_inputs(
        &args.phrases,
        args.file.as_ref(),
        args.from_json.as_ref(),
        args.stdin,
        stdin_reader,
    )?;
    let phrases: Vec<String> = inputs.iter().map(|i| i.phrase.clone()).collect();
    let period: Period = args.period.parse()?;
    let region_ids = resolve_region_args(client, &args.regions).await?;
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

    if cli.dry_run {
        let mut payloads = Vec::with_capacity(phrases.len());
        for phrase in &phrases {
            let mut p = template.clone();
            p.phrase.clone_from(phrase);
            let (body, _) = client.build_dynamics_body(&p)?;
            payloads.push(body);
        }
        return emit_dry_run(cli, client, use_color, OperationKind::Dynamics, &payloads);
    }

    if inputs.len() == 1 && args.from_json.is_none() {
        let (resp, range, billing) = client.dynamics(&template, cli.no_cache).await?;
        let analysis = (!args.raw).then(|| analyze_dynamics(&resp.results, period));
        let counts: Vec<i64> = resp.results.iter().map(|p| p.count).collect();
        let max_pt = counts.iter().copied().max().unwrap_or(0).max(1);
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
        let rich_rows: Vec<Vec<StyledCell>> = resp
            .results
            .iter()
            .map(|p| {
                let date_short = p.date.split('T').next().unwrap_or(&p.date);
                vec![
                    StyledCell::plain(date_short),
                    StyledCell::new(format_int(p.count), CellTone::Strong),
                    StyledCell::plain(format!("{:.4}%", p.share * 100.0)),
                    StyledCell::new(
                        render_bar(p.count as f64 / max_pt as f64, 12),
                        CellTone::Accent,
                    ),
                ]
            })
            .collect();
        let title = match &analysis {
            Some(a) => format!(
                "Динамика: «{}»  {}  |  сезонность: {}  |  YoY: {}",
                template.phrase,
                render_sparkline(&counts),
                a.seasonality_ratio
                    .map_or_else(|| "—".into(), |r| format!("{r:.2}x")),
                a.yoy_change_pct
                    .map_or_else(|| "—".into(), |y| format!("{y:+.1}%"))
            ),
            None => format!(
                "Динамика: «{}»  {}",
                template.phrase,
                render_sparkline(&counts)
            ),
        };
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
            rich: Some(RichTable {
                title: Some(title),
                chart: (counts.len() >= 2)
                    .then(|| render_line_chart(&counts, 7, 48))
                    .filter(|s| !s.is_empty()),
                headers: vec![
                    "Дата".into(),
                    "Показы".into(),
                    "Доля".into(),
                    "График".into(),
                ],
                alignments: vec![
                    ColumnAlign::Left,
                    ColumnAlign::Right,
                    ColumnAlign::Right,
                    ColumnAlign::Left,
                ],
                rows: rich_rows,
                footer: analysis.as_ref().map(|a| a.verdict.clone()),
            }),
        };
        let mut payload = json!({
            "phrase": template.phrase,
            "period": period.short_name(),
            "range": range,
            "points": resp.results,
            "analysis": analysis,
            "billing": billing,
        });
        if let Some(svg_path) = &args.svg {
            let region_hint = join_region_hint(&args.regions);
            let resolved_svg = resolve_artifact_path(
                svg_path,
                &template.phrase,
                region_hint.as_deref(),
                "trend",
                "svg",
            );
            let summary = analysis.as_ref().map(|a| a.verdict.as_str());
            let svg = render_dynamics_svg(&template.phrase, &resp.results, summary);
            write_text_artifact(&resolved_svg, &svg)?;
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("svgPath".into(), json!(resolved_svg.display().to_string()));
            }
        }
        let hint = CostHint::from_billing(&billing);
        return emit_cli(cli, use_color, &payload, Some(&table)).map(|s| (s, Some(hint)));
    }

    let items = client
        .batch_dynamics(&phrases, &template, cli.no_cache)
        .await;
    let hint = CostHint::from_batch(&items);
    let jsonl_items = merge_batch_inputs_into_json(&items, &inputs);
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
        jsonl_items: jsonl_items.clone(),
        markdown_override: None,
        rich: None,
    };
    emit_cli(
        cli,
        use_color,
        &json!({ "items": jsonl_items }),
        Some(&table),
    )
    .map(|s| (s, Some(hint)))
}

async fn cmd_regions<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    args: &RegionsArgs,
    stdin_reader: &mut R,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let inputs = collect_batch_inputs(
        &args.phrases,
        args.file.as_ref(),
        args.from_json.as_ref(),
        args.stdin,
        stdin_reader,
    )?;
    let phrases: Vec<String> = inputs.iter().map(|i| i.phrase.clone()).collect();
    let region_mode: RegionMode = args.mode.parse()?;
    let devices = parse_device_args(&args.devices)?;
    let filter_ids = resolve_region_args(client, &args.filter_regions).await?;

    let template = RegionsParams {
        phrase: phrases[0].clone(),
        region_mode,
        devices,
    };

    if cli.dry_run {
        let mut payloads = Vec::with_capacity(phrases.len());
        for phrase in &phrases {
            let mut p = template.clone();
            p.phrase.clone_from(phrase);
            payloads.push(build_regions_body(&p)?);
        }
        return emit_dry_run(cli, client, use_color, OperationKind::Regions, &payloads);
    }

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

    if inputs.len() == 1 && args.from_json.is_none() {
        let (resp, billing) = client.regions(&template, cli.no_cache).await?;
        if args.raw {
            let max_raw = resp
                .results
                .iter()
                .take(args.limit)
                .map(|r| r.count)
                .max()
                .unwrap_or(0)
                .max(1);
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
            let rich_rows: Vec<Vec<StyledCell>> = resp
                .results
                .iter()
                .take(args.limit)
                .map(|r| {
                    let aff_tone = if r.affinity_index >= 120.0 {
                        CellTone::Good
                    } else if r.affinity_index < 80.0 {
                        CellTone::Muted
                    } else {
                        CellTone::Normal
                    };
                    vec![
                        StyledCell::plain(&r.region),
                        StyledCell::new(format_int(r.count), CellTone::Strong),
                        StyledCell::plain(format!("{:.4}", r.share)),
                        StyledCell::new(format!("{:.1}%", r.affinity_index), aff_tone),
                        StyledCell::new(
                            render_bar(r.count as f64 / max_raw as f64, 8),
                            CellTone::Accent,
                        ),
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
                rich: Some(RichTable {
                    title: Some(format!(
                        "Регионы: «{}»  |  Режим: {}",
                        template.phrase,
                        region_mode.short_name()
                    )),
                    chart: None,
                    headers: vec![
                        "ID".into(),
                        "Показы".into(),
                        "Доля".into(),
                        "Affinity".into(),
                        "График".into(),
                    ],
                    alignments: vec![
                        ColumnAlign::Right,
                        ColumnAlign::Right,
                        ColumnAlign::Right,
                        ColumnAlign::Right,
                        ColumnAlign::Left,
                    ],
                    rows: rich_rows,
                    footer: None,
                }),
            };
            let hint = CostHint::from_billing(&billing);
            return emit_cli(
                cli,
                use_color,
                &json!({ "phrase": template.phrase, "results": resp.results, "billing": billing }),
                Some(&table),
            )
            .map(|s| (s, Some(hint)));
        }

        let enriched = enrich_regions(&resp.results, &tree, &index, filter_slice, args.limit);
        let max_vol = enriched
            .top_by_volume
            .iter()
            .map(|r| r.count)
            .max()
            .unwrap_or(0)
            .max(1);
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
        let rich_rows: Vec<Vec<StyledCell>> = enriched
            .top_by_volume
            .iter()
            .map(|r| {
                let aff_tone = if r.affinity_index >= 120.0 {
                    CellTone::Good
                } else if r.affinity_index < 80.0 {
                    CellTone::Muted
                } else {
                    CellTone::Normal
                };
                vec![
                    StyledCell::new(&r.region_id, CellTone::Muted),
                    StyledCell::plain(&r.region_name),
                    StyledCell::new(format_int(r.count), CellTone::Strong),
                    StyledCell::plain(format!("{:.2}%", r.share)),
                    StyledCell::new(format!("{:.0}%", r.affinity_index), aff_tone),
                    StyledCell::new(
                        render_bar(r.count as f64 / max_vol as f64, 8),
                        CellTone::Accent,
                    ),
                ]
            })
            .collect();
        let footer = enriched.top_by_affinity.first().map(|hot| {
            format!(
                "Наивысший affinity: {} ({:.0}%, {} показов)",
                hot.region_name,
                hot.affinity_index,
                format_int(hot.count)
            )
        });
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
            rich: Some(RichTable {
                title: Some(format!(
                    "Регионы: «{}»  |  Режим: {}  |  Всего: {}",
                    template.phrase,
                    region_mode.short_name(),
                    format_int(i64::try_from(enriched.total_rows).unwrap_or(i64::MAX))
                )),
                chart: None,
                headers: vec![
                    "ID".into(),
                    "Регион".into(),
                    "Показы".into(),
                    "Доля".into(),
                    "Affinity".into(),
                    "График".into(),
                ],
                alignments: vec![
                    ColumnAlign::Right,
                    ColumnAlign::Left,
                    ColumnAlign::Right,
                    ColumnAlign::Right,
                    ColumnAlign::Right,
                    ColumnAlign::Left,
                ],
                rows: rich_rows,
                footer,
            }),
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
        return emit_cli(cli, use_color, &payload, Some(&table)).map(|s| (s, Some(hint)));
    }

    let items = client
        .batch_regions(&phrases, &template, cli.no_cache)
        .await;
    let hint = CostHint::from_batch(&items);
    let jsonl_items = merge_batch_inputs_into_json(&items, &inputs);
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
        jsonl_items: jsonl_items.clone(),
        markdown_override: None,
        rich: None,
    };
    emit_cli(
        cli,
        use_color,
        &json!({ "items": jsonl_items }),
        Some(&table),
    )
    .map(|s| (s, Some(hint)))
}

async fn cmd_region(
    cli: &Cli,
    client: &WordstatClient,
    action: &RegionAction,
    use_color: bool,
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
            let rich_rows: Vec<Vec<StyledCell>> = matches
                .iter()
                .map(|m| {
                    let (match_lbl, tone) = match m.match_type {
                        MatchType::Exact => ("exact", CellTone::Good),
                        MatchType::Prefix => ("prefix", CellTone::Accent),
                        MatchType::ContainsName | MatchType::ContainsPath => {
                            ("contains", CellTone::Normal)
                        }
                    };
                    vec![
                        StyledCell::new(&m.id, CellTone::Strong),
                        StyledCell::plain(&m.label),
                        StyledCell::new(m.path.join(" / "), CellTone::Muted),
                        StyledCell::new(match_lbl, tone),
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
                rich: Some(RichTable {
                    title: Some(format!(
                        "Поиск региона: «{}»  |  Найдено: {}",
                        query,
                        matches.len()
                    )),
                    chart: None,
                    headers: vec![
                        "ID".into(),
                        "Регион".into(),
                        "Иерархия".into(),
                        "Тип".into(),
                    ],
                    alignments: vec![
                        ColumnAlign::Right,
                        ColumnAlign::Left,
                        ColumnAlign::Left,
                        ColumnAlign::Left,
                    ],
                    rows: rich_rows,
                    footer: None,
                }),
            };
            emit_cli(
                cli,
                use_color,
                &json!({ "query": query, "matches": matches, "billing": billing }),
                Some(&table),
            )
        }
        RegionAction::Tree { depth, refresh } => {
            let d = (*depth).clamp(1, 5);
            let (tree, billing) = client.regions_tree(*refresh).await?;
            let trimmed = trim_tree(&tree, d);
            emit_cli(
                cli,
                use_color,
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
            emit_cli(
                cli,
                use_color,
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
            emit_cli(
                cli,
                use_color,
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
    use_color: bool,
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
        let region_ids = resolve_region_args(client, &args.regions).await?;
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
                c.suggested_page_type.clone(),
                c.total_count.to_string(),
                format!("{:.1}%", c.share_pct),
                c.phrase_count.to_string(),
                c.suggested_headline.clone(),
            ]
        })
        .collect();
    let rich_rows: Vec<Vec<StyledCell>> = clusters
        .iter()
        .map(|c| {
            vec![
                StyledCell::new(&c.name, CellTone::Accent),
                StyledCell::plain(&c.suggested_page_type),
                StyledCell::new(format_int(c.total_count), CellTone::Strong),
                StyledCell::plain(format!("{:.1}%", c.share_pct)),
                StyledCell::plain(c.phrase_count.to_string()),
                StyledCell::plain(&c.suggested_headline),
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
            "pageType".into(),
            "count".into(),
            "share".into(),
            "phrases".into(),
            "headline".into(),
        ],
        rows,
        jsonl_items,
        markdown_override: None,
        rich: Some(RichTable {
            title: Some(format!(
                "Кластеры: «{}»  |  Групп: {}",
                base_phrase,
                clusters.len()
            )),
            chart: None,
            headers: vec![
                "Кластер".into(),
                "Тип страницы".into(),
                "Показы".into(),
                "Доля".into(),
                "Фраз".into(),
                "Заголовок".into(),
            ],
            alignments: vec![
                ColumnAlign::Left,
                ColumnAlign::Left,
                ColumnAlign::Right,
                ColumnAlign::Right,
                ColumnAlign::Right,
                ColumnAlign::Left,
            ],
            rows: rich_rows,
            footer: None,
        }),
    };
    emit_cli(
        cli,
        use_color,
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
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let region_ids = resolve_region_args(client, &args.regions).await?;
    let devices = parse_device_args(&args.devices)?;

    if cli.dry_run {
        let mut top_payloads = vec![build_top_body(&TopRequestsParams {
            phrase: args.phrase.clone(),
            num_phrases: args.num_phrases,
            region_ids: region_ids.clone(),
            devices: devices.clone(),
        })?];
        if args.exact_check {
            let norm_phrase = args.phrase.split_whitespace().collect::<Vec<_>>().join(" ");
            let (broad_q, quoted_q, exact_q) = build_frequency_tier_queries(&args.phrase)?;
            if broad_q != norm_phrase {
                top_payloads.push(build_top_body(&TopRequestsParams {
                    phrase: broad_q,
                    num_phrases: 1,
                    region_ids: region_ids.clone(),
                    devices: devices.clone(),
                })?);
            }
            for q in [quoted_q, exact_q] {
                top_payloads.push(build_top_body(&TopRequestsParams {
                    phrase: q,
                    num_phrases: 1,
                    region_ids: region_ids.clone(),
                    devices: devices.clone(),
                })?);
            }
        }
        if args.devices_split {
            for dev in [Device::Desktop, Device::Phone, Device::Tablet] {
                top_payloads.push(build_top_body(&TopRequestsParams {
                    phrase: args.phrase.clone(),
                    num_phrases: 1,
                    region_ids: region_ids.clone(),
                    devices: vec![dev],
                })?);
            }
        }
        let mut dyn_payloads = Vec::new();
        if !args.no_dynamics {
            let dyn_phrase = strip_unsupported_dynamics_ops(&args.phrase);
            if let Ok((body, _)) = client.build_dynamics_body(&DynamicsParams {
                phrase: dyn_phrase,
                period: Period::Monthly,
                from_date: Some(format!("-{}m", args.months.clamp(1, 36))),
                to_date: None,
                auto_align_dates: true,
                region_ids: region_ids.clone(),
                devices: devices.clone(),
            }) {
                dyn_payloads.push(body);
            }
        }
        let mut reg_payloads = Vec::new();
        if !args.no_regions {
            reg_payloads.push(build_regions_body(&RegionsParams {
                phrase: args.phrase.clone(),
                region_mode: RegionMode::All,
                devices: devices.clone(),
            })?);
        }
        return emit_multi_dry_run(
            cli,
            client,
            use_color,
            "report",
            &[
                (OperationKind::Top, top_payloads),
                (OperationKind::Dynamics, dyn_payloads),
                (OperationKind::Regions, reg_payloads),
            ],
        );
    }

    let report = build_demand_report(
        client,
        &DemandReportOptions {
            phrase: args.phrase.clone(),
            region_ids,
            devices,
            num_phrases: args.num_phrases,
            include_dynamics: !args.no_dynamics,
            include_regions: !args.no_regions,
            include_exact: args.exact_check,
            include_devices: args.devices_split,
            months: args.months,
            exclude_tokens: args.exclude_tokens.clone(),
            no_cache: cli.no_cache,
        },
    )
    .await?;

    let md = render_report_markdown(&report);
    let mut rows = vec![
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
    let mut rich_rows = vec![
        vec![
            StyledCell::plain("Общий спрос (totalCount)"),
            StyledCell::new(format_int(report.top.total_count), CellTone::Strong),
        ],
        vec![
            StyledCell::plain("Адресуемый спрос (топ)"),
            StyledCell::new(format_int(report.top.addressable_demand), CellTone::Good),
        ],
        vec![
            StyledCell::plain("Доля шума в топе"),
            StyledCell::new(
                format!("{:.1}%", report.top.noise_share_pct),
                if report.top.noise_share_pct >= 15.0 {
                    CellTone::Warn
                } else {
                    CellTone::Normal
                },
            ),
        ],
        vec![
            StyledCell::plain("Кластеров"),
            StyledCell::plain(report.clusters.len().to_string()),
        ],
    ];
    if let Some(tiers) = &report.frequency_tiers {
        rows.push(vec!["exactCount".into(), tiers.exact_count.to_string()]);
        rich_rows.push(vec![
            StyledCell::plain("Точная частотность (!)"),
            StyledCell::new(
                format!(
                    "{} ({:.1}%)",
                    format_int(tiers.exact_count),
                    tiers.exact_share_pct
                ),
                CellTone::Accent,
            ),
        ]);
    }
    if let Some(split) = &report.device_split {
        rows.push(vec![
            "deviceSplit".into(),
            format!("{:.1}% / {:.1}%", split.phone_pct, split.desktop_pct),
        ]);
        rich_rows.push(vec![
            StyledCell::plain("Смартфоны / Десктоп"),
            StyledCell::new(
                format!("{:.1}% / {:.1}%", split.phone_pct, split.desktop_pct),
                CellTone::Normal,
            ),
        ]);
    }
    let dyn_counts: Vec<i64> = report.dynamics_points.iter().map(|p| p.count).collect();
    let table = TableData {
        headers: vec!["metric".into(), "value".into()],
        rows,
        jsonl_items: vec![serde_json::to_value(&report).unwrap_or(Value::Null)],
        markdown_override: Some(md),
        rich: Some(RichTable {
            title: Some(format!(
                "Отчёт: «{}»  |  Стоимость: {:.2} ₽ (API: {}, кэш: {})",
                report.phrase,
                report.billing.total_cost_rub,
                report.billing.api_calls,
                report.billing.cache_hits
            )),
            chart: (dyn_counts.len() >= 2)
                .then(|| render_line_chart(&dyn_counts, 7, 48))
                .filter(|s| !s.is_empty()),
            headers: vec!["Метрика".into(), "Значение".into()],
            alignments: vec![ColumnAlign::Left, ColumnAlign::Right],
            rows: rich_rows,
            footer: report.recommendations.first().cloned(),
        }),
    };
    let mut json_payload = serde_json::to_value(&report)
        .map_err(|e| WordstatError::Transport(format!("Ошибка JSON: {e}")))?;
    let region_hint = join_region_hint(&args.regions);
    if let Some(svg_path) = &args.svg {
        let resolved_svg = resolve_artifact_path(
            svg_path,
            &report.phrase,
            region_hint.as_deref(),
            "trend",
            "svg",
        );
        let summary = report.dynamics.as_ref().map(|d| d.verdict.as_str());
        let svg = render_dynamics_svg(&report.phrase, &report.dynamics_points, summary);
        write_text_artifact(&resolved_svg, &svg)?;
        if let Some(obj) = json_payload.as_object_mut() {
            obj.insert("svgPath".into(), json!(resolved_svg.display().to_string()));
        }
    }
    if let Some(html_path) = &args.html {
        let resolved_html = resolve_artifact_path(
            html_path,
            &report.phrase,
            region_hint.as_deref(),
            "report",
            "html",
        );
        let html = render_report_html(&report);
        write_text_artifact(&resolved_html, &html)?;
        if let Some(obj) = json_payload.as_object_mut() {
            obj.insert(
                "htmlPath".into(),
                json!(resolved_html.display().to_string()),
            );
        }
    }

    let hint = CostHint {
        cost_kopecks: report.billing.total_cost_kopecks,
        api_calls: report.billing.api_calls,
        cache_hits: report.billing.cache_hits,
    };
    emit_cli(cli, use_color, &json_payload, Some(&table)).map(|s| (s, Some(hint)))
}

async fn cmd_compare<R: BufRead>(
    cli: &Cli,
    client: &WordstatClient,
    args: &CompareArgs,
    stdin_reader: &mut R,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let phrases =
        collect_batch_phrases(&args.phrases, args.file.as_ref(), args.stdin, stdin_reader)?;
    let devices = parse_device_args(&args.devices)?;

    if !args.by_regions.is_empty() {
        if phrases.len() != 1 {
            return Err(WordstatError::Validation(
                "С --by-region передайте ровно одну целевую фразу и от 2 до 20 регионов".to_owned(),
            ));
        }
        if !(2..=20).contains(&args.by_regions.len()) {
            return Err(WordstatError::Validation(
                "Для сравнения по регионам (--by-region) передайте от 2 до 20 регионов".to_owned(),
            ));
        }
        let target_phrase = &phrases[0];
        let labeled_regions = resolve_region_labeled(client, &args.by_regions).await?;

        if cli.dry_run {
            let mut top_payloads =
                Vec::with_capacity(labeled_regions.len() * (1 + usize::from(args.with_exact)));
            let mut dyn_payloads = Vec::new();
            let months = args.months.clamp(1, 36);
            let exact_q = args.with_exact.then(|| {
                build_frequency_tier_queries(target_phrase)
                    .map_or_else(|_| target_phrase.clone(), |(_, _, ex)| ex)
            });
            let dyn_clean = strip_unsupported_dynamics_ops(target_phrase);
            for (rid, _) in &labeled_regions {
                top_payloads.push(build_top_body(&TopRequestsParams {
                    phrase: target_phrase.clone(),
                    num_phrases: 1,
                    region_ids: vec![rid.clone()],
                    devices: devices.clone(),
                })?);
                if let Some(eq) = &exact_q {
                    top_payloads.push(build_top_body(&TopRequestsParams {
                        phrase: eq.clone(),
                        num_phrases: 1,
                        region_ids: vec![rid.clone()],
                        devices: devices.clone(),
                    })?);
                }
                if args.with_dynamics
                    && !dyn_clean.is_empty()
                    && let Ok((body, _)) = client.build_dynamics_body(&DynamicsParams {
                        phrase: dyn_clean.clone(),
                        period: Period::Monthly,
                        from_date: Some(format!("-{months}m")),
                        to_date: None,
                        auto_align_dates: true,
                        region_ids: vec![rid.clone()],
                        devices: devices.clone(),
                    })
                {
                    dyn_payloads.push(body);
                }
            }
            return emit_multi_dry_run(
                cli,
                client,
                use_color,
                "compare-regions",
                &[
                    (OperationKind::Top, top_payloads),
                    (OperationKind::Dynamics, dyn_payloads),
                ],
            );
        }

        let report = build_compare_regions_report(
            client,
            &CompareRegionsOptions {
                phrase: target_phrase.clone(),
                regions: labeled_regions,
                devices,
                include_dynamics: args.with_dynamics,
                months: args.months,
                include_exact: args.with_exact,
                no_cache: cli.no_cache,
            },
        )
        .await?;
        return render_compare_cli_output(cli, use_color, &report, Some(target_phrase));
    }

    if !(2..=20).contains(&phrases.len()) {
        return Err(WordstatError::Validation(
            "Для сравнения передайте от 2 до 20 непустых фраз".to_owned(),
        ));
    }
    let region_ids = resolve_region_args(client, &args.regions).await?;

    if cli.dry_run {
        let mut top_payloads =
            Vec::with_capacity(phrases.len() * (1 + usize::from(args.with_exact)));
        let mut dyn_payloads = Vec::new();
        let months = args.months.clamp(1, 36);
        for p in &phrases {
            top_payloads.push(build_top_body(&TopRequestsParams {
                phrase: p.clone(),
                num_phrases: 1,
                region_ids: region_ids.clone(),
                devices: devices.clone(),
            })?);
            if args.with_exact {
                let exact_q =
                    build_frequency_tier_queries(p).map_or_else(|_| p.clone(), |(_, _, ex)| ex);
                top_payloads.push(build_top_body(&TopRequestsParams {
                    phrase: exact_q,
                    num_phrases: 1,
                    region_ids: region_ids.clone(),
                    devices: devices.clone(),
                })?);
            }
            if args.with_dynamics {
                let clean = strip_unsupported_dynamics_ops(p);
                if let Ok((body, _)) = client.build_dynamics_body(&DynamicsParams {
                    phrase: clean,
                    period: Period::Monthly,
                    from_date: Some(format!("-{months}m")),
                    to_date: None,
                    auto_align_dates: true,
                    region_ids: region_ids.clone(),
                    devices: devices.clone(),
                }) {
                    dyn_payloads.push(body);
                }
            }
        }
        return emit_multi_dry_run(
            cli,
            client,
            use_color,
            "compare",
            &[
                (OperationKind::Top, top_payloads),
                (OperationKind::Dynamics, dyn_payloads),
            ],
        );
    }

    let report = build_compare_report(
        client,
        &CompareOptions {
            phrases,
            region_ids,
            devices,
            include_dynamics: args.with_dynamics,
            months: args.months,
            include_exact: args.with_exact,
            no_cache: cli.no_cache,
        },
    )
    .await?;
    render_compare_cli_output(cli, use_color, &report, None)
}

fn render_compare_cli_output(
    cli: &Cli,
    use_color: bool,
    report: &CompareReport,
    by_region_phrase: Option<&str>,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let md = render_compare_markdown(report);
    let rows: Vec<Vec<String>> = report
        .items
        .iter()
        .map(|item| {
            vec![
                item.phrase.clone(),
                item.total_count.to_string(),
                format!("{:.1}%", item.share_of_search_pct),
                item.exact_count
                    .map_or_else(|| "—".into(), |c| c.to_string()),
                item.yoy_change_pct
                    .map_or_else(|| "—".into(), |y| format!("{y:+.1}%")),
            ]
        })
        .collect();
    let rich_rows: Vec<Vec<StyledCell>> = report
        .items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let is_leader = idx == 0 && item.error.is_none();
            let yoy_tone = match item.yoy_change_pct {
                Some(y) if y > 0.0 => CellTone::Good,
                Some(y) if y < 0.0 => CellTone::Warn,
                _ => CellTone::Muted,
            };
            vec![
                StyledCell::new(
                    &item.phrase,
                    if is_leader {
                        CellTone::Good
                    } else {
                        CellTone::Normal
                    },
                ),
                StyledCell::new(format_int(item.total_count), CellTone::Strong),
                StyledCell::new(
                    format!("{:.1}%", item.share_of_search_pct),
                    CellTone::Accent,
                ),
                StyledCell::new(
                    render_bar(item.share_of_search_pct / 100.0, 10),
                    if is_leader {
                        CellTone::Good
                    } else {
                        CellTone::Accent
                    },
                ),
                StyledCell::plain(item.exact_count.map_or_else(|| "—".into(), format_int)),
                StyledCell::new(
                    item.yoy_change_pct
                        .map_or_else(|| "—".into(), |y| format!("{y:+.1}%")),
                    yoy_tone,
                ),
            ]
        })
        .collect();
    let jsonl_items: Vec<Value> = report
        .items
        .iter()
        .map(|i| serde_json::to_value(i).unwrap_or(Value::Null))
        .collect();
    let (title, item_col) = match by_region_phrase {
        Some(p) => (
            format!(
                "Сравнение регионов для «{p}» ({} гео)  |  Сумма: {}",
                report.items.len(),
                format_int(report.total_demand)
            ),
            "Регион",
        ),
        None => (
            format!(
                "Сравнение спроса ({} фраз)  |  Сумма: {}",
                report.items.len(),
                format_int(report.total_demand)
            ),
            "Фраза / бренд",
        ),
    };
    let table = TableData {
        headers: vec![
            "phrase".into(),
            "totalCount".into(),
            "shareOfSearchPct".into(),
            "exactCount".into(),
            "yoyPct".into(),
        ],
        rows,
        jsonl_items,
        markdown_override: Some(md),
        rich: Some(RichTable {
            title: Some(title),
            chart: None,
            headers: vec![
                item_col.into(),
                "Показы".into(),
                "Share".into(),
                "График".into(),
                "Точная «!»".into(),
                "YoY".into(),
            ],
            alignments: vec![
                ColumnAlign::Left,
                ColumnAlign::Right,
                ColumnAlign::Right,
                ColumnAlign::Left,
                ColumnAlign::Right,
                ColumnAlign::Right,
            ],
            rows: rich_rows,
            footer: Some(report.verdict.clone()),
        }),
    };
    let hint = CostHint {
        cost_kopecks: report.billing.total_cost_kopecks,
        api_calls: report.billing.api_calls,
        cache_hits: report.billing.cache_hits,
    };
    emit_cli(cli, use_color, report, Some(&table)).map(|s| (s, Some(hint)))
}

async fn cmd_diff(
    cli: &Cli,
    client: &WordstatClient,
    args: &DiffArgs,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let phrase = args.phrase.trim().to_owned();
    if phrase.is_empty() {
        return Err(WordstatError::Validation(
            "Передайте непустую фразу для diff".to_owned(),
        ));
    }
    let devices = parse_device_args(&args.devices)?;
    let limit = args.limit.clamp(1, 100);
    let zero_billing = json!({
        "method": "LocalSnapshotDiff",
        "costKopecks": 0,
        "estimatedCostRub": 0.0,
        "cached": true,
        "apiCalls": 0,
    });
    let zero_hint = CostHint {
        cost_kopecks: 0,
        api_calls: 0,
        cache_hits: 1,
    };

    match args.mode.as_str() {
        "top" => {
            let region_ids = resolve_region_args(client, &args.regions).await?;
            let params = TopRequestsParams {
                phrase: phrase.clone(),
                num_phrases: args.num_phrases,
                region_ids,
                devices,
            };
            let body = build_top_body(&params)?;
            if cli.dry_run {
                let payloads = if args.refresh { vec![body] } else { Vec::new() };
                return emit_dry_run(cli, client, use_color, OperationKind::Top, &payloads);
            }
            let (billing_val, hint) = if args.refresh {
                let (_, bill) = client.top_requests(&params, true).await?;
                let h = CostHint::from_billing(&bill);
                (serde_json::to_value(bill).unwrap_or(zero_billing), h)
            } else {
                (zero_billing, zero_hint)
            };

            let cache_key = StateStore::canonical_cache_key("v2/wordstat/topRequests", &body);
            let pair = client.store().snapshots_latest_pair(&cache_key)?;
            if pair.len() < 2 {
                return Err(WordstatError::Validation(format!(
                    "Недостаточно сохранённых снимков для diff по «{phrase}» (найдено {}, нужно минимум 2). Выполните повторный запрос с --refresh или --no-cache.",
                    pair.len()
                )));
            }
            let curr: TopRequestsApiResponse = serde_json::from_str(&pair[0].0).map_err(|e| {
                WordstatError::Storage(format!("Повреждён текущий снимок topRequests: {e}"))
            })?;
            let prev: TopRequestsApiResponse = serde_json::from_str(&pair[1].0).map_err(|e| {
                WordstatError::Storage(format!("Повреждён прошлый снимок topRequests: {e}"))
            })?;
            let diff = diff_top_snapshots(&phrase, &prev, pair[1].1, &curr, pair[0].1, limit);

            let mut rows = Vec::new();
            let mut rich_rows = Vec::new();
            for m in &diff.rising_phrases {
                rows.push(vec![
                    "rising".into(),
                    m.phrase.clone(),
                    m.prev_count.to_string(),
                    m.curr_count.to_string(),
                    format!("+{}", m.delta),
                ]);
                rich_rows.push(vec![
                    StyledCell::new("рост", CellTone::Good),
                    StyledCell::plain(&m.phrase),
                    StyledCell::plain(format_int(m.prev_count)),
                    StyledCell::new(format_int(m.curr_count), CellTone::Strong),
                    StyledCell::new(format!("+{}", format_int(m.delta)), CellTone::Good),
                ]);
            }
            for n in &diff.new_phrases {
                rows.push(vec![
                    "new".into(),
                    n.phrase.clone(),
                    "0".into(),
                    n.count.to_string(),
                    format!("+{}", n.count),
                ]);
                rich_rows.push(vec![
                    StyledCell::new("новая", CellTone::Accent),
                    StyledCell::plain(&n.phrase),
                    StyledCell::new("—", CellTone::Muted),
                    StyledCell::new(format_int(n.count), CellTone::Strong),
                    StyledCell::new(format!("+{}", format_int(n.count)), CellTone::Good),
                ]);
            }
            for m in &diff.falling_phrases {
                rows.push(vec![
                    "falling".into(),
                    m.phrase.clone(),
                    m.prev_count.to_string(),
                    m.curr_count.to_string(),
                    m.delta.to_string(),
                ]);
                rich_rows.push(vec![
                    StyledCell::new("спад", CellTone::Warn),
                    StyledCell::plain(&m.phrase),
                    StyledCell::plain(format_int(m.prev_count)),
                    StyledCell::new(format_int(m.curr_count), CellTone::Strong),
                    StyledCell::new(format_int(m.delta), CellTone::Warn),
                ]);
            }
            for d in &diff.dropped_phrases {
                rows.push(vec![
                    "dropped".into(),
                    d.phrase.clone(),
                    d.count.to_string(),
                    "0".into(),
                    format!("-{}", d.count),
                ]);
                rich_rows.push(vec![
                    StyledCell::new("выбыла", CellTone::Muted),
                    StyledCell::plain(&d.phrase),
                    StyledCell::plain(format_int(d.count)),
                    StyledCell::new("—", CellTone::Muted),
                    StyledCell::new(format!("-{}", format_int(d.count)), CellTone::Warn),
                ]);
            }
            let table = TableData {
                headers: vec![
                    "change".into(),
                    "phrase".into(),
                    "prev".into(),
                    "curr".into(),
                    "delta".into(),
                ],
                rows,
                jsonl_items: vec![serde_json::to_value(&diff).unwrap_or(Value::Null)],
                markdown_override: None,
                rich: Some(RichTable {
                    title: Some(format!(
                        "Сдвиги спроса (diff): «{}»  |  {} -> {}",
                        diff.phrase,
                        format_int(diff.total_count_prev),
                        format_int(diff.total_count_curr)
                    )),
                    chart: None,
                    headers: vec![
                        "Статус".into(),
                        "Фраза".into(),
                        "Было".into(),
                        "Стало".into(),
                        "Сдвиг".into(),
                    ],
                    alignments: vec![
                        ColumnAlign::Left,
                        ColumnAlign::Left,
                        ColumnAlign::Right,
                        ColumnAlign::Right,
                        ColumnAlign::Right,
                    ],
                    rows: rich_rows,
                    footer: Some(diff.verdict.clone()),
                }),
            };
            emit_cli(
                cli,
                use_color,
                &json!({ "mode": "top", "diff": diff, "billing": billing_val }),
                Some(&table),
            )
            .map(|s| (s, Some(hint)))
        }
        "regions" => {
            let region_mode: RegionMode = args.region_mode.parse()?;
            let params = RegionsParams {
                phrase: phrase.clone(),
                region_mode,
                devices,
            };
            let body = build_regions_body(&params)?;
            if cli.dry_run {
                let payloads = if args.refresh { vec![body] } else { Vec::new() };
                return emit_dry_run(cli, client, use_color, OperationKind::Regions, &payloads);
            }
            let (billing_val, hint) = if args.refresh {
                let (_, bill) = client.regions(&params, true).await?;
                let h = CostHint::from_billing(&bill);
                (serde_json::to_value(bill).unwrap_or(zero_billing), h)
            } else {
                (zero_billing, zero_hint)
            };

            let cache_key = StateStore::canonical_cache_key("v2/wordstat/regions", &body);
            let pair = client.store().snapshots_latest_pair(&cache_key)?;
            if pair.len() < 2 {
                return Err(WordstatError::Validation(format!(
                    "Недостаточно сохранённых снимков регионов для diff по «{phrase}» (найдено {}, нужно минимум 2). Выполните повторный запрос с --refresh или --no-cache.",
                    pair.len()
                )));
            }
            let curr: RegionsApiResponse = serde_json::from_str(&pair[0].0).map_err(|e| {
                WordstatError::Storage(format!("Повреждён текущий снимок regions: {e}"))
            })?;
            let prev: RegionsApiResponse = serde_json::from_str(&pair[1].0).map_err(|e| {
                WordstatError::Storage(format!("Повреждён прошлый снимок regions: {e}"))
            })?;
            let index = client
                .region_index(false)
                .await
                .map_or_else(|_| RegionIndex::default(), |(idx, _)| idx);
            let diff =
                diff_region_snapshots(&phrase, &prev, pair[1].1, &curr, pair[0].1, &index, limit);

            let mut rows = Vec::new();
            let mut rich_rows = Vec::new();
            for m in &diff.rising_regions {
                rows.push(vec![
                    "rising".into(),
                    m.region_id.clone(),
                    m.name.clone(),
                    m.count_delta.to_string(),
                    format!("{:+.1}%", m.affinity_delta),
                ]);
                rich_rows.push(vec![
                    StyledCell::new("рост", CellTone::Good),
                    StyledCell::plain(&m.name),
                    StyledCell::plain(format_int(m.curr_count)),
                    StyledCell::new(format!("+{}", format_int(m.count_delta)), CellTone::Good),
                    StyledCell::new(format!("{:+.1}%", m.affinity_delta), CellTone::Accent),
                ]);
            }
            for m in &diff.falling_regions {
                rows.push(vec![
                    "falling".into(),
                    m.region_id.clone(),
                    m.name.clone(),
                    m.count_delta.to_string(),
                    format!("{:+.1}%", m.affinity_delta),
                ]);
                rich_rows.push(vec![
                    StyledCell::new("спад", CellTone::Warn),
                    StyledCell::plain(&m.name),
                    StyledCell::plain(format_int(m.curr_count)),
                    StyledCell::new(format_int(m.count_delta), CellTone::Warn),
                    StyledCell::new(format!("{:+.1}%", m.affinity_delta), CellTone::Warn),
                ]);
            }
            let table = TableData {
                headers: vec![
                    "change".into(),
                    "id".into(),
                    "region".into(),
                    "countDelta".into(),
                    "affinityDelta".into(),
                ],
                rows,
                jsonl_items: vec![serde_json::to_value(&diff).unwrap_or(Value::Null)],
                markdown_override: None,
                rich: Some(RichTable {
                    title: Some(format!(
                        "Сдвиги по регионам (diff): «{}»  |  Сравнено: {}",
                        diff.phrase, diff.total_regions_compared
                    )),
                    chart: None,
                    headers: vec![
                        "Статус".into(),
                        "Регион".into(),
                        "Стало".into(),
                        "Сдвиг показов".into(),
                        "Δ Affinity".into(),
                    ],
                    alignments: vec![
                        ColumnAlign::Left,
                        ColumnAlign::Left,
                        ColumnAlign::Right,
                        ColumnAlign::Right,
                        ColumnAlign::Right,
                    ],
                    rows: rich_rows,
                    footer: Some(diff.verdict.clone()),
                }),
            };
            emit_cli(
                cli,
                use_color,
                &json!({ "mode": "regions", "diff": diff, "billing": billing_val }),
                Some(&table),
            )
            .map(|s| (s, Some(hint)))
        }
        other => Err(WordstatError::Validation(format!(
            "Неизвестный режим diff '{other}' (ожидается top или regions)"
        ))),
    }
}

async fn cmd_exact(
    cli: &Cli,
    client: &WordstatClient,
    args: &ExactArgs,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let region_ids = resolve_region_args(client, &args.regions).await?;
    let devices = parse_device_args(&args.devices)?;
    let (broad_q, quoted_q, exact_q) = build_frequency_tier_queries(&args.phrase)?;

    if cli.dry_run {
        let mut tier_queries = vec![broad_q, quoted_q, exact_q];
        if args.strict_order {
            tier_queries.push(build_strict_order_query(&args.phrase)?);
        }
        let mut payloads = Vec::with_capacity(tier_queries.len());
        for q in tier_queries {
            payloads.push(build_top_body(&TopRequestsParams {
                phrase: q,
                num_phrases: 1,
                region_ids: region_ids.clone(),
                devices: devices.clone(),
            })?);
        }
        return emit_dry_run(cli, client, use_color, OperationKind::Top, &payloads);
    }

    let (tiers, bills) = fetch_frequency_tiers_with_options(
        client,
        &args.phrase,
        &region_ids,
        &devices,
        cli.no_cache,
        args.strict_order,
    )
    .await?;
    let max_cnt = tiers.broad_count.max(1) as f64;
    let mut tier_rows = vec![
        (
            "Широкая",
            &tiers.broad_query,
            tiers.broad_count,
            100.0,
            CellTone::Strong,
        ),
        (
            "Фразовая \"...\"",
            &tiers.quoted_query,
            tiers.quoted_count,
            tiers.quoted_share_pct,
            CellTone::Accent,
        ),
        (
            "Точная \"!...\"",
            &tiers.exact_query,
            tiers.exact_count,
            tiers.exact_share_pct,
            CellTone::Good,
        ),
    ];
    if let (Some(sq), Some(sc), Some(sp)) = (
        tiers.strict_order_query.as_ref(),
        tiers.strict_order_count,
        tiers.strict_order_share_pct,
    ) {
        tier_rows.push(("Порядок \"[!...]\"", sq, sc, sp, CellTone::Accent));
    }
    let rows: Vec<Vec<String>> = tier_rows
        .iter()
        .map(|(tier, query, cnt, pct, _)| {
            vec![
                (*tier).to_owned(),
                (*query).clone(),
                cnt.to_string(),
                format!("{pct:.1}%"),
            ]
        })
        .collect();
    let rich_rows: Vec<Vec<StyledCell>> = tier_rows
        .iter()
        .map(|(tier, query, cnt, pct, tone)| {
            vec![
                StyledCell::plain(*tier),
                StyledCell::new(*query, CellTone::Muted),
                StyledCell::new(format_int(*cnt), *tone),
                StyledCell::plain(format!("{pct:.1}%")),
                StyledCell::new(render_bar(*cnt as f64 / max_cnt, 10), *tone),
            ]
        })
        .collect();
    let table = TableData {
        headers: vec![
            "tier".into(),
            "query".into(),
            "count".into(),
            "sharePct".into(),
        ],
        rows,
        jsonl_items: vec![serde_json::to_value(&tiers).unwrap_or(Value::Null)],
        markdown_override: None,
        rich: Some(RichTable {
            title: Some(format!(
                "Матрёшка частотности: «{}»  |  Раздутие: {}",
                tiers.base_phrase,
                tiers
                    .inflation_ratio
                    .map_or_else(|| "—".into(), |r| format!("в {r:.1} раза"))
            )),
            chart: None,
            headers: vec![
                "Тип".into(),
                "Запрос".into(),
                "Показы".into(),
                "От базы".into(),
                "График".into(),
            ],
            alignments: vec![
                ColumnAlign::Left,
                ColumnAlign::Left,
                ColumnAlign::Right,
                ColumnAlign::Right,
                ColumnAlign::Left,
            ],
            rows: rich_rows,
            footer: Some(tiers.verdict.clone()),
        }),
    };
    let hint = CostHint {
        cost_kopecks: bills.iter().map(|b| b.cost_kopecks).sum(),
        api_calls: bills.iter().map(|b| b.api_calls).sum(),
        cache_hits: bills.iter().map(|b| u32::from(b.cached)).sum(),
    };
    emit_cli(
        cli,
        use_color,
        &json!({ "tiers": tiers, "billing": bills }),
        Some(&table),
    )
    .map(|s| (s, Some(hint)))
}

async fn cmd_devices(
    cli: &Cli,
    client: &WordstatClient,
    args: &DevicesArgs,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let region_ids = resolve_region_args(client, &args.regions).await?;

    if cli.dry_run {
        let mut payloads = Vec::with_capacity(3);
        for dev in [Device::Desktop, Device::Phone, Device::Tablet] {
            payloads.push(build_top_body(&TopRequestsParams {
                phrase: args.phrase.clone(),
                num_phrases: 1,
                region_ids: region_ids.clone(),
                devices: vec![dev],
            })?);
        }
        return emit_dry_run(cli, client, use_color, OperationKind::Top, &payloads);
    }

    let (split, bills) =
        fetch_device_split(client, &args.phrase, &region_ids, cli.no_cache).await?;
    let buckets = [
        (
            "Десктопы (desktop)",
            split.desktop_count,
            split.desktop_pct,
            CellTone::Strong,
        ),
        (
            "Смартфоны (phone)",
            split.phone_count,
            split.phone_pct,
            CellTone::Good,
        ),
        (
            "Планшеты (tablet)",
            split.tablet_count,
            split.tablet_pct,
            CellTone::Muted,
        ),
    ];
    let rows: Vec<Vec<String>> = buckets
        .iter()
        .map(|(name, cnt, pct, _)| vec![(*name).to_owned(), cnt.to_string(), format!("{pct:.1}%")])
        .collect();
    let rich_rows: Vec<Vec<StyledCell>> = buckets
        .iter()
        .map(|(name, cnt, pct, tone)| {
            vec![
                StyledCell::plain(*name),
                StyledCell::new(format_int(*cnt), *tone),
                StyledCell::plain(format!("{pct:.1}%")),
                StyledCell::new(render_bar(*pct / 100.0, 12), CellTone::Accent),
            ]
        })
        .collect();
    let table = TableData {
        headers: vec!["device".into(), "count".into(), "sharePct".into()],
        rows,
        jsonl_items: vec![serde_json::to_value(&split).unwrap_or(Value::Null)],
        markdown_override: None,
        rich: Some(RichTable {
            title: Some(format!(
                "Сплит по устройствам: «{}»  |  Всего: {}",
                split.phrase,
                format_int(split.total_count)
            )),
            chart: None,
            headers: vec![
                "Устройство".into(),
                "Показы".into(),
                "Доля".into(),
                "График".into(),
            ],
            alignments: vec![
                ColumnAlign::Left,
                ColumnAlign::Right,
                ColumnAlign::Right,
                ColumnAlign::Left,
            ],
            rows: rich_rows,
            footer: Some(split.verdict.clone()),
        }),
    };
    let hint = CostHint {
        cost_kopecks: bills.iter().map(|b| b.cost_kopecks).sum(),
        api_calls: bills.iter().map(|b| b.api_calls).sum(),
        cache_hits: bills.iter().map(|b| u32::from(b.cached)).sum(),
    };
    emit_cli(
        cli,
        use_color,
        &json!({ "devices": split, "billing": bills }),
        Some(&table),
    )
    .map(|s| (s, Some(hint)))
}

async fn cmd_export(
    cli: &Cli,
    client: &WordstatClient,
    args: &ExportArgs,
    use_color: bool,
) -> Result<(String, Option<CostHint>), WordstatError> {
    let (resp, base_phrase, billing, hint) = if let Some(path) = &args.from_file {
        if cli.dry_run {
            return emit_dry_run(cli, client, use_color, OperationKind::Top, &[]);
        }
        let raw_text = std::fs::read_to_string(path)?;
        let val: Value = serde_json::from_str(&raw_text).map_err(|e| {
            WordstatError::Validation(format!("Некорректный JSON в файле {}: {e}", path.display()))
        })?;
        let (list, inferred_base) = extract_items_from_json(&val)?;
        let base = args.phrase.clone().or(inferred_base).unwrap_or_default();
        let total = list
            .iter()
            .map(|p| p.count)
            .fold(0_i64, i64::saturating_add);
        let resp = TopRequestsApiResponse {
            total_count: total,
            results: list,
            associations: Vec::new(),
        };
        (
            resp,
            base,
            json!({ "method": "LocalExport", "costKopecks": 0, "estimatedCostRub": 0.0, "cached": true, "apiCalls": 0 }),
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
        let region_ids = resolve_region_args(client, &args.regions).await?;
        let devices = parse_device_args(&args.devices)?;
        let params = TopRequestsParams {
            phrase: phrase.to_owned(),
            num_phrases: args.num_phrases,
            region_ids,
            devices,
        };
        if cli.dry_run {
            let body = build_top_body(&params)?;
            return emit_dry_run(cli, client, use_color, OperationKind::Top, &[body]);
        }
        let (resp, bill) = client.top_requests(&params, cli.no_cache).await?;
        let hint = CostHint::from_billing(&bill);
        (
            resp,
            phrase.to_owned(),
            serde_json::to_value(bill).unwrap_or(Value::Null),
            hint,
        )
    };

    let analysis = analyze_top(
        &resp,
        &AnalyzeOptions {
            base_phrase: base_phrase.clone(),
            min_count: 0,
            dedupe: true,
            dedupe_order: false,
            exclude_tokens: args.exclude_tokens.clone(),
            brand_tokens: Vec::new(),
        },
    );
    let mut intent_by_phrase: HashMap<String, IntentKind> = HashMap::new();
    let mut clean_items = Vec::with_capacity(analysis.clean_phrases.len());
    for item in &analysis.clean_phrases {
        intent_by_phrase.insert(item.phrase.to_lowercase(), item.intent);
        clean_items.push(PhraseCount {
            phrase: item.phrase.clone(),
            count: item.count,
        });
    }
    let clusters = cluster_phrases(&clean_items, &base_phrase, args.max_clusters);

    let mut csv_rows = Vec::new();
    let mut rich_rows = Vec::new();
    let mut json_rows = Vec::new();
    let mut jsonl_items = Vec::new();
    for cluster in &clusters {
        for item in &cluster.phrases {
            let intent = intent_by_phrase
                .get(&item.phrase.to_lowercase())
                .copied()
                .unwrap_or(IntentKind::Commercial);
            let (intent_lbl, intent_tone) = intent_meta(intent);
            csv_rows.push(vec![
                cluster.name.clone(),
                item.phrase.clone(),
                item.count.to_string(),
                intent_lbl.to_owned(),
                cluster.suggested_headline.clone(),
            ]);
            if rich_rows.len() < 25 {
                rich_rows.push(vec![
                    StyledCell::new(&cluster.name, CellTone::Accent),
                    StyledCell::plain(&item.phrase),
                    StyledCell::new(format_int(item.count), CellTone::Strong),
                    StyledCell::new(intent_lbl, intent_tone),
                    StyledCell::new(&cluster.suggested_headline, CellTone::Muted),
                ]);
            }
            let obj = json!({
                "group": cluster.name,
                "phrase": item.phrase,
                "count": item.count,
                "intent": intent_lbl,
                "headline": cluster.suggested_headline,
            });
            jsonl_items.push(obj.clone());
            json_rows.push(obj);
        }
    }

    let export_table = TableData {
        headers: vec![
            "group".into(),
            "phrase".into(),
            "count".into(),
            "intent".into(),
            "headline".into(),
        ],
        rows: csv_rows,
        jsonl_items,
        markdown_override: None,
        rich: Some(RichTable {
            title: Some(format!(
                "Экспорт семантики: «{}»  |  Фраз: {}  |  Групп: {}",
                base_phrase,
                json_rows.len(),
                clusters.len()
            )),
            chart: None,
            headers: vec![
                "Группа".into(),
                "Фраза".into(),
                "Показы".into(),
                "Интент".into(),
                "Заголовок".into(),
            ],
            alignments: vec![
                ColumnAlign::Left,
                ColumnAlign::Left,
                ColumnAlign::Right,
                ColumnAlign::Left,
                ColumnAlign::Left,
            ],
            rows: rich_rows,
            footer: if analysis.minus_words.is_empty() {
                None
            } else {
                Some(format!(
                    "Минус-слова ({}): {}",
                    analysis.minus_words.len(),
                    analysis.minus_words_string
                ))
            },
        }),
    };

    let region_hint = join_region_hint(&args.regions);
    let resolved_out = args.out.as_ref().map(|p| {
        resolve_artifact_path(p, &base_phrase, region_hint.as_deref(), "semantics", "csv")
    });
    let resolved_minus = args
        .minus_out
        .as_ref()
        .map(|p| resolve_artifact_path(p, &base_phrase, region_hint.as_deref(), "minus", "txt"));

    if let Some(out_path) = &resolved_out {
        let csv_raw =
            format_output_with_color(OutputFormat::Csv, &Value::Null, Some(&export_table), false)?;
        write_text_artifact(out_path, &apply_utf8_bom(csv_raw, true))?;
    }
    if let Some(minus_path) = &resolved_minus {
        let mut minus_body = analysis
            .minus_words
            .iter()
            .map(|m| format!("-{}", m.token))
            .collect::<Vec<_>>()
            .join("\n");
        if !minus_body.is_empty() {
            minus_body.push('\n');
        }
        write_text_artifact(minus_path, &minus_body)?;
    }

    let payload = json!({
        "basePhrase": base_phrase,
        "exportedRows": json_rows.len(),
        "clusters": clusters.len(),
        "minusWordsCount": analysis.minus_words.len(),
        "minusWordsString": analysis.minus_words_string,
        "csvPath": resolved_out.as_ref().map(|p| p.display().to_string()),
        "minusPath": resolved_minus.as_ref().map(|p| p.display().to_string()),
        "rows": json_rows,
        "billing": billing,
    });
    emit_cli(cli, use_color, &payload, Some(&export_table)).map(|s| (s, Some(hint)))
}

fn cmd_operator(
    cli: &Cli,
    action: &OperatorAction,
    use_color: bool,
) -> Result<String, WordstatError> {
    match action {
        OperatorAction::Validate { phrase, target } => {
            let t = PhraseTarget::parse(target)?;
            validate_phrase(phrase, t)?;
            emit_cli(
                cli,
                use_color,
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
            emit_cli(cli, use_color, &built, None)
        }
    }
}

async fn cmd_raw(
    cli: &Cli,
    client: &WordstatClient,
    args: &RawArgs,
    use_color: bool,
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
    emit_cli(
        cli,
        use_color,
        &json!({ "data": data, "billing": billing }),
        None,
    )
    .map(|s| (s, Some(hint)))
}

fn cmd_cache(
    cli: &Cli,
    client: &WordstatClient,
    action: &CacheAction,
    use_color: bool,
) -> Result<String, WordstatError> {
    match action {
        CacheAction::Stats => {
            let stats = client.store().cache_stats()?;
            let kb = stats.total_bytes as f64 / 1024.0;
            let rows = vec![
                vec!["totalEntries".into(), stats.total_entries.to_string()],
                vec!["activeEntries".into(), stats.active_entries.to_string()],
                vec!["expiredEntries".into(), stats.expired_entries.to_string()],
                vec!["snapshotEntries".into(), stats.snapshot_entries.to_string()],
                vec!["totalBytes".into(), stats.total_bytes.to_string()],
            ];
            let mut rich_rows = vec![
                vec![
                    StyledCell::plain("Всего записей"),
                    StyledCell::new(stats.total_entries.to_string(), CellTone::Strong),
                ],
                vec![
                    StyledCell::plain("Активных"),
                    StyledCell::new(stats.active_entries.to_string(), CellTone::Good),
                ],
                vec![
                    StyledCell::plain("Просроченных"),
                    StyledCell::new(
                        stats.expired_entries.to_string(),
                        if stats.expired_entries > 0 {
                            CellTone::Warn
                        } else {
                            CellTone::Muted
                        },
                    ),
                ],
                vec![
                    StyledCell::plain("Снимков (для diff)"),
                    StyledCell::new(stats.snapshot_entries.to_string(), CellTone::Accent),
                ],
                vec![
                    StyledCell::plain("Размер кэша"),
                    StyledCell::plain(format!("{kb:.1} КБ")),
                ],
            ];
            for (ep, cnt) in &stats.by_endpoint {
                rich_rows.push(vec![
                    StyledCell::new(format!("  {ep}"), CellTone::Muted),
                    StyledCell::plain(cnt.to_string()),
                ]);
            }
            let table = TableData {
                headers: vec!["metric".into(), "value".into()],
                rows,
                jsonl_items: vec![],
                markdown_override: None,
                rich: Some(RichTable {
                    title: Some("Локальный кэш SQLite".into()),
                    chart: None,
                    headers: vec!["Метрика".into(), "Значение".into()],
                    alignments: vec![ColumnAlign::Left, ColumnAlign::Right],
                    rows: rich_rows,
                    footer: None,
                }),
            };
            emit_cli(cli, use_color, &stats, Some(&table))
        }
        CacheAction::Clear { endpoint } => {
            let removed = client.store().cache_clear(endpoint.as_deref())?;
            emit_cli(
                cli,
                use_color,
                &json!({ "removed": removed, "endpoint": endpoint }),
                None,
            )
        }
        CacheAction::Prune => {
            let removed = client.store().cache_prune()?;
            emit_cli(cli, use_color, &json!({ "pruned": removed }), None)
        }
    }
}

fn cmd_budget(
    cli: &Cli,
    client: &WordstatClient,
    args: &BudgetArgs,
    use_color: bool,
) -> Result<String, WordstatError> {
    let folder = (!args.all_folders)
        .then_some(client.config().folder_id.as_deref())
        .flatten();
    let status = client
        .store()
        .budget_status(folder, client.config().budget)?;
    let rows = vec![
        vec!["hour".into(), format!("{:.2}", status.spent_hour_rub)],
        vec!["day".into(), format!("{:.2}", status.spent_day_rub)],
    ];
    let rich_rows = vec![
        vec![
            StyledCell::plain("За последний час"),
            StyledCell::new(
                format_spend_pair(status.spent_hour_kopecks, status.limit_hour_kopecks),
                CellTone::Strong,
            ),
        ],
        vec![
            StyledCell::plain("За последние 24ч"),
            StyledCell::new(
                format_spend_pair(status.spent_day_kopecks, status.limit_day_kopecks),
                CellTone::Strong,
            ),
        ],
    ];
    let table = TableData {
        headers: vec!["period".into(), "spentRub".into()],
        rows,
        jsonl_items: vec![],
        markdown_override: None,
        rich: Some(RichTable {
            title: Some("Контроль бюджета (SQLite)".into()),
            chart: None,
            headers: vec!["Окно".into(), "Потрачено / лимит".into()],
            alignments: vec![ColumnAlign::Left, ColumnAlign::Right],
            rows: rich_rows,
            footer: None,
        }),
    };
    emit_cli(cli, use_color, &status, Some(&table))
}

async fn cmd_doctor(
    cli: &Cli,
    client: &WordstatClient,
    args: &DoctorArgs,
    use_color: bool,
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
    let auth_mode = cfg.auth.as_ref().map_or("отсутствует", |a| a.mode_name());
    let mut csv_rows = vec![
        vec!["authMode".into(), auth_mode.to_owned()],
        vec!["dbPath".into(), cfg.db_path.display().to_string()],
        vec![
            "activeCacheEntries".into(),
            cache.active_entries.to_string(),
        ],
        vec![
            "spent24h".into(),
            format_spend_pair(budget.spent_day_kopecks, budget.limit_day_kopecks),
        ],
    ];
    let mut rich_rows = vec![
        vec![
            StyledCell::plain("Авторизация"),
            StyledCell::new(
                auth_mode,
                if cfg.auth.is_some() {
                    CellTone::Good
                } else {
                    CellTone::Warn
                },
            ),
        ],
        vec![
            StyledCell::plain("База SQLite"),
            StyledCell::plain(cfg.db_path.display().to_string()),
        ],
        vec![
            StyledCell::plain("Активных записей в кэше"),
            StyledCell::new(cache.active_entries.to_string(), CellTone::Strong),
        ],
        vec![
            StyledCell::plain("Расходы за 24ч"),
            StyledCell::plain(format_spend_pair(
                budget.spent_day_kopecks,
                budget.limit_day_kopecks,
            )),
        ],
    ];
    if let Some(ref l) = live {
        let summary = format!("OK ({} регионов, {} мс)", l["regionsCount"], l["latencyMs"]);
        csv_rows.push(vec!["liveApi".into(), summary.clone()]);
        rich_rows.push(vec![
            StyledCell::plain("Live API (getRegionsTree)"),
            StyledCell::new(summary, CellTone::Good),
        ]);
    }
    let table = TableData {
        headers: vec!["check".into(), "status".into()],
        rows: csv_rows,
        jsonl_items: vec![],
        markdown_override: None,
        rich: Some(RichTable {
            title: Some("Диагностика wordstat".into()),
            chart: None,
            headers: vec!["Параметр".into(), "Состояние".into()],
            alignments: vec![ColumnAlign::Left, ColumnAlign::Left],
            rows: rich_rows,
            footer: None,
        }),
    };
    emit_cli(cli, use_color, &payload, Some(&table))
}

fn write_text_artifact(path: &std::path::Path, content: &str) -> Result<(), WordstatError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content)?;
    Ok(())
}

const fn format_extension(fmt: OutputFormat) -> &'static str {
    match fmt {
        OutputFormat::Json | OutputFormat::Pretty => "json",
        OutputFormat::Jsonl => "jsonl",
        OutputFormat::Csv => "csv",
        OutputFormat::Tsv => "tsv",
        OutputFormat::Markdown => "md",
        OutputFormat::Table => "txt",
    }
}

fn join_region_hint(regions: &[String]) -> Option<String> {
    (!regions.is_empty()).then(|| regions.join("_"))
}

fn command_artifact_hints(cmd: &Command) -> (&'static str, String, Option<String>) {
    match cmd {
        Command::Top(a) => (
            "top",
            a.phrases.first().cloned().unwrap_or_default(),
            join_region_hint(&a.regions),
        ),
        Command::Dynamics(a) => (
            "dynamics",
            a.phrases.first().cloned().unwrap_or_default(),
            join_region_hint(&a.regions),
        ),
        Command::Regions(a) => (
            "regions",
            a.phrases.first().cloned().unwrap_or_default(),
            join_region_hint(&a.filter_regions),
        ),
        Command::Report(a) => ("report", a.phrase.clone(), join_region_hint(&a.regions)),
        Command::Compare(a) => (
            "compare",
            a.phrases.first().cloned().unwrap_or_default(),
            join_region_hint(&a.regions),
        ),
        Command::Cluster(a) => (
            "cluster",
            a.phrase
                .clone()
                .or_else(|| a.base_phrase.clone())
                .unwrap_or_default(),
            join_region_hint(&a.regions),
        ),
        Command::Diff(a) => ("diff", a.phrase.clone(), join_region_hint(&a.regions)),
        Command::Exact(a) => ("exact", a.phrase.clone(), join_region_hint(&a.regions)),
        Command::Devices(a) => ("devices", a.phrase.clone(), join_region_hint(&a.regions)),
        Command::Export(a) => (
            "export",
            a.phrase.clone().unwrap_or_default(),
            join_region_hint(&a.regions),
        ),
        Command::Region { .. } => ("region", "tree".to_owned(), None),
        Command::Operator { .. } => ("operator", "query".to_owned(), None),
        Command::Raw(_) => ("raw", "api".to_owned(), None),
        Command::Cache { .. } => ("cache", "stats".to_owned(), None),
        Command::Budget(_) => ("budget", "ledger".to_owned(), None),
        Command::Doctor(_) => ("doctor", "check".to_owned(), None),
        Command::Completions { .. } | Command::Mcp(_) => ("wordstat", "out".to_owned(), None),
    }
}

fn translit_cyrillic_char(ch: char) -> &'static str {
    match ch {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' | 'ё' | 'э' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' | 'й' | 'ы' => "i",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ю' => "yu",
        'я' => "ya",
        'ъ' | 'ь' => "",
        _ => "-",
    }
}

fn slugify_filename(raw: &str, max_len: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_len));
    let mut last_dash = true;
    for ch in raw.chars().flat_map(char::to_lowercase) {
        if out.len() >= max_len {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
            continue;
        }
        let mapped = translit_cyrillic_char(ch);
        if mapped == "-" {
            if !last_dash && !out.is_empty() {
                out.push('-');
                last_dash = true;
            }
        } else if !mapped.is_empty() {
            for b in mapped.chars() {
                if out.len() >= max_len {
                    break;
                }
                out.push(b);
            }
            last_dash = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "query".to_owned()
    } else {
        out
    }
}

fn resolve_artifact_path(
    spec: &std::path::Path,
    phrase: &str,
    region_hint: Option<&str>,
    kind: &str,
    ext: &str,
) -> PathBuf {
    let raw = spec.to_str().unwrap_or_default();
    let dir = if spec == std::path::Path::new("auto") {
        PathBuf::from("wordstat-reports")
    } else if spec.is_dir() || raw.ends_with('/') || raw.ends_with('\\') {
        spec.to_path_buf()
    } else {
        return spec.to_path_buf();
    };

    let today = jiff::tz::TimeZone::UTC
        .to_datetime(jiff::Timestamp::now())
        .date()
        .to_string();
    let phrase_slug = slugify_filename(phrase, 40);
    let region_slug = region_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| "all".to_owned(), |s| slugify_filename(s, 24));
    let stem = format!("{today}_{phrase_slug}_{region_slug}_{kind}");

    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=9999 {
        let candidate = dir.join(format!("{stem}-{n}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-next.{ext}"))
}

struct BatchInputItem {
    phrase: String,
    input: Option<Value>,
}

fn parse_json_batch_items(path: &std::path::Path) -> Result<Vec<BatchInputItem>, WordstatError> {
    let raw = std::fs::read_to_string(path)?;
    let root: Value = serde_json::from_str(&raw).map_err(|e| {
        WordstatError::Validation(format!(
            "Некорректный JSON в --from-json ({}): {e}",
            path.display()
        ))
    })?;
    let arr = match root {
        Value::Array(items) => items,
        Value::Object(ref obj) if obj.get("items").is_some_and(Value::is_array) => obj
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => {
            return Err(WordstatError::Validation(
                "Файл --from-json должен содержать JSON-массив или объект {\"items\": [...]}"
                    .to_owned(),
            ));
        }
    };
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let phrase = match &entry {
            Value::String(s) => s.trim().to_owned(),
            Value::Object(obj) => ["phrase", "query", "term"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_str))
                .map(str::trim)
                .unwrap_or_default()
                .to_owned(),
            _ => String::new(),
        };
        if phrase.is_empty() {
            return Err(WordstatError::Validation(
                "Каждый элемент --from-json должен быть непустой строкой или объектом с полем phrase/query/term".to_owned(),
            ));
        }
        out.push(BatchInputItem {
            phrase,
            input: Some(entry),
        });
    }
    Ok(out)
}

fn collect_batch_inputs<R: BufRead>(
    positional: &[String],
    file: Option<&PathBuf>,
    from_json: Option<&PathBuf>,
    from_stdin: bool,
    stdin_reader: &mut R,
) -> Result<Vec<BatchInputItem>, WordstatError> {
    let mut items = Vec::new();
    for p in positional {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            items.push(BatchInputItem {
                phrase: trimmed.to_owned(),
                input: None,
            });
        }
    }
    if let Some(path) = file {
        let content = std::fs::read_to_string(path)?;
        for line in content.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                items.push(BatchInputItem {
                    phrase: trimmed.to_owned(),
                    input: None,
                });
            }
        }
    }
    if let Some(json_path) = from_json {
        items.extend(parse_json_batch_items(json_path)?);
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
                items.push(BatchInputItem {
                    phrase: trimmed.to_owned(),
                    input: None,
                });
            }
        }
    }
    if items.is_empty() {
        return Err(WordstatError::Validation(
            "Передайте минимум одну фразу (аргументом, --file, --from-json или --stdin)".to_owned(),
        ));
    }
    Ok(items)
}

fn merge_batch_inputs_into_json<T: serde::Serialize>(
    items: &[BatchItem<T>],
    inputs: &[BatchInputItem],
) -> Vec<Value> {
    items
        .iter()
        .enumerate()
        .map(|(idx, item)| {
            let mut val = serde_json::to_value(item).unwrap_or(Value::Null);
            if let Some(obj) = val.as_object_mut()
                && let Some(meta) = inputs.get(idx).and_then(|inp| inp.input.as_ref())
            {
                obj.insert("input".to_owned(), meta.clone());
            }
            val
        })
        .collect()
}

fn collect_batch_phrases<R: BufRead>(
    positional: &[String],
    file: Option<&PathBuf>,
    from_stdin: bool,
    stdin_reader: &mut R,
) -> Result<Vec<String>, WordstatError> {
    let inputs = collect_batch_inputs(positional, file, None, from_stdin, stdin_reader)?;
    Ok(inputs.into_iter().map(|i| i.phrase).collect())
}

async fn resolve_region_args(
    client: &WordstatClient,
    raw: &[String],
) -> Result<Vec<String>, WordstatError> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let needs_lookup = raw.iter().any(|s| {
        let t = s.trim();
        t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit())
    });
    let index = if needs_lookup {
        Some(client.region_index(false).await?.0)
    } else {
        None
    };

    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let trimmed = item.trim();
        if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
            out.push(parse_region_id_str(trimmed)?);
            continue;
        }
        if trimmed.is_empty() {
            return Err(WordstatError::Validation(
                "Регион не может быть пустым".to_owned(),
            ));
        }
        let Some(idx) = index.as_ref() else {
            continue;
        };
        let matches = idx.find(trimmed, 6);
        if matches.is_empty() {
            return Err(WordstatError::Validation(format!(
                "Регион «{trimmed}» не найден в справочнике. Проверьте название через `wordstat region find`."
            )));
        }
        let exact: Vec<_> = matches
            .iter()
            .filter(|m| m.match_type == MatchType::Exact)
            .collect();
        if exact.len() == 1 {
            out.push(exact[0].id.clone());
        } else if matches.len() == 1 {
            out.push(matches[0].id.clone());
        } else {
            let candidates: Vec<String> = matches
                .iter()
                .take(5)
                .map(|m| format!("{} ({})", m.label, m.id))
                .collect();
            return Err(WordstatError::Validation(format!(
                "Регион «{trimmed}» неоднозначен, уточните ID: {}",
                candidates.join(", ")
            )));
        }
    }
    Ok(out)
}

async fn resolve_region_labeled(
    client: &WordstatClient,
    raw: &[String],
) -> Result<Vec<(String, String)>, WordstatError> {
    let ids = resolve_region_args(client, raw).await?;
    let idx = client.region_index(false).await.ok().map(|(i, _)| i);
    Ok(ids
        .into_iter()
        .map(|id| {
            let label = idx
                .as_ref()
                .and_then(|i| i.get(&id))
                .map_or_else(|| id.clone(), |r| format!("{} ({id})", r.label));
            (id, label)
        })
        .collect())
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

    #[tokio::test]
    async fn bilingual_help_outputs_russian_by_default_and_english_on_flag() {
        let mut out_ru = Vec::new();
        let mut err_ru = Vec::new();
        let code_ru = run_cli_with_io(
            ["wordstat", "--help"],
            Cursor::new(Vec::new()),
            &mut out_ru,
            &mut err_ru,
            false,
        )
        .await;
        assert_eq!(code_ru, 0);
        let text_ru = String::from_utf8_lossy(&out_ru);
        assert!(text_ru.contains("Быстрый нативный CLI"));
        assert!(text_ru.contains("Сравнение 2–20 фраз"));

        let mut out_ru_flag = Vec::new();
        let mut err_ru_flag = Vec::new();
        let code_ru_flag = run_cli_with_io(
            ["wordstat", "--lang=ru", "--help"],
            Cursor::new(Vec::new()),
            &mut out_ru_flag,
            &mut err_ru_flag,
            false,
        )
        .await;
        assert_eq!(code_ru_flag, 0);
        assert!(String::from_utf8_lossy(&out_ru_flag).contains("Быстрый нативный CLI"));

        let mut out_en = Vec::new();
        let mut err_en = Vec::new();
        let code_en = run_cli_with_io(
            ["wordstat", "--lang", "en", "--help"],
            Cursor::new(Vec::new()),
            &mut out_en,
            &mut err_en,
            false,
        )
        .await;
        assert_eq!(code_en, 0);
        let text_en = String::from_utf8_lossy(&out_en);
        assert!(text_en.contains("Fast native CLI and MCP server"));
    }

    #[test]
    fn slugify_and_auto_artifact_naming_avoid_overwrites() {
        assert_eq!(
            slugify_filename("Уборка снега: щёткой и ёжик!", 40),
            "uborka-snega-shchetkoi-i-ezhik"
        );
        assert_eq!(slugify_filename("ъь---", 20), "query");
        assert_eq!(
            slugify_filename("абвгдеёжзийклмнопрстуфхцчшщюя", 64),
            "abvgdeezhziiklmnoprstufkhtschshshchyuya"
        );

        let explicit = PathBuf::from("/tmp/exact_name.html");
        assert_eq!(
            resolve_artifact_path(&explicit, "кофе", None, "report", "html"),
            explicit
        );

        let auto_default = resolve_artifact_path(
            std::path::Path::new("auto"),
            "Кофемашина",
            Some("Москва"),
            "report",
            "html",
        );
        assert!(
            auto_default
                .to_string_lossy()
                .starts_with("wordstat-reports")
        );
        assert!(
            auto_default
                .to_string_lossy()
                .contains("kofemashina_moskva_report.html")
        );

        let tmp = tempfile::tempdir().expect("tmp");
        let p1 = resolve_artifact_path(tmp.path(), "кофе", None, "trend", "svg");
        assert!(p1.to_string_lossy().ends_with("_kofe_all_trend.svg"));
        std::fs::write(&p1, "<svg/>").expect("w1");
        let p2 = resolve_artifact_path(tmp.path(), "кофе", None, "trend", "svg");
        assert!(p2.to_string_lossy().ends_with("-2.svg"));
        std::fs::write(&p2, "<svg/>").expect("w2");
        let p3 = resolve_artifact_path(tmp.path(), "кофе", None, "trend", "svg");
        assert!(p3.to_string_lossy().ends_with("-3.svg"));

        assert_eq!(format_extension(OutputFormat::Pretty), "json");
        assert_eq!(format_extension(OutputFormat::Jsonl), "jsonl");
        assert_eq!(format_extension(OutputFormat::Csv), "csv");
        assert_eq!(format_extension(OutputFormat::Tsv), "tsv");
        assert_eq!(format_extension(OutputFormat::Markdown), "md");
        assert_eq!(format_extension(OutputFormat::Table), "txt");

        let top_cmd = Command::Top(TopArgs {
            phrases: vec!["тест".into()],
            num_phrases: 10,
            regions: vec!["Москва".into()],
            devices: vec![],
            min_count: 0,
            no_dedupe: false,
            dedupe_order: false,
            no_associations: false,
            exclude_tokens: vec![],
            brand_tokens: vec![],
            raw: false,
            file: None,
            from_json: None,
            stdin: false,
        });
        assert_eq!(
            command_artifact_hints(&top_cmd),
            ("top", "тест".to_owned(), Some("Москва".to_owned()))
        );
        assert_eq!(
            command_artifact_hints(&Command::Doctor(DoctorArgs { live: false })).0,
            "doctor"
        );
        assert_eq!(
            command_artifact_hints(&Command::Budget(BudgetArgs { all_folders: false })).0,
            "budget"
        );
        assert_eq!(
            command_artifact_hints(&Command::Completions { shell: Shell::Zsh }).0,
            "wordstat"
        );
        assert!(
            slugify_filename("Очень длинная русская фраза для проверки усечения", 12).len() <= 12
        );
        for argv in [
            vec!["wordstat", "dynamics", "авто"],
            vec!["wordstat", "regions", "авто"],
            vec!["wordstat", "report", "авто"],
            vec!["wordstat", "compare", "авто", "вело"],
            vec!["wordstat", "cluster", "авто"],
            vec!["wordstat", "diff", "авто"],
            vec!["wordstat", "exact", "авто"],
            vec!["wordstat", "devices", "авто"],
            vec!["wordstat", "export", "авто"],
            vec!["wordstat", "region", "find", "Москва"],
            vec!["wordstat", "operator", "validate", "авто"],
            vec!["wordstat", "raw", "v2/wordstat/topRequests"],
            vec!["wordstat", "cache", "stats"],
            vec!["wordstat", "mcp"],
        ] {
            let parsed = Cli::try_parse_from(argv).expect("cli parse");
            assert!(!command_artifact_hints(&parsed.command).0.is_empty());
        }
    }
}
