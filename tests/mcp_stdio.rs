// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! End-to-end JSON-RPC 2.0 integration tests across all 13 MCP tools, 5 prompts, and 2 resources.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use yandex_wordstat_mcp::client::WordstatClient;
use yandex_wordstat_mcp::config::Config;
use yandex_wordstat_mcp::mcp::server::McpServer;
use yandex_wordstat_mcp::rate_limit::{SlidingWindowLimiter, SystemClock};
use yandex_wordstat_mcp::store::StateStore;

fn configured_server(base_url: &str) -> McpServer {
    let env = HashMap::from([
        ("WORDSTAT_API_KEY".into(), "k-mcp".into()),
        ("WORDSTAT_FOLDER_ID".into(), "fld-mcp".into()),
        ("WORDSTAT_API_BASE".into(), base_url.to_owned()),
    ]);
    let cfg = Config::from_env_map(&env).expect("cfg");
    let clock = Arc::new(SystemClock);
    let store = Arc::new(StateStore::open_in_memory(clock.clone()).expect("mem"));
    let limiter = Arc::new(SlidingWindowLimiter::new(10, 100, clock.clone()));
    let client = Arc::new(WordstatClient::with_parts(cfg, store, limiter, clock).expect("cli"));
    McpServer::new(client)
}

async fn send(srv: &mut McpServer, req: Value) -> Value {
    let line = serde_json::to_string(&req).expect("ser");
    let reply = Box::pin(srv.handle_line(&line)).await.expect("reply");
    serde_json::from_str(&reply).expect("de")
}

async fn mount_wordstat_mocks(mock: &MockServer) {
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/getRegionsTree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "regions": [{
                "id": "225",
                "label": "Россия",
                "children": [
                    { "id": "213", "label": "Москва", "children": [] },
                    { "id": "20728", "label": "Королёв", "children": [] }
                ]
            }]
        })))
        .mount(mock)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "totalCount": "2500",
            "results": [
                { "phrase": "ремонт кофемашин москва", "count": "900" },
                { "phrase": "ремонт кофемашин своими руками", "count": "300" }
            ],
            "associations": [
                { "phrase": "чистка кофемашины", "count": "150" }
            ]
        })))
        .mount(mock)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/dynamics"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [
                { "date": "2025-01-01T00:00:00Z", "count": "200", "share": 0.01 },
                { "date": "2026-01-01T00:00:00Z", "count": "400", "share": 0.02 }
            ]
        })))
        .mount(mock)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/regions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [
                { "region": "213", "count": "800", "share": 0.4, "affinityIndex": 150.0 },
                { "region": "20728", "count": "90", "share": 0.2, "affinityIndex": 195.0 }
            ]
        })))
        .mount(mock)
        .await;
}

#[tokio::test]
async fn full_mcp_session_covers_all_tools_prompts_resources_and_errors() {
    let mock = MockServer::start().await;
    Box::pin(mount_wordstat_mocks(&mock)).await;
    let mut srv = configured_server(&mock.uri());

    Box::pin(check_handshake_and_core_tools(&mut srv)).await;
    Box::pin(check_analytics_compare_diff_and_status(&mut srv)).await;
    Box::pin(check_batch_errors_and_degraded(&mut srv)).await;
}

