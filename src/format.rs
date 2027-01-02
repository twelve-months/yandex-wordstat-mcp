// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! CLI output formatters: JSON, pretty JSON, JSONL, CSV, TSV, rich Unicode tables, and Markdown.

use std::fmt::Write as _;

use anstyle::{AnsiColor, Color as Ansi, Effects, Style};
use charts_rs::{
    Align, AxisLabelOverflow, ChartBase, Color as ChartColor, HorizontalBarChart, LineChart,
    Margin as ChartMargin, MarkPoint, MarkPointCategory, Position, Series, Symbol, THEME_LIGHT,
    YAxisConfig,
};
use clap::ValueEnum;
use comfy_table::{Attribute, Cell, CellAlignment, Color, ContentArrangement, Table, presets};
use serde::Serialize;

use crate::error::WordstatError;
use crate::types::DynamicsPoint;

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

/// Escapes special XML/HTML characters (`&`, `<`, `>`, `"`, `'`) cleanly.
#[must_use]
pub fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Formats a time-series point date (`YYYY-MM` for clean monthly ticks, else `YYYY-MM-DD`).
fn format_svg_axis_date(raw: &str, monthly_only: bool) -> String {
    let day = raw.split('T').next().unwrap_or(raw);
    if monthly_only && day.len() >= 7 && day.ends_with("-01") {
        day[..7].to_owned()
    } else {
        day.to_owned()
    }
}

fn apply_resurf_chart_base(
    base: &mut ChartBase,
    width: f32,
    height: f32,
    margin: ChartMargin,
    background: ChartColor,
) {
    base.width = width;
    base.height = height;
    base.margin = margin;
    base.background_color = background;
    base.is_light = true;
    base.font_family =
        "Roboto, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif".to_owned();
    base.legend.show = Some(false);
    base.grid.stroke_color = "#eceef2".into();
    base.grid.stroke_width = 1.0;
    base.x_axis.stroke_color = "#e5e7eb".into();
    base.x_axis.font.color = "#666666".into();
    base.x_axis.font.size = 11.5;
    base.series.colors = vec!["#2563eb".into()];
    base.series.stroke_width = 2.4;
    base.series.smooth = true;
    base.series.fill = true;
    base.series.fill_opacity = Some(0.11);
    base.series.symbol = Some(Symbol::Circle(2.8, Some("#2563eb".into())));
}

fn ensure_y_axis_resurf(
    configs: &mut Vec<YAxisConfig>,
    formatter: Option<&str>,
    split_number: usize,
) {
    if configs.is_empty() {
        configs.push(YAxisConfig::default());
    }
    if let Some(y) = configs.get_mut(0) {
        y.font.color = "#666666".into();
        y.font.size = 11.5;
        y.stroke_color = ChartColor::transparent();
        y.split_number = split_number;
        y.formatter = formatter.map(str::to_owned);
    }
}

/// Converts English `,` thousands separators inside purely numeric SVG `<text>` nodes to spaces.
fn localize_svg_numeric_text_nodes(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(open_idx) = rest.find("<text") {
        let Some(rel_tag_end) = rest[open_idx..].find('>') else {
            break;
        };
        let body_start = open_idx + rel_tag_end + 1;
        let Some(rel_close) = rest[body_start..].find("</text>") else {
            break;
        };
        let body_end = body_start + rel_close;
        out.push_str(&rest[..body_start]);
        let body = &rest[body_start..body_end];
        let is_numeric_label = !body.is_empty()
            && body.bytes().all(|b| {
                b.is_ascii_digit() || matches!(b, b',' | b'.' | b'+' | b'-' | b'%' | b' ')
            });
        if is_numeric_label && body.contains(',') {
            out.push_str(&body.replace(',', " "));
        } else {
            out.push_str(body);
        }
        out.push_str("</text>");
        rest = &rest[body_end + "</text>".len()..];
    }
    out.push_str(rest);
    out
}

