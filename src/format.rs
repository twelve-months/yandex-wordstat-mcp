// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! CLI output formatters: JSON, pretty JSON, JSONL, CSV, TSV, rich Unicode tables, and Markdown.

use std::fmt::Write as _;

use anstyle::{AnsiColor, Color as Ansi, Effects, Style};
use clap::ValueEnum;
use comfy_table::{Attribute, Cell, CellAlignment, Color, ContentArrangement, Table, presets};
use serde::Serialize;

use crate::error::WordstatError;

/// Supported CLI output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum OutputFormat {
    /// Compact single-line JSON.
    #[default]
    Json,
    /// Pretty-printed JSON.
    Pretty,
    /// Newline-delimited JSON rows.
    Jsonl,
    /// RFC-4180 CSV.
    Csv,
    /// Tab-separated values.
    Tsv,
    /// Aligned Unicode table (rounded borders, bars, optional ANSI colors).
    Table,
    /// GitHub-flavored Markdown table/report.
    Markdown,
}

/// Color policy for terminal tables and stderr hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum ColorChoice {
    /// Enable ANSI colors only when output targets an interactive TTY and `NO_COLOR` is unset.
    #[default]
    Auto,
    /// Force ANSI color codes regardless of TTY state.
    Always,
    /// Never emit ANSI escape codes.
    Never,
}

/// Resolves whether ANSI styling should be emitted for a stream.
#[must_use]
pub const fn resolve_color(choice: ColorChoice, is_tty: bool, no_color: bool) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => is_tty && !no_color,
    }
}

/// Formats a signed integer with space-separated thousands (`1250400` -> `"1 250 400"`).
#[must_use]
pub fn format_int(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3 + usize::from(n < 0));
    if n < 0 {
        out.push('-');
    }
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// Renders a fixed-width proportional bar (`████░░░░`) for ratios clamped to `0.0..=1.0`.
#[must_use]
pub fn render_bar(ratio: f64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let clamped = if ratio.is_nan() {
        0.0
    } else {
        ratio.clamp(0.0, 1.0)
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let filled = ((clamped * width as f64).round() as usize).min(width);
    let mut out = String::with_capacity(width * 3);
    for _ in 0..filled {
        out.push('█');
    }
    for _ in filled..width {
        out.push('░');
    }
    out
}

/// Renders a compact Unicode sparkline (`▁▂▃▄▅▆▇█`) across chronological counts.
#[must_use]
pub fn render_sparkline(values: &[i64]) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    if values.is_empty() {
        return String::new();
    }
    let mut min_v = values[0];
    let mut max_v = values[0];
    for &v in values {
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    if max_v <= min_v {
        return std::iter::repeat_n('▄', values.len()).collect();
    }
    let span = (max_v - min_v) as f64;
    let mut out = String::with_capacity(values.len() * 3);
    for &v in values {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let idx = ((((v - min_v) as f64 / span) * 7.0).round() as usize).min(7);
        out.push(BARS[idx]);
    }
    out
}

/// Prepends a UTF-8 BOM (`\u{FEFF}`) so Microsoft Excel opens Cyrillic CSV/TSV cleanly.
#[must_use]
pub fn apply_utf8_bom(s: String, enabled: bool) -> String {
    if enabled && !s.starts_with('\u{FEFF}') {
        format!("\u{FEFF}{s}")
    } else {
        s
    }
}

/// Renders a multi-line Unicode line chart (`rasciigraph`) with Y axis for terminal tables.
#[must_use]
pub fn render_line_chart(values: &[i64], height: u32, width: u32) -> String {
    if values.len() < 2 {
        return String::new();
    }
    let mut min_v = values[0];
    let mut max_v = values[0];
    for &v in values {
        min_v = min_v.min(v);
        max_v = max_v.max(v);
    }
    if min_v == max_v {
        return format!(
            "  {} ┤ {}",
            format_int(min_v),
            "─".repeat((width as usize).clamp(4, 32))
        );
    }
    let series: Vec<f64> = values.iter().map(|&v| v as f64).collect();
    rasciigraph::plot(
        series,
        rasciigraph::Config::default()
            .with_height(height.max(3))
            .with_width(width.max(12))
            .with_offset(2),
    )
    .trim_end_matches('\n')
    .to_owned()
}

/// Column horizontal alignment inside [`RichTable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnAlign {
    /// Left-aligned text cells.
    Left,
    /// Right-aligned numeric or metric cells.
    Right,
}