async fn check_handshake_and_core_tools(srv: &mut McpServer) {
    // 1. Handshake
    let init = send(
        srv,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
    )
    .await;
    assert_eq!(init["result"]["serverInfo"]["name"], "yandex-wordstat-mcp");
    assert!(
        Box::pin(srv.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#))
            .await
            .is_none()
    );

    // 2. Prompts & Resources
    let plist = send(srv, json!({"jsonrpc":"2.0","id":2,"method":"prompts/list"})).await;
    assert_eq!(plist["result"]["prompts"].as_array().expect("p").len(), 5);
    let pget_cmp = send(
        srv,
        json!({"jsonrpc":"2.0","id":301,"method":"prompts/get","params":{"name":"competitor_compare","arguments":{"phrases":"кофемашина, турка","region":"Москва"}}}),
    )
    .await;
    assert!(
        pget_cmp["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("txt")
            .contains("кофемашина, турка")
    );
    let pget = send(
        srv,
        json!({"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"consult_demand","arguments":{"phrase":"кофемашина"}}}),
    )
    .await;
    assert!(
        pget["result"]["messages"][0]["content"]["text"]
            .as_str()
            .expect("txt")
            .contains("кофемашина")
    );

    let rlist = send(
        srv,
        json!({"jsonrpc":"2.0","id":4,"method":"resources/list"}),
    )
    .await;
    assert_eq!(rlist["result"]["resources"].as_array().expect("r").len(), 2);
    let rread = send(
        srv,
        json!({"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"wordstat://guide/operators"}}),
    )
    .await;
    assert!(
        rread["result"]["contents"][0]["text"]
            .as_str()
            .expect("op")
            .contains("dynamics")
    );

    // 3. Tools list
    let tlist = send(srv, json!({"jsonrpc":"2.0","id":6,"method":"tools/list"})).await;
    assert_eq!(tlist["result"]["tools"].as_array().expect("t").len(), 13);

    // 4. Core tools
    let find_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"find_region","arguments":{"query":"королев"}}}),
    )
    .await;
    assert_eq!(
        find_r["result"]["structuredContent"]["matches"][0]["id"],
        "20728"
    );

    let tree_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"region_tree","arguments":{"regionId":225,"depth":2}}}),
    )
    .await;
    assert_eq!(
        tree_r["result"]["structuredContent"]["children"]
            .as_array()
            .expect("ch")
            .len(),
        2
    );

    let top_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrase":"ремонт кофемашин","regionIds":[213],"devices":["phone"]}}}),
    )
    .await;
    assert_eq!(top_r["result"]["structuredContent"]["ok"], true);
    assert_eq!(top_r["result"]["structuredContent"]["schemaVersion"], 1);
    assert_eq!(
        top_r["result"]["structuredContent"]["analysis"]["addressableDemand"],
        900
    );
    assert!(
        top_r["result"]["structuredContent"]["budget"]["spentHourRub"]
            .as_f64()
            .is_some()
    );
    assert!(
        top_r["result"]["structuredContent"]["budget"]["spentDayRub"]
            .as_f64()
            .is_some()
    );

    let top_batch = send(
        srv,
        json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrases":["ремонт кофемашин",""],"analyze":false,"includeAssociations":false}}}),
    )
    .await;
    assert_eq!(top_batch["result"]["structuredContent"]["total"], 2);
    assert!(
        top_batch["result"]["structuredContent"]["billing"]["costKopecks"]
            .as_i64()
            .is_some()
    );
    assert!(
        top_batch["result"]["structuredContent"]["billing"]["apiCalls"]
            .as_u64()
            .is_some()
    );
    assert!(
        top_batch["result"]["structuredContent"]["budget"]["spentHourRub"]
            .as_f64()
            .is_some()
    );

    let top_batch_analyzed = send(
        srv,
        json!({"jsonrpc":"2.0","id":101,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrases":["ремонт кофемашин","ремонт кофемашин"],"analyze":true,"includeAssociations":false}}}),
    )
    .await;
    assert_eq!(
        top_batch_analyzed["result"]["structuredContent"]["total"],
        2
    );

    let top_raw_single = send(
        srv,
        json!({"jsonrpc":"2.0","id":102,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrase":"ремонт кофемашин","analyze":false,"includeAssociations":false}}}),
    )
    .await;
    assert_eq!(
        top_raw_single["result"]["structuredContent"]["associations"]
            .as_array()
            .expect("assoc")
            .len(),
        0
    );

    let dyn_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"dynamics","arguments":{"phrase":"ремонт кофемашин","period":"monthly","fromDate":"2025-01-01","toDate":"2026-01-31"}}}),
    )
    .await;
    assert_eq!(dyn_r["result"]["structuredContent"]["ok"], true);
    assert_eq!(dyn_r["result"]["structuredContent"]["schemaVersion"], 1);
    assert_eq!(
        dyn_r["result"]["structuredContent"]["analysis"]["pointsCount"],
        2
    );
    assert_eq!(
        dyn_r["result"]["structuredContent"]["analysis"]["structuredVerdict"]["label"],
        "rising"
    );
    assert_eq!(
        dyn_r["result"]["structuredContent"]["analysis"]["momChangePct"],
        100.0
    );

    let dyn_bad = send(
        srv,
        json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"dynamics","arguments":{"phrase":"\"ремонт кофемашин\""}}}),
    )
    .await;
    assert_eq!(dyn_bad["result"]["isError"], true);
    assert_eq!(dyn_bad["result"]["structuredContent"]["ok"], false);
    assert_eq!(dyn_bad["result"]["structuredContent"]["schemaVersion"], 1);
    assert_eq!(
        dyn_bad["result"]["structuredContent"]["error"]["code"],
        "validation_error"
    );

    let top_trimmed = send(
        srv,
        json!({"jsonrpc":"2.0","id":112,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrase":"ремонт кофемашин","returnLimit":1,"analyze":false}}}),
    )
    .await;
    assert_eq!(
        top_trimmed["result"]["structuredContent"]["returnedCount"],
        1
    );
    assert_eq!(
        top_trimmed["result"]["structuredContent"]["results"]
            .as_array()
            .expect("trimmed")
            .len(),
        1
    );

    let top_analyzed_trimmed = send(
        srv,
        json!({"jsonrpc":"2.0","id":1121,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrases":["ремонт кофемашин","кофе"],"returnLimit":1,"analyze":true}}}),
    )
    .await;
    assert_eq!(
        top_analyzed_trimmed["result"]["structuredContent"]["items"][0]["returnedCount"],
        1
    );

    let dyn_no_pts = send(
        srv,
        json!({"jsonrpc":"2.0","id":113,"method":"tools/call","params":{"name":"dynamics","arguments":{"phrase":"ремонт кофемашин","period":"monthly","fromDate":"2025-01-01","toDate":"2026-01-31","includePoints":false}}}),
    )
    .await;
    assert_eq!(dyn_no_pts["result"]["structuredContent"]["pointCount"], 2);
    assert_eq!(
        dyn_no_pts["result"]["structuredContent"]["pointsTruncated"],
        true
    );
    assert!(dyn_no_pts["result"]["structuredContent"]["points"].is_null());

    let reg_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"regions","arguments":{"phrase":"ремонт кофемашин","regionMode":"cities","devices":["desktop"]}}}),
    )
    .await;
    assert_eq!(
        reg_r["result"]["structuredContent"]["regions"][0]["regionName"],
        "Москва"
    );

    let reg_within = send(
        srv,
        json!({"jsonrpc":"2.0","id":131,"method":"tools/call","params":{"name":"regions","arguments":{"phrase":"ремонт кофемашин","regionMode":"cities","withinRegion":"Россия"}}}),
    )
    .await;
    assert_eq!(
        reg_within["result"]["structuredContent"]["withinRegion"]["id"],
        "225"
    );
    assert_eq!(
        reg_within["result"]["structuredContent"]["withinRegion"]["label"],
        "Россия"
    );
    assert_eq!(
        reg_within["result"]["structuredContent"]["regions"][0]["regionId"],
        "213"
    );

    let reg_within_id = send(
        srv,
        json!({"jsonrpc":"2.0","id":132,"method":"tools/call","params":{"name":"regions","arguments":{"phrases":["ремонт кофемашин","кофе"],"withinRegion":"225"}}}),
    )
    .await;
    assert_eq!(
        reg_within_id["result"]["structuredContent"]["withinRegion"]["id"],
        "225"
    );

    let reg_within_bad = send(
        srv,
        json!({"jsonrpc":"2.0","id":133,"method":"tools/call","params":{"name":"regions","arguments":{"phrase":"кофе","withinRegion":"АтлантидаНесуществующая"}}}),
    )
    .await;
    assert_eq!(reg_within_bad["result"]["isError"], true);
    let reg_within_empty = send(
        srv,
        json!({"jsonrpc":"2.0","id":134,"method":"tools/call","params":{"name":"regions","arguments":{"phrase":"кофе","withinRegion":"   "}}}),
    )
    .await;
    assert_eq!(reg_within_empty["result"]["isError"], true);

    let clus_offline = send(
        srv,
        json!({"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"cluster_phrases","arguments":{"basePhrase":"кофемашина","items":[{"phrase":"кофемашина москва","count":500},{"phrase":"кофемашина цена","count":300}]}}}),
    )
    .await;
    assert_eq!(
        clus_offline["result"]["structuredContent"]["billing"]["costKopecks"],
        0
    );
    assert_eq!(clus_offline["result"]["structuredContent"]["ok"], true);
    assert_eq!(
        clus_offline["result"]["structuredContent"]["clusters"]
            .as_array()
            .expect("cl")
            .len(),
        2
    );
    assert!(
        clus_offline["result"]["structuredContent"]["clusters"][0]["suggestedPageType"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
}

async fn check_analytics_compare_diff_and_status(srv: &mut McpServer) {
    let report_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"demand_report","arguments":{"phrase":"ремонт кофемашин","includeExact":true,"includeDevices":true}}}),
    )
    .await;
    let report_md = report_r["result"]["content"][0]["text"]
        .as_str()
        .expect("md");
    assert!(report_md.contains("# Отчёт по спросу"));
    assert!(report_md.contains("xychart-beta"));
    assert!(report_md.contains("Смежный спрос и точки допродажи"));
    assert!(report_r["result"]["structuredContent"]["clusters"].is_array());
    assert!(report_r["result"]["structuredContent"]["frequencyTiers"].is_object());
    assert!(report_r["result"]["structuredContent"]["deviceSplit"].is_object());

    // Operator phrase with includeExact=true verifies separate broad exact tier query
    let report_op = send(
        srv,
        json!({"jsonrpc":"2.0","id":150,"method":"tools/call","params":{"name":"demand_report","arguments":{"phrase":"\"ремонт кофемашин\"","includeExact":true,"includeDynamics":false,"includeRegions":false}}}),
    )
    .await;
    assert_eq!(
        report_op["result"]["structuredContent"]["frequencyTiers"]["broadQuery"],
        "ремонт кофемашин"
    );

    let cmp_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":151,"method":"tools/call","params":{"name":"compare_phrases","arguments":{"phrases":["кофемашина","турка"],"includeDynamics":true,"includeExact":true}}}),
    )
    .await;
    assert!(
        cmp_r["result"]["content"][0]["text"]
            .as_str()
            .expect("cmp md")
            .contains("Share of Search")
    );
    assert_eq!(
        cmp_r["result"]["structuredContent"]["items"]
            .as_array()
            .expect("cmp items")
            .len(),
        2
    );

    let cmp_regions_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":153,"method":"tools/call","params":{"name":"compare_phrases","arguments":{"phrase":"ремонт кофемашин","compareRegions":[213,2],"includeDynamics":true,"includeExact":true}}}),
    )
    .await;
    assert_eq!(
        cmp_regions_r["result"]["structuredContent"]["items"]
            .as_array()
            .expect("cmp reg items")
            .len(),
        2
    );

    let diff_insufficient = send(
        srv,
        json!({"jsonrpc":"2.0","id":154,"method":"tools/call","params":{"name":"demand_diff","arguments":{"phrase":"уникальная дифф фраза"}}}),
    )
    .await;
    assert_eq!(diff_insufficient["result"]["isError"], true);

    let _ = send(
        srv,
        json!({"jsonrpc":"2.0","id":155,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrase":"уникальная дифф фраза","numPhrases":50}}}),
    )
    .await;
    let diff_top_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":156,"method":"tools/call","params":{"name":"demand_diff","arguments":{"phrase":"уникальная дифф фраза","mode":"top","refresh":true,"numPhrases":50}}}),
    )
    .await;
    assert_eq!(diff_top_r["result"]["structuredContent"]["ok"], true);
    assert_eq!(
        diff_top_r["result"]["structuredContent"]["schemaVersion"],
        1
    );
    assert_eq!(diff_top_r["result"]["structuredContent"]["mode"], "top");
    assert!(diff_top_r["result"]["structuredContent"]["diff"]["verdict"].is_string());

    let diff_top_offline = send(
        srv,
        json!({"jsonrpc":"2.0","id":157,"method":"tools/call","params":{"name":"demand_diff","arguments":{"phrase":"уникальная дифф фраза","mode":"top","refresh":false,"numPhrases":50}}}),
    )
    .await;
    assert_eq!(
        diff_top_offline["result"]["structuredContent"]["billing"]["costKopecks"],
        0
    );

    let _ = send(
        srv,
        json!({"jsonrpc":"2.0","id":158,"method":"tools/call","params":{"name":"regions","arguments":{"phrase":"ремонт кофемашин","regionMode":"all"}}}),
    )
    .await;
    let diff_reg_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":159,"method":"tools/call","params":{"name":"demand_diff","arguments":{"phrase":"ремонт кофемашин","mode":"regions","refresh":true}}}),
    )
    .await;
    assert_eq!(diff_reg_r["result"]["structuredContent"]["mode"], "regions");
    assert!(
        diff_reg_r["result"]["structuredContent"]["diff"]["totalRegionsCompared"]
            .as_u64()
            .is_some()
    );

    let exact_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":152,"method":"tools/call","params":{"name":"exact_demand","arguments":{"phrase":"ремонт кофемашин","includeStrictOrder":true,"includeDevices":true}}}),
    )
    .await;
    assert!(exact_r["result"]["structuredContent"]["frequencyTiers"].is_object());
    assert_eq!(
        exact_r["result"]["structuredContent"]["frequencyTiers"]["strictOrderQuery"],
        "\"[!ремонт !кофемашин]\""
    );
    assert!(exact_r["result"]["structuredContent"]["deviceSplit"].is_object());

    let top_dedupe_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":153,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrase":"ремонт кофемашин","dedupeOrder":true,"numPhrases":50}}}),
    )
    .await;
    assert_eq!(top_dedupe_r["result"]["structuredContent"]["ok"], true);
    assert!(top_dedupe_r["result"]["structuredContent"]["billing"]["fetchedAt"].is_string());

    let val_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"validate_phrase","arguments":{"basePhrase":"работа из дома","target":"dynamics"}}}),
    )
    .await;
    assert_eq!(
        val_r["result"]["structuredContent"]["phrase"],
        "работа +из дома"
    );

    let raw_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"raw_request","arguments":{"path":"v2/wordstat/topRequests","body":{"phrase":"тест","numPhrases":1}}}}),
    )
    .await;
    assert_eq!(
        raw_r["result"]["structuredContent"]["data"]["totalCount"],
        "2500"
    );

    let status_r = send(
        srv,
        json!({"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"service_status"}}),
    )
    .await;
    assert_eq!(status_r["result"]["structuredContent"]["ok"], true);
    assert_eq!(status_r["result"]["structuredContent"]["schemaVersion"], 1);
    assert_eq!(
        status_r["result"]["structuredContent"]["config"]["configured"],
        true
    );
    assert!(
        status_r["result"]["structuredContent"]["cache"]["activeEntries"]
            .as_u64()
            .expect("cnt")
            >= 1
    );
}

async fn check_batch_errors_and_degraded(srv: &mut McpServer) {
    // 5. Protocol error paths
    let unknown_tool = send(
        srv,
        json!({"jsonrpc":"2.0","id":19,"method":"tools/call","params":{"name":"nope"}}),
    )
    .await;
    assert_eq!(unknown_tool["error"]["code"], -32602);

    let mut out = Vec::new();
    srv.serve(
        Cursor::new(b"{\"jsonrpc\":\"1.0\",\"id\":20,\"method\":\"ping\"}\n".to_vec()),
        &mut out,
    )
    .await
    .expect("serve");
    let v: Value = serde_json::from_slice(&out).expect("resp");
    assert_eq!(v["error"]["code"], -32600);

    // 6. Additional branches: batch dynamics/regions, filterRegionIds, online cluster, validate, raw errors, prompts/resources errors
    let dyn_batch = send(
        srv,
        json!({"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"dynamics","arguments":{"phrases":["ремонт кофемашин","\"нельзя\""],"fromDate":"2025-01-01","toDate":"2026-01-31"}}}),
    )
    .await;
    assert_eq!(dyn_batch["result"]["structuredContent"]["total"], 2);
    assert!(dyn_batch["result"]["structuredContent"]["items"][1]["error"].is_object());

    let reg_batch = send(
        srv,
        json!({"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"regions","arguments":{"phrases":["кофе",""],"filterRegionIds":["213"],"includeNames":false}}}),
    )
    .await;
    assert_eq!(reg_batch["result"]["structuredContent"]["total"], 2);

    let root_tree = send(
        srv,
        json!({"jsonrpc":"2.0","id":23,"method":"tools/call","params":{"name":"region_tree","arguments":{"depth":1}}}),
    )
    .await;
    assert_eq!(
        root_tree["result"]["structuredContent"]["regions"][0]["id"],
        "225"
    );

    let bad_region_tree = send(
        srv,
        json!({"jsonrpc":"2.0","id":24,"method":"tools/call","params":{"name":"region_tree","arguments":{"regionId":999_999}}}),
    )
    .await;
    assert_eq!(bad_region_tree["result"]["isError"], true);

    let clus_online = send(
        srv,
        json!({"jsonrpc":"2.0","id":25,"method":"tools/call","params":{"name":"cluster_phrases","arguments":{"phrase":"ремонт кофемашин"}}}),
    )
    .await;
    assert!(clus_online["result"]["structuredContent"]["clusters"].is_array());

    let val_direct = send(
        srv,
        json!({"jsonrpc":"2.0","id":26,"method":"tools/call","params":{"name":"validate_phrase","arguments":{"phrase":"работа +из дома","target":"dynamics"}}}),
    )
    .await;
    assert_eq!(val_direct["result"]["structuredContent"]["valid"], true);

    let raw_get = send(
        srv,
        json!({"jsonrpc":"2.0","id":27,"method":"tools/call","params":{"name":"raw_request","arguments":{"path":"v2/wordstat/topRequests","method":"GET"}}}),
    )
    .await;
    assert_eq!(raw_get["result"]["isError"], true);

    assert_eq!(
        send(
            srv,
            json!({"jsonrpc":"2.0","id":28,"method":"logging/setLevel"})
        )
        .await["result"],
        json!({})
    );
    assert_eq!(
        send(srv, json!({"jsonrpc":"2.0","id":29,"method":"$/cancel"})).await["error"]["code"],
        -32603
    );
    assert_eq!(
        send(
            srv,
            json!({"jsonrpc":"2.0","id":30,"method":"prompts/get","params":{"name":"missing"}})
        )
        .await["error"]["code"],
        -32602
    );
    assert_eq!(
        send(
            srv,
            json!({"jsonrpc":"2.0","id":31,"method":"resources/read","params":{"uri":"wordstat://missing"}})
        )
        .await["error"]["code"],
        -32602
    );
    assert_eq!(
        send(
            srv,
            json!({"jsonrpc":"2.0","id":32,"method":"tools/call","params":{"name":"top_requests","arguments":"not-obj"}})
        )
        .await["result"]["isError"],
        true
    );

    // 7. Degraded configProblem instructions check
    let bad_env = HashMap::from([
        ("WORDSTAT_API_KEY".into(), "плохой-ключ".into()),
        ("WORDSTAT_FOLDER_ID".into(), "fld".into()),
    ]);
    let bad_cfg = Config::load_or_degraded(&bad_env);
    let clock = Arc::new(SystemClock);
    let store = Arc::new(StateStore::open_in_memory(clock.clone()).expect("mem"));
    let limiter = Arc::new(SlidingWindowLimiter::new(10, 100, clock.clone()));
    let bad_cli =
        Arc::new(WordstatClient::with_parts(bad_cfg, store, limiter, clock).expect("cli"));
    let mut bad_srv = McpServer::new(bad_cli);
    assert!(bad_srv.instructions().contains("Ошибка конфигурации"));
    let bad_call = send(
        &mut bad_srv,
        json!({"jsonrpc":"2.0","id":33,"method":"tools/call","params":{"name":"top_requests","arguments":{"phrase":"тест"}}}),
    )
    .await;
    assert_eq!(bad_call["result"]["isError"], true);
}
