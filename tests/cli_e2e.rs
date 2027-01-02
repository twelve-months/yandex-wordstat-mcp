// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! End-to-end tests spawning the compiled `wordstat` CLI binary via `assert_cmd`.

use std::io::Write;

use assert_cmd::Command;
use serde_json::{Value, json};
use tempfile::{NamedTempFile, TempDir};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn wordstat_cmd(base_url: &str, db_path: &str) -> Command {
    let mut cmd = assert_cmd::cargo::cargo_bin_cmd!("wordstat");
    cmd.env("WORDSTAT_API_KEY", "cli-test-key")
        .env("WORDSTAT_FOLDER_ID", "fld-cli")
        .env("WORDSTAT_API_BASE", base_url)
        .env("WORDSTAT_DB_PATH", db_path);
    cmd
}

#[tokio::test]
async fn cli_subcommands_formats_persistence_and_exit_codes() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/getRegionsTree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "regions": [{
                "id": "225",
                "label": "Россия",
                "children": [{ "id": "213", "label": "Москва", "children": [] }]
            }]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "totalCount": "400",
            "results": [
                { "phrase": "купить кофе", "count": "250" },
                { "phrase": "кофе бесплатно", "count": "50" }
            ],
            "associations": [
                { "phrase": "турка для кофе", "count": "80" }
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/dynamics"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [
                { "date": "2026-01-01T00:00:00Z", "count": "100", "share": 0.01 },
                { "date": "2026-02-01T00:00:00Z", "count": "150", "share": 0.015 }
            ]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/regions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [{ "region": "213", "count": "200", "share": 0.5, "affinityIndex": 140.0 }]
        })))
        .mount(&server)
        .await;

    let tmp = TempDir::new().expect("tmpdir");
    let db = tmp
        .path()
        .join("state.sqlite")
        .to_string_lossy()
        .into_owned();

    // 1. doctor --live
    let doc = wordstat_cmd(&server.uri(), &db)
        .args(["doctor", "--live"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let doc_json: Value = serde_json::from_slice(&doc).expect("doc json");
    assert_eq!(doc_json["live"]["regionsCount"], 2);

    // 2. region find
    let rf = wordstat_cmd(&server.uri(), &db)
        .args(["region", "find", "Москва", "--format", "table"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&rf).contains("213"));

    // 3. top CSV & JSON + stderr cost hint
    let top_csv_out = wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .clone();
    let top_csv = top_csv_out.stdout;
    assert!(String::from_utf8_lossy(&top_csv).contains("купить кофе,250,transactional"));
    let top_csv_err = String::from_utf8_lossy(&top_csv_out.stderr);
    assert!(top_csv_err.contains("[wordstat] стоимость: 0.02 ₽"));
    assert!(top_csv_err.contains("траты 1ч:"));

    // -q suppresses stderr cost hint; limits show spend/cap ratio
    let quiet_out = wordstat_cmd(&server.uri(), &db)
        .args(["-q", "top", "купить кофе"])
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(!String::from_utf8_lossy(&quiet_out.stderr).contains("[wordstat] стоимость:"));

    let limits_out = wordstat_cmd(&server.uri(), &db)
        .env("WORDSTAT_MAX_COST_RUB_PER_HOUR", "10")
        .env("WORDSTAT_MAX_COST_RUB_PER_DAY", "50")
        .args(["top", "купить кофе"])
        .assert()
        .success()
        .get_output()
        .clone();
    let limits_err = String::from_utf8_lossy(&limits_out.stderr);
    assert!(limits_err.contains("/10.00 ₽"));
    assert!(limits_err.contains("/50.00 ₽"));

    // 4. Second invocation hits persistent SQLite cache & keeps budget spent at 2 kop
    let top_cached = wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let cached_val: Value = serde_json::from_slice(&top_cached).expect("cached");
    assert_eq!(cached_val["billing"]["cached"], true);

    let budget_out = wordstat_cmd(&server.uri(), &db)
        .args(["budget"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let budget_val: Value = serde_json::from_slice(&budget_out).expect("budget");
    assert_eq!(budget_val["spentHourKopecks"], 2);

    // 5. Batch via --stdin
    let batch_out = wordstat_cmd(&server.uri(), &db)
        .args(["top", "--stdin", "--format", "jsonl"])
        .write_stdin("кофе\nчай\n")
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(String::from_utf8_lossy(&batch_out).lines().count(), 2);

    // 6. dynamics, regions, report markdown, cluster --from-file
    wordstat_cmd(&server.uri(), &db)
        .args([
            "dynamics",
            "кофе",
            "--from",
            "2026-01-01",
            "--to",
            "2026-02-28",
            "--format",
            "tsv",
        ])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "кофе", "--mode", "cities", "--device", "phone"])
        .assert()
        .success();

    let report_md = wordstat_cmd(&server.uri(), &db)
        .args(["report", "купить кофе", "--format", "markdown"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&report_md).contains("# Отчёт по спросу"));

    let mut json_file = NamedTempFile::new().expect("tmp json");
    writeln!(
        json_file,
        "{}",
        json!({ "phrase": "кофе", "results": [{ "phrase": "кофе зерно", "count": 100 }] })
    )
    .expect("write");
    wordstat_cmd(&server.uri(), &db)
        .args(["cluster", "--from-file"])
        .arg(json_file.path())
        .assert()
        .success();

    // 7. cache stats/prune/clear & operator build & raw
    wordstat_cmd(&server.uri(), &db)
        .args([
            "operator",
            "build",
            "работа из дома",
            "--target",
            "dynamics",
        ])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args([
            "raw",
            "v2/wordstat/topRequests",
            "--body",
            r#"{"phrase":"чай","numPhrases":1}"#,
        ])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["cache", "stats"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["cache", "prune"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["cache", "clear"])
        .assert()
        .success();

    // 8. Spawned `wordstat mcp` stdio test
    let mcp_out = wordstat_cmd(&server.uri(), &db)
        .args(["mcp"])
        .write_stdin(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\n\
             {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
        )
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(String::from_utf8_lossy(&mcp_out).lines().count(), 2);

    // 9. Exit codes: missing creds -> 3, budget exceeded -> 4
    let mut missing_cmd = assert_cmd::cargo::cargo_bin_cmd!("wordstat");
    missing_cmd
        .env_remove("WORDSTAT_API_KEY")
        .env_remove("YC_SEARCH_API_KEY")
        .env_remove("YANDEX_WORDSTAT_API_KEY")
        .env_remove("YANDEX_SEARCH_API_KEY")
        .env_remove("WORDSTAT_IAM_TOKEN")
        .env_remove("YC_IAM_TOKEN")
        .env_remove("YANDEX_IAM_TOKEN")
        .env("WORDSTAT_DB_PATH", &db)
        .args(["top", "тест"])
        .assert()
        .code(3);

    wordstat_cmd(&server.uri(), &db)
        .env("WORDSTAT_MAX_COST_RUB_PER_HOUR", "0.01")
        .env("WORDSTAT_MAX_COST_RUB_PER_DAY", "0.05")
        .args(["top", "дорого"])
        .assert()
        .code(4);

    // 10. Additional CLI subcommands & formats
    wordstat_cmd(&server.uri(), &db)
        .args(["region", "tree", "--depth", "2"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["region", "children", "225", "--depth", "1"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["region", "refresh"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "--raw", "--format", "pretty"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["dynamics", "кофе", "--raw", "--format", "markdown"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "кофе", "--raw", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["cluster", "купить кофе", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args([
            "report",
            "купить кофе",
            "--no-dynamics",
            "--no-regions",
            "--format",
            "table",
        ])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["budget", "--all-folders", "--format", "table"])
        .assert()
        .success();
    let doc_tbl = wordstat_cmd(&server.uri(), &db)
        .args(["doctor", "--live", "--format", "table", "--color", "never"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let doc_tbl_str = String::from_utf8_lossy(&doc_tbl);
    assert!(doc_tbl_str.contains('╭'));
    assert!(!doc_tbl_str.contains("\x1b["));

    let top_color_out = wordstat_cmd(&server.uri(), &db)
        .args([
            "top",
            "купить кофе",
            "--format",
            "table",
            "--color",
            "always",
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    assert!(String::from_utf8_lossy(&top_color_out.stdout).contains("\x1b["));
    assert!(String::from_utf8_lossy(&top_color_out.stdout).contains('╭'));
    assert!(String::from_utf8_lossy(&top_color_out.stderr).contains("\x1b["));

    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "--raw", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args([
            "dynamics",
            "кофе",
            "--from",
            "2026-01-01",
            "--to",
            "2026-02-28",
            "--format",
            "table",
        ])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "кофе", "--mode", "cities", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["cache", "stats", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["region", "find", "Мос", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args([
            "operator",
            "build",
            "работа из дома",
            "--exact",
            "--order",
            "--alt",
            "москва",
            "--fix",
            "дома",
            "--stop",
            "из",
            "--exclude",
            "бесплатно",
        ])
        .assert()
        .success();

    let mut batch_file = NamedTempFile::new().expect("batch txt");
    writeln!(batch_file, "купить кофе\nчай\n").expect("write");
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "--file"])
        .arg(batch_file.path())
        .args(["--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args([
            "dynamics",
            "кофе",
            "\"ошибка\"",
            "--from",
            "2026-01-01",
            "--to",
            "2026-01-31",
            "--format",
            "table",
        ])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "кофе", "", "--format", "table"])
        .assert()
        .success();

    // Multi-phrase batch across top & regions (with one invalid phrase)
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", &"а".repeat(401), "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "кофе", "чай", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "кофе", &"б".repeat(401), "--format", "table"])
        .assert()
        .success();

    // Region validation errors (empty query, unknown child ID)
    wordstat_cmd(&server.uri(), &db)
        .args(["region", "find", "   "])
        .assert()
        .code(2);
    wordstat_cmd(&server.uri(), &db)
        .args(["region", "children", "999999"])
        .assert()
        .code(2);

    // Error exit code 2 on malformed raw body
    wordstat_cmd(&server.uri(), &db)
        .args([
            "raw",
            "v2/wordstat/topRequests",
            "--body",
            "{bad",
            "--format",
            "table",
        ])
        .assert()
        .code(2);

    // 11. New visual charts, exact tiers, device split, compare, export + BOM, dry-run, bilingual help
    let dyn_tbl = wordstat_cmd(&server.uri(), &db)
        .args([
            "dynamics",
            "кофе",
            "--from",
            "2026-01-01",
            "--to",
            "2026-02-28",
            "--format",
            "table",
            "--color",
            "never",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let dyn_tbl_s = String::from_utf8_lossy(&dyn_tbl);
    assert!(dyn_tbl_str_has_chart(&dyn_tbl_s));

    let rep_full_tbl = wordstat_cmd(&server.uri(), &db)
        .args([
            "report",
            "купить кофе",
            "--exact-check",
            "--devices-split",
            "--format",
            "table",
            "--color",
            "never",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let rep_full_s = String::from_utf8_lossy(&rep_full_tbl);
    assert!(rep_full_s.contains("Точная частотность"));
    assert!(rep_full_s.contains("Смартфоны / Десктоп"));
    assert!(dyn_tbl_str_has_chart(&rep_full_s));

    let rep_full_md = wordstat_cmd(&server.uri(), &db)
        .args([
            "report",
            "купить кофе",
            "--exact-check",
            "--devices-split",
            "--format",
            "markdown",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let rep_md_s = String::from_utf8_lossy(&rep_full_md);
    assert!(rep_md_s.contains("```mermaid"));
    assert!(rep_md_s.contains("xychart-beta"));
    assert!(rep_md_s.contains("Смежный спрос и точки допродажи"));

    let cmp_tbl = wordstat_cmd(&server.uri(), &db)
        .args([
            "compare",
            "купить кофе",
            "чай",
            "--with-dynamics",
            "--with-exact",
            "--format",
            "table",
            "--color",
            "never",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&cmp_tbl).contains("Сравнение спроса"));

    let cmp_md = wordstat_cmd(&server.uri(), &db)
        .args(["compare", "купить кофе", "чай", "--format", "markdown"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let cmp_md_s = String::from_utf8_lossy(&cmp_md);
    assert!(cmp_md_s.contains("Share of Search"));
    assert!(cmp_md_s.contains("xychart-beta"));

    wordstat_cmd(&server.uri(), &db)
        .args(["compare", "одна фраза"])
        .assert()
        .code(2);

    wordstat_cmd(&server.uri(), &db)
        .args([
            "exact",
            "купить кофе",
            "--format",
            "table",
            "--color",
            "never",
        ])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args([
            "devices",
            "купить кофе",
            "--format",
            "table",
            "--color",
            "never",
        ])
        .assert()
        .success();

    let dry_out = wordstat_cmd(&server.uri(), &db)
        .args(["--dry-run", "top", "уникальная некешированная фраза"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let dry_json: Value = serde_json::from_slice(&dry_out).expect("dry json");
    assert_eq!(dry_json["totalRequests"], 1);
    assert_eq!(dry_json["apiCalls"], 1);
    assert_eq!(dry_json["cacheHits"], 0);

    for dry_args in [
        vec![
            "--dry-run",
            "dynamics",
            "кофе",
            "--from",
            "2026-01-01",
            "--to",
            "2026-02-28",
        ],
        vec!["--dry-run", "regions", "кофе"],
        vec![
            "--dry-run",
            "compare",
            "кофе",
            "чай",
            "--with-dynamics",
            "--with-exact",
        ],
        vec!["--dry-run", "exact", "купить кофе"],
        vec!["--dry-run", "devices", "купить кофе"],
        vec!["--dry-run", "export", "купить кофе"],
        vec![
            "--dry-run",
            "report",
            "купить кофе",
            "--exact-check",
            "--devices-split",
            "--format",
            "table",
        ],
        vec![
            "--dry-run",
            "report",
            "!купить кофе",
            "--exact-check",
            "--no-dynamics",
            "--no-regions",
        ],
    ] {
        wordstat_cmd(&server.uri(), &db)
            .args(&dry_args)
            .assert()
            .success();
    }

    wordstat_cmd(&server.uri(), &db)
        .args(["--dry-run", "export", "--from-file"])
        .arg(json_file.path())
        .assert()
        .success();

    let dry_warn_hour = wordstat_cmd(&server.uri(), &db)
        .env("WORDSTAT_MAX_COST_RUB_PER_HOUR", "0.01")
        .env("WORDSTAT_MAX_COST_RUB_PER_DAY", "50")
        .args([
            "--dry-run",
            "compare",
            "уникальный бренд один",
            "уникальный бренд два",
            "--format",
            "table",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&dry_warn_hour).contains("часовой лимит"));

    let dry_warn_day = wordstat_cmd(&server.uri(), &db)
        .env("WORDSTAT_MAX_COST_RUB_PER_HOUR", "0.01")
        .env("WORDSTAT_MAX_COST_RUB_PER_DAY", "0.01")
        .args([
            "--dry-run",
            "compare",
            "уникальный бренд один",
            "уникальный бренд два",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let dry_warn_json: Value = serde_json::from_slice(&dry_warn_day).expect("dry warn day");
    assert_eq!(dry_warn_json["withinBudget"], false);
    assert!(dry_warn_json["budgetWarning"].is_string());

    let bom_csv = wordstat_cmd(&server.uri(), &db)
        .args(["--bom", "top", "купить кофе", "--format", "csv"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(bom_csv.starts_with(b"\xEF\xBB\xBF"));

    let out_csv = tmp.path().join("exports").join("direct.csv");
    let out_minus = tmp.path().join("exports").join("minus.txt");
    wordstat_cmd(&server.uri(), &db)
        .args(["export", "купить кофе", "--out"])
        .arg(&out_csv)
        .arg("--minus-out")
        .arg(&out_minus)
        .args(["--format", "table", "--color", "never"])
        .assert()
        .success();
    let exported_bytes = std::fs::read(&out_csv).expect("read csv");
    assert!(exported_bytes.starts_with(b"\xEF\xBB\xBF"));
    let exported_minus = std::fs::read_to_string(&out_minus).expect("read minus");
    assert!(exported_minus.contains("-бесплатно"));

    wordstat_cmd(&server.uri(), &db)
        .args(["export", "--from-file"])
        .arg(json_file.path())
        .args(["--bom", "--format", "csv"])
        .assert()
        .success();

    // 12. Bilingual --help via binary process
    let help_ru = assert_cmd::cargo::cargo_bin_cmd!("wordstat")
        .args(["--help"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&help_ru).contains("Быстрый нативный CLI"));

    let help_en = assert_cmd::cargo::cargo_bin_cmd!("wordstat")
        .args(["--lang", "en", "--help"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&help_en).contains("Fast native CLI and MCP server"));

    let help_en_eq = assert_cmd::cargo::cargo_bin_cmd!("wordstat")
        .args(["--lang=en", "--help"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&help_en_eq).contains("Fast native CLI and MCP server"));

    let help_en_env = assert_cmd::cargo::cargo_bin_cmd!("wordstat")
        .env("WORDSTAT_LANG", "en")
        .args(["--help"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert!(String::from_utf8_lossy(&help_en_env).contains("Fast native CLI and MCP server"));

    // 13. --region by name, --by-region compare, --timeout-ms, diff top/regions, and --http guard
    wordstat_cmd(&server.uri(), &db)
        .args([
            "--timeout-ms",
            "5000",
            "top",
            "купить кофе",
            "--region",
            "Москва",
        ])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args(["--timeout-ms", "10", "top", "купить кофе"])
        .assert()
        .code(2);

    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "--region", "НесуществующийГород999"])
        .assert()
        .code(2);

    wordstat_cmd(&server.uri(), &db)
        .args([
            "compare",
            "купить кофе",
            "--by-region",
            "Москва",
            "--by-region",
            "225",
            "--with-dynamics",
            "--with-exact",
            "--format",
            "table",
        ])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args([
            "--dry-run",
            "compare",
            "купить кофе",
            "--by-region",
            "213",
            "--by-region",
            "225",
            "--with-dynamics",
            "--with-exact",
        ])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args(["--dry-run", "diff", "снимки тест", "--refresh"])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args(["top", "снимки тест"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["diff", "снимки тест"])
        .assert()
        .code(2);
    wordstat_cmd(&server.uri(), &db)
        .args(["diff", "снимки тест", "--refresh", "--format", "table"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["diff", "снимки тест", "--format", "json"])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "снимки регион"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args([
            "diff",
            "снимки регион",
            "--mode",
            "regions",
            "--refresh",
            "--format",
            "table",
        ])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args([
            "--dry-run",
            "diff",
            "снимки регион",
            "--mode",
            "regions",
            "--refresh",
        ])
        .assert()
        .success();

    wordstat_cmd(&server.uri(), &db)
        .args([
            "compare",
            "а",
            "б",
            "--by-region",
            "213",
            "--by-region",
            "225",
        ])
        .assert()
        .code(2);

    wordstat_cmd(&server.uri(), &db)
        .args(["compare", "а", "--by-region", "213"])
        .assert()
        .code(2);

    wordstat_cmd(&server.uri(), &db)
        .args(["diff", "тест", "--mode", "unknown"])
        .assert()
        .code(2);

    // Rich 2-snapshot diff across two differing upstream payloads sharing one SQLite DB
    let diff_db = tmp
        .path()
        .join("diff_state.sqlite")
        .to_string_lossy()
        .into_owned();
    let srv_a = MockServer::start().await;
    let srv_b = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "totalCount": "500",
            "results": [
                { "phrase": "рост фраза", "count": "100" },
                { "phrase": "спад фраза", "count": "200" },
                { "phrase": "выбывшая фраза", "count": "90" }
            ],
            "associations": []
        })))
        .mount(&srv_a)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/regions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [
                { "region": "213", "count": "200", "share": 0.4, "affinityIndex": 110.0 },
                { "region": "2", "count": "150", "share": 0.3, "affinityIndex": 120.0 }
            ]
        })))
        .mount(&srv_a)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "totalCount": "700",
            "results": [
                { "phrase": "рост фраза", "count": "220" },
                { "phrase": "спад фраза", "count": "120" },
                { "phrase": "новая фраза", "count": "180" }
            ],
            "associations": []
        })))
        .mount(&srv_b)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/regions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [
                { "region": "213", "count": "320", "share": 0.5, "affinityIndex": 135.0 },
                { "region": "2", "count": "100", "share": 0.2, "affinityIndex": 95.0 }
            ]
        })))
        .mount(&srv_b)
        .await;

    wordstat_cmd(&srv_a.uri(), &diff_db)
        .args(["top", "сравнение снимков"])
        .assert()
        .success();
    wordstat_cmd(&srv_b.uri(), &diff_db)
        .args(["--no-cache", "top", "сравнение снимков"])
        .assert()
        .success();
    let rich_top_diff = wordstat_cmd(&srv_b.uri(), &diff_db)
        .args([
            "diff",
            "сравнение снимков",
            "--format",
            "table",
            "--color",
            "never",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let rich_top_s = String::from_utf8_lossy(&rich_top_diff);
    assert!(rich_top_s.contains("рост фраза"));
    assert!(rich_top_s.contains("новая фраза"));
    assert!(rich_top_s.contains("выбывшая фраза"));

    wordstat_cmd(&srv_a.uri(), &diff_db)
        .args(["regions", "сравнение регионов"])
        .assert()
        .success();
    wordstat_cmd(&srv_b.uri(), &diff_db)
        .args(["--no-cache", "regions", "сравнение регионов"])
        .assert()
        .success();
    let rich_reg_diff = wordstat_cmd(&srv_b.uri(), &diff_db)
        .args([
            "diff",
            "сравнение регионов",
            "--mode",
            "regions",
            "--format",
            "table",
            "--color",
            "never",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let rich_reg_s = String::from_utf8_lossy(&rich_reg_diff);
    assert!(rich_reg_s.contains("рост"));
    assert!(rich_reg_s.contains("спад"));

    wordstat_cmd(&server.uri(), &db)
        .args(["mcp", "--http", "--host", "0.0.0.0"])
        .assert()
        .code(2);

    // 14. --svg, --html, universal -o/--output, and --from-json metadata passthrough
    let trend_svg = tmp.path().join("charts").join("trend.svg");
    let dyn_out = tmp.path().join("charts").join("dyn.json");
    wordstat_cmd(&server.uri(), &db)
        .args([
            "dynamics",
            "кофе",
            "--from",
            "2026-01-01",
            "--to",
            "2026-02-28",
            "--svg",
        ])
        .arg(&trend_svg)
        .arg("-o")
        .arg(&dyn_out)
        .assert()
        .success();
    let svg_text = std::fs::read_to_string(&trend_svg).expect("read svg");
    assert!(svg_text.contains("<svg "));
    assert!(svg_text.contains("<path "));
    let dyn_out_json: Value =
        serde_json::from_slice(&std::fs::read(&dyn_out).expect("dyn json")).expect("parse dyn");
    assert!(dyn_out_json["analysis"]["structuredVerdict"]["label"].is_string());
    assert!(dyn_out_json["analysis"]["momChangePct"].is_number());
    assert!(dyn_out_json["billing"]["fetchedAt"].is_string());
    assert!(dyn_out_json["svgPath"].is_string());

    let rep_svg = tmp.path().join("rep").join("rep.svg");
    let rep_html = tmp.path().join("rep").join("rep.html");
    let rep_md = tmp.path().join("rep").join("rep.md");
    wordstat_cmd(&server.uri(), &db)
        .args(["report", "купить кофе", "--format", "markdown", "--svg"])
        .arg(&rep_svg)
        .arg("--html")
        .arg(&rep_html)
        .arg("-o")
        .arg(&rep_md)
        .assert()
        .success();
    assert!(
        std::fs::read_to_string(&rep_svg)
            .expect("rep svg")
            .contains("<svg ")
    );
    let rep_html_s = std::fs::read_to_string(&rep_html).expect("rep html");
    assert!(rep_html_s.contains("<!DOCTYPE html>"));
    assert!(rep_html_s.contains("Вердикт и что делать"));
    assert!(rep_html_s.contains("Словарь метрик"));
    assert!(rep_html_s.contains("<svg "));
    assert!(
        std::fs::read_to_string(&rep_md)
            .expect("rep md")
            .contains("# Отчёт по спросу")
    );

    let exact_strict = wordstat_cmd(&server.uri(), &db)
        .args(["exact", "купить кофе", "--strict-order"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let exact_strict_v: Value = serde_json::from_slice(&exact_strict).expect("exact strict");
    assert_eq!(
        exact_strict_v["tiers"]["strictOrderQuery"],
        "\"[!купить !кофе]\""
    );

    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "--dedupe-order"])
        .assert()
        .success();

    let batch_json_path = tmp.path().join("batch_meta.json");
    std::fs::write(
        &batch_json_path,
        serde_json::to_string(&json!({
            "items": [
                { "phrase": "купить кофе", "source": "crm", "id": 7 },
                "чай"
            ]
        }))
        .expect("ser batch"),
    )
    .expect("write batch json");

    let top_meta_out = wordstat_cmd(&server.uri(), &db)
        .args(["top", "--from-json"])
        .arg(&batch_json_path)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let top_meta_val: Value = serde_json::from_slice(&top_meta_out).expect("top meta json");
    assert_eq!(top_meta_val["items"][0]["input"]["source"], "crm");
    assert_eq!(top_meta_val["items"][0]["input"]["id"], 7);
    assert_eq!(top_meta_val["items"][1]["input"], "чай");

    wordstat_cmd(&server.uri(), &db)
        .args(["dynamics", "--from-json"])
        .arg(&batch_json_path)
        .args(["--from", "2026-01-01", "--to", "2026-02-28"])
        .assert()
        .success();

    let reg_meta_out = wordstat_cmd(&server.uri(), &db)
        .args(["regions", "--from-json"])
        .arg(&batch_json_path)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let reg_meta_val: Value = serde_json::from_slice(&reg_meta_out).expect("reg meta json");
    assert_eq!(reg_meta_val["items"][0]["input"]["source"], "crm");

    // Validation & I/O error paths for --from-json and -o
    let bad_json_file = tmp.path().join("bad_batch.json");
    std::fs::write(&bad_json_file, r#"{"items":[{}]}"#).expect("write bad batch");
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "--from-json"])
        .arg(&bad_json_file)
        .assert()
        .code(2);

    let malformed_json_file = tmp.path().join("malformed.json");
    std::fs::write(&malformed_json_file, "{not-json").expect("write malformed");
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "--from-json"])
        .arg(&malformed_json_file)
        .assert()
        .code(2);

    let invalid_root_json = tmp.path().join("bad_root.json");
    std::fs::write(&invalid_root_json, "123").expect("write bad root");
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "--from-json"])
        .arg(&invalid_root_json)
        .assert()
        .code(2);

    // Auto directory naming for -o (never overwrites existing artifacts) + --within-region alias
    let auto_dir = tmp.path().join("auto_out");
    std::fs::create_dir_all(&auto_dir).expect("mkdir auto_out");
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "-o"])
        .arg(&auto_dir)
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "-o"])
        .arg(&auto_dir)
        .assert()
        .success();
    let mut created_files: Vec<String> = std::fs::read_dir(&auto_dir)
        .expect("read auto_out")
        .filter_map(|e| e.ok().and_then(|d| d.file_name().into_string().ok()))
        .collect();
    created_files.sort();
    assert_eq!(created_files.len(), 2);
    assert!(
        created_files
            .iter()
            .any(|n| n.ends_with("_kupit-kofe_all_top-2.json"))
    );

    wordstat_cmd(&server.uri(), &db)
        .args(["regions", "купить кофе", "--within-region", "Россия"])
        .assert()
        .success();

    // Parent path is a regular file -> write failure
    wordstat_cmd(&server.uri(), &db)
        .args(["top", "купить кофе", "-o"])
        .arg(bad_json_file.join("nested.json"))
        .assert()
        .failure();
}

fn dyn_tbl_str_has_chart(s: &str) -> bool {
    s.contains('╭') && (s.contains('┤') || s.contains('┼') || s.contains('╰'))
}
