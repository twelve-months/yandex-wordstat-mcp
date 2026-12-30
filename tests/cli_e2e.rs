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
            "associations": []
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
        .args(["budget", "--all-folders"])
        .assert()
        .success();
    wordstat_cmd(&server.uri(), &db)
        .args(["doctor"])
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
}