/// Semantic cell tone rendered via ANSI styles when colors are enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellTone {
    /// Default unstyled cell.
    #[default]
    Normal,
    /// Positive signal (transactional intent, high affinity, OK).
    Good,
    /// Commercial/informational highlight.
    Accent,
    /// Caution/informational metric.
    Warn,
    /// Muted/secondary noise or zero value.
    Muted,
    /// Bold emphasis without color.
    Strong,
}

/// Cell text paired with semantic tone for terminal table rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyledCell {
    /// Cell display string.
    pub text: String,
    /// Semantic highlight tone.
    pub tone: CellTone,
}

impl StyledCell {
    /// Creates an unstyled cell.
    #[must_use]
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: CellTone::Normal,
        }
    }

    /// Creates a semantically toned cell.
    #[must_use]
    pub fn new(text: impl Into<String>, tone: CellTone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// Rich human-readable table projection used exclusively for `--format table`.
#[derive(Debug, Clone)]
pub struct RichTable {
    /// Optional header summary line printed directly above the table.
    pub title: Option<String>,
    /// Optional ASCII/Unicode line chart printed between `title` and the table.
    pub chart: Option<String>,
    /// Display column titles.
    pub headers: Vec<String>,
    /// Per-column alignments matching `headers.len()`.
    pub alignments: Vec<ColumnAlign>,
    /// Styled rows.
    pub rows: Vec<Vec<StyledCell>>,
    /// Optional concise footnote printed directly below the table.
    pub footer: Option<String>,
}

/// Tabular projection used by `csv`, `tsv`, `table`, and `markdown` renderers.
#[derive(Debug, Clone)]
pub struct TableData {
    /// Machine-readable column headers.
    pub headers: Vec<String>,
    /// Machine-readable data rows matching `headers.len()`.
    pub rows: Vec<Vec<String>>,
    /// Individual serializable items for `jsonl` output.
    pub jsonl_items: Vec<serde_json::Value>,
    /// Optional rich Markdown override (used by `report`).
    pub markdown_override: Option<String>,
    /// Optional rich terminal table for `--format table`.
    pub rich: Option<RichTable>,
}

/// Formats `payload` according to `format` with plain monochrome terminal tables.
pub fn format_output<T: Serialize>(
    format: OutputFormat,
    payload: &T,
    table: Option<&TableData>,
) -> Result<String, WordstatError> {
    format_output_with_color(format, payload, table, false)
}

/// Formats `payload` according to `format`, enabling ANSI table colors when `use_color` is true.
pub fn format_output_with_color<T: Serialize>(
    format: OutputFormat,
    payload: &T,
    table: Option<&TableData>,
    use_color: bool,
) -> Result<String, WordstatError> {
    match format {
        OutputFormat::Json => serde_json::to_string(payload)
            .map_err(|e| WordstatError::Transport(format!("Ошибка JSON: {e}"))),
        OutputFormat::Pretty => serde_json::to_string_pretty(payload)
            .map_err(|e| WordstatError::Transport(format!("Ошибка JSON: {e}"))),
        OutputFormat::Jsonl => {
            if let Some(t) = table
                && !t.jsonl_items.is_empty()
            {
                let mut lines = Vec::with_capacity(t.jsonl_items.len());
                for item in &t.jsonl_items {
                    lines.push(
                        serde_json::to_string(item)
                            .map_err(|e| WordstatError::Transport(format!("Ошибка JSONL: {e}")))?,
                    );
                }
                return Ok(lines.join("\n"));
            }
            serde_json::to_string(payload)
                .map_err(|e| WordstatError::Transport(format!("Ошибка JSONL: {e}")))
        }
        OutputFormat::Csv => render_delimited(table, b',', payload),
        OutputFormat::Tsv => render_delimited(table, b'\t', payload),
        OutputFormat::Table => render_table_output(table, payload, use_color),
        OutputFormat::Markdown => {
            if let Some(t) = table {
                if let Some(md) = &t.markdown_override {
                    return Ok(md.clone());
                }
                return Ok(render_markdown_table(&t.headers, &t.rows));
            }
            serde_json::to_string_pretty(payload)
                .map_err(|e| WordstatError::Transport(format!("Ошибка JSON: {e}")))
        }
    }
}

fn render_delimited<T: Serialize>(
    table: Option<&TableData>,
    delimiter: u8,
    fallback: &T,
) -> Result<String, WordstatError> {
    let Some(t) = table else {
        return serde_json::to_string_pretty(fallback)
            .map_err(|e| WordstatError::Transport(format!("Ошибка сериализации: {e}")));
    };
    let mut writer = csv::WriterBuilder::new()
        .delimiter(delimiter)
        .from_writer(Vec::new());
    writer
        .write_record(&t.headers)
        .map_err(|e| WordstatError::Transport(format!("Ошибка записи таблицы: {e}")))?;
    for row in &t.rows {
        writer
            .write_record(row)
            .map_err(|e| WordstatError::Transport(format!("Ошибка записи строки: {e}")))?;
    }
    let bytes = writer
        .into_inner()
        .map_err(|e| WordstatError::Transport(format!("Ошибка буфера CSV: {e}")))?;
    String::from_utf8(bytes)
        .map(|s| s.trim_end_matches('\n').to_owned())
        .map_err(|e| WordstatError::Transport(format!("Ошибка UTF-8: {e}")))
}

fn render_table_output<T: Serialize>(
    table: Option<&TableData>,
    fallback: &T,
    use_color: bool,
) -> Result<String, WordstatError> {
    let Some(t) = table else {
        return serde_json::to_string_pretty(fallback)
            .map_err(|e| WordstatError::Transport(format!("Ошибка сериализации: {e}")));
    };
    if let Some(rich) = &t.rich {
        return Ok(render_rich_table(rich, use_color));
    }
    let owned = RichTable {
        title: None,
        chart: None,
        headers: t.headers.clone(),
        alignments: vec![ColumnAlign::Left; t.headers.len()],
        rows: t
            .rows
            .iter()
            .map(|r| r.iter().map(StyledCell::plain).collect())
            .collect(),
        footer: None,
    };
    Ok(render_rich_table(&owned, use_color))
}

/// Renders a [`RichTable`] using rounded Unicode borders (`comfy-table`) and optional ANSI color.
#[must_use]
pub fn render_rich_table(rich: &RichTable, use_color: bool) -> String {
    if rich.headers.is_empty() {
        return String::new();
    }

    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED.with_rounded_corners())
        .set_content_arrangement(ContentArrangement::Dynamic);

    let header_cells: Vec<Cell> = rich
        .headers
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let mut cell = Cell::new(h).set_alignment(to_comfy_align(
                rich.alignments.get(i).copied().unwrap_or(ColumnAlign::Left),
            ));
            if use_color {
                cell = cell.add_attribute(Attribute::Bold).fg(Color::Cyan);
            }
            cell
        })
        .collect();
    table.set_header(header_cells);

    for row in &rich.rows {
        let styled_row: Vec<Cell> = (0..rich.headers.len())
            .map(|i| {
                let align =
                    to_comfy_align(rich.alignments.get(i).copied().unwrap_or(ColumnAlign::Left));
                let sc = row.get(i);
                let text = sc.map_or("", |c| c.text.as_str());
                let mut cell = Cell::new(text).set_alignment(align);
                if use_color && let Some(c) = sc {
                    cell = apply_tone(cell, c.tone);
                }
                cell
            })
            .collect();
        table.add_row(styled_row);
    }

    let mut out = String::new();
    if let Some(title) = &rich.title {
        if use_color {
            let style = Style::new().bold();
            let _ = writeln!(out, "{style}{title}{style:#}");
        } else {
            let _ = writeln!(out, "{title}");
        }
    }
    if let Some(chart) = &rich.chart
        && !chart.is_empty()
    {
        if use_color {
            let style = Style::new().fg_color(Some(Ansi::Ansi(AnsiColor::Cyan)));
            let _ = writeln!(out, "{style}{chart}{style:#}");
        } else {
            let _ = writeln!(out, "{chart}");
        }
    }
    out.push_str(&table.to_string());
    if let Some(footer) = &rich.footer {
        out.push('\n');
        if use_color {
            let style = Style::new() | Effects::DIMMED;
            out.push_str(&format!("{style}{footer}{style:#}"));
        } else {
            out.push_str(footer);
        }
    }
    out
}