fn normalize_svg_viewbox(raw_svg: String, width: u32, height: u32, fluid: bool) -> String {
    let raw_svg = localize_svg_numeric_text_nodes(&raw_svg);
    let Some(start) = raw_svg.find("<svg ") else {
        return raw_svg;
    };
    let Some(rel_end) = raw_svg[start..].find('>') else {
        return raw_svg;
    };
    let end = start + rel_end;
    let open_tag = &raw_svg[start..end];
    let has_vb = open_tag.contains("viewBox=");
    if !has_vb && !fluid {
        let mut out = String::with_capacity(raw_svg.len() + 32);
        out.push_str(&raw_svg[..end]);
        let _ = write!(out, " viewBox=\"0 0 {width} {height}\"");
        out.push_str(&raw_svg[end..]);
        return out;
    }
    if fluid {
        let replacement = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" style=\"width:100%;height:auto;display:block\""
        );
        let mut out = String::with_capacity(raw_svg.len() + 64);
        out.push_str(&raw_svg[..start]);
        out.push_str(&replacement);
        out.push_str(&raw_svg[end..]);
        return out;
    }
    raw_svg
}

fn render_empty_dynamics_svg(
    phrase: &str,
    summary: Option<&str>,
    width: u32,
    height: u32,
    fluid: bool,
) -> String {
    let escaped_phrase = escape_xml(phrase);
    let escaped_sub = summary
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(escape_xml);
    let header = if fluid {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" style=\"width:100%;height:auto;display:block\" role=\"img\" aria-label=\"Динамика спроса: {escaped_phrase}\">"
        )
    } else {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" aria-label=\"Динамика спроса: {escaped_phrase}\">"
        )
    };
    let mut out = String::with_capacity(1024);
    let _ = writeln!(out, "{header}");
    if !fluid {
        let _ = writeln!(
            out,
            "  <rect x=\"0.5\" y=\"0.5\" width=\"{}\" height=\"{}\" rx=\"16\" fill=\"#ffffff\" stroke=\"#eceef2\" />",
            width.saturating_sub(1),
            height.saturating_sub(1)
        );
        let _ = writeln!(
            out,
            "  <text x=\"24\" y=\"32\" fill=\"#171717\" font-family=\"Roboto, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif\" font-size=\"16\" font-weight=\"600\">Динамика спроса: «{escaped_phrase}»</text>"
        );
        if let Some(sub) = escaped_sub {
            let _ = writeln!(
                out,
                "  <text x=\"24\" y=\"54\" fill=\"#666666\" font-family=\"Roboto, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif\" font-size=\"12\">{sub}</text>"
            );
        }
    }
    let _ = writeln!(
        out,
        "  <text x=\"{}\" y=\"{}\" text-anchor=\"middle\" fill=\"#8a8a8a\" font-family=\"Roboto, -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif\" font-size=\"14\">Нет данных для графика</text>",
        width / 2,
        height / 2 + 6
    );
    out.push_str("</svg>\n");
    out
}

