//! CLI output formatters: JSON, pretty JSON, JSONL, CSV, TSV, aligned table, and Markdown.

use std::fmt::Write as _;

use clap::ValueEnum;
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
    /// Aligned plain-text table.
    Table,
    /// GitHub-flavored Markdown table/report.
    Markdown,
}

/// Tabular projection used by `csv`, `tsv`, `table`, and `markdown` renderers.
#[derive(Debug, Clone)]
pub struct TableData {
    /// Column headers.
    pub headers: Vec<String>,
    /// Data rows matching `headers.len()`.
    pub rows: Vec<Vec<String>>,
    /// Individual serializable items for `jsonl` output.
    pub jsonl_items: Vec<serde_json::Value>,
    /// Optional rich Markdown override (used by `report`).
    pub markdown_override: Option<String>,
}

/// Formats `payload` according to `format`, falling back cleanly when `table` is absent.
pub fn format_output<T: Serialize>(
    format: OutputFormat,
    payload: &T,
    table: Option<&TableData>,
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
        OutputFormat::Table => render_aligned_table(table, payload),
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

fn render_aligned_table<T: Serialize>(
    table: Option<&TableData>,
    fallback: &T,
) -> Result<String, WordstatError> {
    let Some(t) = table else {
        return serde_json::to_string_pretty(fallback)
            .map_err(|e| WordstatError::Transport(format!("Ошибка сериализации: {e}")));
    };
    if t.headers.is_empty() {
        return Ok(String::new());
    }
    let mut widths: Vec<usize> = t.headers.iter().map(|h| h.chars().count()).collect();
    for row in &t.rows {
        for (i, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(cell.chars().count());
            }
        }
    }

    let mut out = String::new();
    write_padded_row(&mut out, &t.headers, &widths);
    let sep: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    write_padded_row(&mut out, &sep, &widths);
    for row in &t.rows {
        write_padded_row(&mut out, row, &widths);
    }
    Ok(out.trim_end_matches('\n').to_owned())
}

fn write_padded_row(out: &mut String, cells: &[String], widths: &[usize]) {
    for (i, width) in widths.iter().enumerate() {
        if i > 0 {
            out.push_str("  ");
        }
        let val = cells.get(i).map_or("", String::as_str);
        let len = val.chars().count();
        out.push_str(val);
        if i + 1 < widths.len() && len < *width {
            for _ in 0..(*width - len) {
                out.push(' ');
            }
        }
    }
    out.push('\n');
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
    fn formats_json_jsonl_csv_tsv_table_and_markdown() {
        let payload = json!({"ok": true, "rows": 2});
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
        let tbl_out = format_output(OutputFormat::Table, &payload, Some(&table)).expect("tbl");
        assert!(tbl_out.contains("phrase"));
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

        let empty_tbl = TableData {
            headers: vec![],
            rows: vec![],
            jsonl_items: vec![],
            markdown_override: None,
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
        };
        assert_eq!(
            format_output(OutputFormat::Markdown, &payload, Some(&custom_md)).expect("cmd"),
            "# Custom"
        );
    }
}