const fn to_comfy_align(align: ColumnAlign) -> CellAlignment {
    match align {
        ColumnAlign::Left => CellAlignment::Left,
        ColumnAlign::Right => CellAlignment::Right,
    }
}

fn apply_tone(cell: Cell, tone: CellTone) -> Cell {
    match tone {
        CellTone::Normal => cell,
        CellTone::Good => cell.fg(Color::Green),
        CellTone::Accent => cell.fg(Color::Cyan),
        CellTone::Warn => cell.fg(Color::Yellow),
        CellTone::Muted => cell.fg(Color::DarkGrey),
        CellTone::Strong => cell.add_attribute(Attribute::Bold),
    }
}

fn render_markdown_table(headers: &[String], rows: &[Vec<String>]) -> String {
    if headers.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let _ = writeln!(out, "| {} |", headers.join(" | "));
    let seps: Vec<&str> = headers.iter().map(|_| "---").collect();
    let _ = writeln!(out, "| {} |", seps.join(" | "));
    for row in rows {
        let escaped: Vec<String> = row.iter().map(|c| c.replace('|', "\\|")).collect();
        let _ = writeln!(out, "| {} |", escaped.join(" | "));
    }
    out.trim_end_matches('\n').to_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn resolves_color_and_visual_helpers() {
        assert!(!resolve_color(ColorChoice::Auto, false, false));
        assert!(resolve_color(ColorChoice::Auto, true, false));
        assert!(!resolve_color(ColorChoice::Auto, true, true));
        assert!(resolve_color(ColorChoice::Always, false, true));
        assert!(!resolve_color(ColorChoice::Never, true, false));

        assert_eq!(format_int(0), "0");
        assert_eq!(format_int(999), "999");
        assert_eq!(format_int(1_250_400), "1 250 400");
        assert_eq!(format_int(-42_000), "-42 000");

        assert_eq!(render_bar(0.0, 0), "");
        assert_eq!(render_bar(f64::NAN, 4), "░░░░");
        assert_eq!(render_bar(0.5, 4), "██░░");
        assert_eq!(render_bar(2.0, 4), "████");

        assert_eq!(render_sparkline(&[]), "");
        assert_eq!(render_sparkline(&[100, 100, 100]), "▄▄▄");
        assert_eq!(render_sparkline(&[10, 50, 90]), "▁▅█");

        assert_eq!(render_line_chart(&[], 6, 30), "");
        assert_eq!(render_line_chart(&[100], 6, 30), "");
        assert!(render_line_chart(&[100, 100], 6, 20).contains("100 ┤"));
        let curve = render_line_chart(&[100, 250, 180, 420, 310], 5, 24);
        assert!(curve.contains('┤') || curve.contains('┼'));

        assert_eq!(apply_utf8_bom("a,b".into(), false), "a,b");
        assert_eq!(apply_utf8_bom("a,b".into(), true), "\u{FEFF}a,b");
        assert_eq!(apply_utf8_bom("\u{FEFF}a,b".into(), true), "\u{FEFF}a,b");
    }

    #[test]
    fn formats_json_jsonl_csv_tsv_rich_table_and_markdown() {
        let payload = json!({"ok": true, "rows": 2});
        let rich = RichTable {
            title: Some("Заголовок".into()),
            chart: Some(render_line_chart(&[10, 40, 20, 80], 4, 20)),
            headers: vec!["Фраза".into(), "Показы".into(), "Интент".into()],
            alignments: vec![ColumnAlign::Left, ColumnAlign::Right, ColumnAlign::Left],
            rows: vec![
                vec![
                    StyledCell::plain("купить авто"),
                    StyledCell::new("100", CellTone::Strong),
                    StyledCell::new("transactional", CellTone::Good),
                ],
                vec![
                    StyledCell::plain("авто обзор"),
                    StyledCell::plain("50"),
                    StyledCell::new("informational", CellTone::Warn),
                ],
                vec![
                    StyledCell::plain("авто авито"),
                    StyledCell::new("10", CellTone::Muted),
                    StyledCell::new("commercial", CellTone::Accent),
                ],
            ],
            footer: Some("Примечание".into()),
        };
        let table = TableData {
            headers: vec!["phrase".into(), "count".into()],
            rows: vec![
                vec!["купить авто".into(), "100".into()],
                vec!["ремонт, авто".into(), "50".into()],
            ],
            jsonl_items: vec![
                json!({"phrase": "купить авто", "count": 100}),
                json!({"phrase": "ремонт, авто", "count": 50}),
            ],
            markdown_override: None,
            rich: Some(rich),
        };

        assert_eq!(
            format_output(OutputFormat::Json, &payload, Some(&table)).expect("json"),
            "{\"ok\":true,\"rows\":2}"
        );
        assert!(
            format_output(OutputFormat::Pretty, &payload, Some(&table))
                .expect("pretty")
                .contains('\n')
        );
        assert_eq!(
            format_output(OutputFormat::Jsonl, &payload, Some(&table))
                .expect("jsonl")
                .lines()
                .count(),
            2
        );
        let csv_out = format_output(OutputFormat::Csv, &payload, Some(&table)).expect("csv");
        assert!(csv_out.contains("\"ремонт, авто\",50"));
        let tsv_out = format_output(OutputFormat::Tsv, &payload, Some(&table)).expect("tsv");
        assert!(tsv_out.contains("купить авто\t100"));

        let tbl_plain = format_output(OutputFormat::Table, &payload, Some(&table)).expect("tbl");
        assert!(tbl_plain.contains('╭'));
        assert!(tbl_plain.contains('╰'));
        assert!(tbl_plain.contains("Заголовок"));
        assert!(tbl_plain.contains("Примечание"));
        assert!(!tbl_plain.contains("\x1b["));

        let tbl_color = format_output_with_color(OutputFormat::Table, &payload, Some(&table), true)
            .expect("tbl color");
        assert!(tbl_color.contains("\x1b["));
        assert!(tbl_color.contains('╭'));

        let md_out = format_output(OutputFormat::Markdown, &payload, Some(&table)).expect("md");
        assert!(md_out.contains("| phrase | count |"));

        let fallback = format_output(OutputFormat::Table, &payload, None).expect("fb");
        assert!(fallback.contains("\"ok\": true"));
        assert!(
            format_output(OutputFormat::Csv, &payload, None)
                .expect("fb csv")
                .contains("\"ok\"")
        );
        assert!(
            format_output(OutputFormat::Markdown, &payload, None)
                .expect("fb md")
                .contains("\"ok\"")
        );
        assert!(
            format_output(OutputFormat::Jsonl, &payload, None)
                .expect("fb jsonl")
                .contains("\"ok\":true")
        );

        let plain_tbl = TableData {
            headers: vec!["col".into()],
            rows: vec![vec!["val".into()]],
            jsonl_items: vec![],
            markdown_override: None,
            rich: None,
        };
        assert!(
            format_output(OutputFormat::Table, &payload, Some(&plain_tbl))
                .expect("plain tbl")
                .contains("val")
        );

        let empty_tbl = TableData {
            headers: vec![],
            rows: vec![],
            jsonl_items: vec![],
            markdown_override: None,
            rich: None,
        };
        assert_eq!(
            format_output(OutputFormat::Table, &payload, Some(&empty_tbl)).expect("et"),
            ""
        );
        assert_eq!(
            format_output(OutputFormat::Markdown, &payload, Some(&empty_tbl)).expect("em"),
            ""
        );

        let custom_md = TableData {
            headers: vec!["a".into()],
            rows: vec![vec!["x|y".into()]],
            jsonl_items: vec![],
            markdown_override: Some("# Custom".into()),
            rich: None,
        };
        assert_eq!(
            format_output(OutputFormat::Markdown, &payload, Some(&custom_md)).expect("cmd"),
            "# Custom"
        );
    }
}