fn render_dynamics_svg_internal(
    phrase: &str,
    points: &[DynamicsPoint],
    summary: Option<&str>,
    standalone: bool,
) -> String {
    let width: u32 = if standalone { 780 } else { 860 };
    let height: u32 = if standalone { 360 } else { 310 };
    if points.is_empty() {
        return render_empty_dynamics_svg(phrase, summary, width, height, !standalone);
    }

    let monthly_only = points
        .iter()
        .all(|p| p.date.split('T').next().is_some_and(|d| d.ends_with("-01")));
    let labels: Vec<String> = points
        .iter()
        .map(|p| format_svg_axis_date(&p.date, monthly_only))
        .collect();
    let values: Vec<f32> = points.iter().map(|p| p.count as f32).collect();

    let mut series = Series::from(("Показы", values));
    if points.len() >= 2 {
        series.mark_points = vec![MarkPoint {
            category: MarkPointCategory::Max,
        }];
    }

    let mut chart = LineChart::new_with_theme(vec![series], labels, THEME_LIGHT);
    let margin = if standalone {
        ChartMargin {
            left: 16.0,
            top: 18.0,
            right: 28.0,
            bottom: 14.0,
        }
    } else {
        ChartMargin {
            left: 8.0,
            top: 22.0,
            right: 28.0,
            bottom: 8.0,
        }
    };
    let bg = if standalone {
        ChartColor::white()
    } else {
        ChartColor::transparent()
    };
    apply_resurf_chart_base(&mut chart.base, width as f32, height as f32, margin, bg);
    chart.series.label.formatter = "{t}".to_owned();
    chart.series.label.font.size = 11.0;
    chart.series.label.font.weight = Some("600".to_owned());
    chart.x_axis.boundary_gap = Some(false);
    chart.x_axis.label_overflow = AxisLabelOverflow::Thin;
    chart.x_axis.name_gap = 8.0;
    ensure_y_axis_resurf(&mut chart.y_axis_configs, Some("{t}"), 4);

    if standalone {
        chart.title.text = format!("Динамика спроса: «{phrase}»");
        chart.title.align = Align::Left;
        chart.title.font.size = 16.0;
        chart.title.font.color = "#171717".into();
        chart.title.font.weight = Some("600".to_owned());
        chart.title.height = 28.0;
        if let Some(sub) = summary.map(str::trim).filter(|s| !s.is_empty()) {
            chart.sub_title.text = sub.to_owned();
            chart.sub_title.align = Align::Left;
            chart.sub_title.font.size = 12.0;
            chart.sub_title.font.color = "#666666".into();
            chart.sub_title.height = 20.0;
        } else {
            chart.sub_title.text.clear();
            chart.sub_title.height = 0.0;
        }
    } else {
        chart.title.text.clear();
        chart.title.height = 0.0;
        chart.sub_title.text.clear();
        chart.sub_title.height = 0.0;
    }

    match chart.svg() {
        Ok(svg) => normalize_svg_viewbox(svg, width, height, !standalone),
        Err(_) => render_empty_dynamics_svg(phrase, summary, width, height, !standalone),
    }
}

/// Renders a standalone responsive `charts-rs` SVG line/area chart of demand dynamics.
#[must_use]
pub fn render_dynamics_svg(
    phrase: &str,
    points: &[DynamicsPoint],
    summary: Option<&str>,
) -> String {
    render_dynamics_svg_internal(phrase, points, summary, true)
}

/// Renders a borderless full-width `charts-rs` SVG dynamics chart for embedding in HTML cards.
#[must_use]
pub fn render_dynamics_svg_embedded(points: &[DynamicsPoint]) -> String {
    render_dynamics_svg_internal("", points, None, false)
}

/// Renders a minimal horizontal bar SVG chart (`charts-rs`) in site colors for top regions.
#[must_use]
pub fn render_horizontal_bars_svg(labels: &[String], values: &[f32]) -> String {
    if labels.is_empty() || values.is_empty() || labels.len() != values.len() {
        return String::new();
    }
    let count = labels.len();
    let width: u32 = 860;
    let height: u32 = (68 + count * 36).clamp(160, 440) as u32;

    let mut series = Series::from(("Показы", values.to_vec()));
    series.label_show = true;

    let mut chart = HorizontalBarChart::new_with_theme(vec![series], labels.to_vec(), THEME_LIGHT);
    apply_resurf_chart_base(
        &mut chart.base,
        width as f32,
        height as f32,
        ChartMargin {
            left: 10.0,
            top: 8.0,
            right: 64.0,
            bottom: 8.0,
        },
        ChartColor::transparent(),
    );
    chart.title.text.clear();
    chart.title.height = 0.0;
    chart.sub_title.text.clear();
    chart.sub_title.height = 0.0;
    chart.radius = Some(5.0);
    chart.series_label_position = Some(Position::Right);
    chart.series.label.formatter = "{t}".to_owned();
    chart.series.label.font.color = "#171717".into();
    chart.series.label.font.size = 11.5;
    chart.x_axis.hidden = true;
    chart.x_axis.height = 4.0;
    ensure_y_axis_resurf(&mut chart.y_axis_configs, None, 4);
    if let Some(y) = chart.y_axis_configs.get_mut(0) {
        y.font.color = "#171717".into();
        y.font.size = 12.0;
        y.name_align = Some(Align::Right);
    }

    chart
        .svg()
        .map(|s| normalize_svg_viewbox(s, width, height, true))
        .unwrap_or_default()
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
            let _ = write!(out, "{style}{footer}{style:#}");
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

    #[test]
    fn renders_standalone_dynamics_svg_across_edge_cases() {
        let empty_svg = render_dynamics_svg("<test & phrase>", &[], None);
        assert!(empty_svg.contains("<svg "));
        assert!(empty_svg.contains("&lt;test &amp; phrase&gt;"));
        assert!(empty_svg.contains("Нет данных для графика"));

        let single_svg = render_dynamics_svg(
            "\"тест\"",
            &[DynamicsPoint {
                date: "2026-05-01T00:00:00Z".into(),
                count: 500,
                share: 0.01,
            }],
            Some("Сводка <ok>"),
        );
        assert!(single_svg.contains("<svg "));
        assert!(single_svg.contains("2026-05"));
        assert!(single_svg.contains("Сводка"));

        let flat_svg = render_dynamics_svg(
            "ровный спрос",
            &[
                DynamicsPoint {
                    date: "2026-01-01T00:00:00Z".into(),
                    count: 200,
                    share: 0.01,
                },
                DynamicsPoint {
                    date: "2026-02-01T00:00:00Z".into(),
                    count: 200,
                    share: 0.01,
                },
            ],
            None,
        );
        assert!(flat_svg.contains("<path"));

        let multi: Vec<DynamicsPoint> = (1..=8)
            .map(|m| DynamicsPoint {
                date: format!("2026-{m:02}-15T00:00:00Z"),
                count: m * 100,
                share: 0.01,
            })
            .collect();
        let multi_svg = render_dynamics_svg("кофемашина", &multi, Some("Рост спроса"));
        assert!(multi_svg.contains("viewBox=\"0 0 780 360\""));
        assert!(multi_svg.contains("800"));
        assert!(multi_svg.contains("2026-01-15"));
        assert!(multi_svg.contains("2026-08-15"));

        let emb = render_dynamics_svg_embedded(&multi);
        assert!(emb.contains("style=\"width:100%;height:auto;display:block\""));
        assert!(!emb.contains("Динамика спроса:"));

        let empty_bars = render_horizontal_bars_svg(&[], &[]);
        assert_eq!(empty_bars, "");
        let mismatch_bars = render_horizontal_bars_svg(&["Москва".into()], &[]);
        assert_eq!(mismatch_bars, "");
        let bars = render_horizontal_bars_svg(
            &["Москва".into(), "Санкт-Петербург".into()],
            &[124_500.0, 54_200.0],
        );
        assert!(bars.contains("<svg "));
        assert!(bars.contains("Москва"));
        assert!(bars.contains("124 500"));
        assert!(bars.contains("<rect "));

        let high_peak: Vec<DynamicsPoint> = (1..=4)
            .map(|m| DynamicsPoint {
                date: format!("2026-{m:02}-01T00:00:00Z"),
                count: m * 150_000,
                share: 0.01,
            })
            .collect();
        let high_svg = render_dynamics_svg("тест", &high_peak, None);
        assert!(high_svg.contains("600 000"));
        assert!(high_svg.contains("fill=\"#FFF\""));
        assert_eq!(
            localize_svg_numeric_text_nodes("<text>1,200"),
            "<text>1,200"
        );
        assert_eq!(localize_svg_numeric_text_nodes("<text"), "<text");
    }
}
