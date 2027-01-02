// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Integration tests for `WordstatClient` HTTP wire behavior, retries, caching, and budget caps.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::json;
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use yandex_wordstat_mcp::client::WordstatClient;
use yandex_wordstat_mcp::config::Config;
use yandex_wordstat_mcp::error::{BudgetPeriod, WordstatError};
use yandex_wordstat_mcp::rate_limit::{Clock, SlidingWindowLimiter};
use yandex_wordstat_mcp::store::StateStore;
use yandex_wordstat_mcp::types::{
    Device, DynamicsParams, Period, RegionMode, RegionsParams, TopRequestsParams,
};

struct FastClock(AtomicI64);
impl FastClock {
    fn new(start: i64) -> Self {
        Self(AtomicI64::new(start))
    }
}
impl Clock for FastClock {
    fn now_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
    fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            self.0
                .fetch_add(i64::try_from(ms).unwrap_or(1), Ordering::SeqCst);
        })
    }
}

fn build_client(base_url: &str, extra: &[(&str, &str)]) -> (WordstatClient, Arc<FastClock>) {
    let mut env: HashMap<String, String> = HashMap::from([
        ("WORDSTAT_API_KEY".into(), "test-api-key".into()),
        ("WORDSTAT_FOLDER_ID".into(), "fld-test".into()),
        ("WORDSTAT_API_BASE".into(), base_url.to_owned()),
    ]);
    for &(k, v) in extra {
        env.insert(k.to_owned(), v.to_owned());
    }
    let cfg = Config::from_env_map(&env).expect("valid config");
    let clock = Arc::new(FastClock::new(1_770_000_000_000));
    let store = Arc::new(StateStore::open_in_memory(clock.clone()).expect("mem store"));
    let limiter = Arc::new(SlidingWindowLimiter::new(cfg.rps, cfg.rph, clock.clone()));
    let client = WordstatClient::with_parts(cfg, store, limiter, clock.clone()).expect("client");
    (client, clock)
}

#[tokio::test]
async fn top_requests_dynamics_regions_and_tree_wire_mapping_and_cache() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .and(header("authorization", "Api-Key test-api-key"))
        .and(header("accept-language", "ru"))
        .and(body_partial_json(json!({
            "folderId": "fld-test",
            "phrase": "купить авто",
            "numPhrases": 25,
            "regions": ["213"],
            "devices": ["DEVICE_PHONE"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "totalCount": "1500",
            "results": [{ "phrase": "купить авто москва", "count": "700" }],
            "associations": [{ "phrase": "продажа машин", "count": 200 }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/dynamics"))
        .and(body_partial_json(json!({
            "folderId": "fld-test",
            "phrase": "работа +из дома",
            "period": "PERIOD_MONTHLY",
            "fromDate": "2026-01-01T00:00:00Z",
            "toDate": "2026-02-28T23:59:59Z"
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [
                { "date": "2026-01-01T00:00:00Z", "count": "300", "share": 0.01 },
                { "date": "2026-02-01T00:00:00Z", "count": "450", "share": 0.02 }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/regions"))
        .and(body_partial_json(json!({
            "folderId": "fld-test",
            "phrase": "купить авто",
            "region": "REGION_CITIES",
            "devices": ["DEVICE_DESKTOP"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [{ "region": "213", "count": "500", "share": 0.5, "affinityIndex": 132.5 }]
        })))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/getRegionsTree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "regions": [{ "id": "225", "label": "Россия", "children": [{ "id": "213", "label": "Москва", "children": [] }] }]
        })))
        .expect(2)
        .mount(&server)
        .await;

    let (client, _) = build_client(&server.uri(), &[]);

    let top_p = TopRequestsParams {
        phrase: "купить авто".into(),
        num_phrases: 25,
        region_ids: vec!["213".into()],
        devices: vec![Device::Phone],
    };
    let (top, b1) = client.top_requests(&top_p, false).await.expect("top");
    assert_eq!(top.total_count, 1500);
    assert!(!b1.cached);
    assert_eq!(b1.cost_kopecks, 2);

    // Second call uses SQLite cache (0 API call, 0 cost)
    let (_top2, b2) = client
        .top_requests(&top_p, false)
        .await
        .expect("top cached");
    assert!(b2.cached);
    assert_eq!(b2.cost_kopecks, 0);

    let (dyn_r, range, b_dyn) = client
        .dynamics(
            &DynamicsParams {
                phrase: "работа +из дома".into(),
                period: Period::Monthly,
                from_date: Some("2026-01-15".into()),
                to_date: Some("2026-02-10".into()),
                auto_align_dates: true,
                region_ids: vec![],
                devices: vec![],
            },
            false,
        )
        .await
        .expect("dynamics");
    assert_eq!(dyn_r.results.len(), 2);
    assert!(range.adjusted);
    assert_eq!(b_dyn.cost_kopecks, 2);

    let (reg_r, b_reg) = client
        .regions(
            &RegionsParams {
                phrase: "купить авто".into(),
                region_mode: RegionMode::Cities,
                devices: vec![Device::Desktop],
            },
            false,
        )
        .await
        .expect("regions");
    assert_eq!(reg_r.results[0].region, "213");
    assert_eq!(b_reg.cost_kopecks, 5);

    let (tree1, b_t1) = client.regions_tree(false).await.expect("tree1");
    assert_eq!(tree1[0].id, "225");
    assert!(!b_t1.cached);
    let (_tree2, b_t2) = client.regions_tree(false).await.expect("tree2");
    assert!(b_t2.cached);
    let (_tree3, b_t3) = client.regions_tree(true).await.expect("tree refresh");
    assert!(!b_t3.cached);
}

#[tokio::test]
async fn iam_auth_and_raw_request_work_and_block_ssrf() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .and(header("authorization", "Bearer iam-tok-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "totalCount": 5 })))
        .expect(1)
        .mount(&server)
        .await;

    let (client, _) = build_client(
        &server.uri(),
        &[
            ("WORDSTAT_AUTH_MODE", "iam"),
            ("WORDSTAT_IAM_TOKEN", "iam-tok-1"),
        ],
    );

    let ssrf = client
        .raw_request("https://evil.example/v2/wordstat/topRequests", None, false)
        .await
        .expect_err("ssrf blocked");
    assert_eq!(ssrf.kind(), "validation_error");

    let non_ws = client
        .raw_request("v2/web/search", None, false)
        .await
        .expect_err("non wordstat blocked");
    assert_eq!(non_ws.kind(), "validation_error");

    let (val, bill) = client
        .raw_request(
            "/v2/wordstat/topRequests",
            Some(json!({ "phrase": "тест", "numPhrases": 1 })),
            false,
        )
        .await
        .expect("raw ok");
    assert_eq!(val["totalCount"], 5);
    assert_eq!(bill.cost_kopecks, 5);
}

#[tokio::test]
async fn retries_429_with_single_charge_and_never_retries_billed_5xx_by_default() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("Retry-After", "1")
                .set_body_string("rate limit"),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "totalCount": 12 })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/regions"))
        .respond_with(ResponseTemplate::new(502).set_body_json(json!({
            "code": 14,
            "message": "bad gateway",
            "requestId": "req-502"
        })))
        .expect(1) // Must NOT retry billed 5xx when retry_billed=false
        .mount(&server)
        .await;

    let (client, _) = build_client(&server.uri(), &[]);
    let (res, _) = client
        .top_requests(
            &TopRequestsParams {
                phrase: "лыжи".into(),
                num_phrases: 10,
                region_ids: vec![],
                devices: vec![],
            },
            false,
        )
        .await
        .expect("429 retried");
    assert_eq!(res.total_count, 12);

    // Budget ledger must record exactly 2 kopecks (1 reservation, NOT 2)
    let budget = client
        .store()
        .budget_status(Some("fld-test"), None)
        .expect("budget");
    assert_eq!(budget.spent_hour_kopecks, 2);

    let err = client
        .regions(
            &RegionsParams {
                phrase: "лыжи".into(),
                region_mode: RegionMode::All,
                devices: vec![],
            },
            false,
        )
        .await
        .expect_err("billed 502 not retried");
    assert_eq!(err.http_status(), Some(502));
    assert!(err.to_string().contains("req-502"));
}

#[tokio::test]
async fn retry_billed_allows_5xx_recovery_and_budget_cap_blocks_excess() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "totalCount": 77 })))
        .mount(&server)
        .await;

    let (client, _) = build_client(
        &server.uri(),
        &[
            ("WORDSTAT_RETRY_BILLED", "true"),
            ("WORDSTAT_MAX_COST_RUB_PER_HOUR", "0.03"),
            ("WORDSTAT_MAX_COST_RUB_PER_DAY", "0.10"),
        ],
    );

    let (ok, _) = client
        .top_requests(
            &TopRequestsParams {
                phrase: "сноуборд".into(),
                num_phrases: 10,
                region_ids: vec![],
                devices: vec![],
            },
            false,
        )
        .await
        .expect("503 retried");
    assert_eq!(ok.total_count, 77);

    // Next billed call (2 kop) exceeds 3 kop/hour cap (2 + 2 > 3) BEFORE hitting upstream
    let cap_err = client
        .top_requests(
            &TopRequestsParams {
                phrase: "скейт".into(),
                num_phrases: 10,
                region_ids: vec![],
                devices: vec![],
            },
            false,
        )
        .await
        .expect_err("budget cap");
    assert!(matches!(
        cap_err,
        WordstatError::BudgetExceeded {
            period: BudgetPeriod::Hour,
            ..
        }
    ));
}

#[tokio::test]
async fn batch_helpers_preserve_order_and_isolate_errors() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "totalCount": 50,
            "results": [{ "phrase": "пример", "count": 20 }]
        })))
        .mount(&server)
        .await;

    let (client, _) = build_client(&server.uri(), &[("WORDSTAT_MAX_CONCURRENCY", "2")]);
    let phrases = vec![
        "купить стол".into(),
        String::new(), // invalid phrase isolated per item
        "купить стул".into(),
    ];
    let items = client
        .batch_top(
            &phrases,
            &TopRequestsParams {
                phrase: String::new(),
                num_phrases: 10,
                region_ids: vec![],
                devices: vec![],
            },
            false,
        )
        .await;
    assert_eq!(items.len(), 3);
    assert!(items[0].data.is_some());
    assert!(items[1].error.is_some());
    assert!(items[2].data.is_some());
}

#[tokio::test]
async fn batch_dynamics_regions_and_error_edge_cases() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/dynamics"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [{ "date": "2026-01-01T00:00:00Z", "count": 50, "share": 0.01 }]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/regions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [{ "region": "213", "count": 10, "share": 0.1, "affinityIndex": 120.0 }]
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v2/wordstat/getRegionsTree"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/getRegionsTree"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "regions": [] })))
        .mount(&server)
        .await;

    let (client, _) = build_client(&server.uri(), &[]);

    // Tree 503 retries automatically because getRegionsTree is free
    let (tree, _) = client.regions_tree(false).await.expect("free tree retries");
    assert!(tree.is_empty());

    // Raw getRegionsTree treats cost=0, non-object body rejected
    let (_raw_tree, raw_bill) = client
        .raw_request("v2/wordstat/getRegionsTree", None, true)
        .await
        .expect("raw tree");
    assert_eq!(raw_bill.cost_kopecks, 0);
    assert!(
        client
            .raw_request("v2/wordstat/topRequests", Some(json!([1, 2])), false)
            .await
            .is_err()
    );

    // NumPhrases validation
    assert!(
        client
            .top_requests(
                &TopRequestsParams {
                    phrase: "ок".into(),
                    num_phrases: 0,
                    region_ids: vec![],
                    devices: vec![],
                },
                false,
            )
            .await
            .is_err()
    );

    // Batch dynamics & batch regions with mixed valid/invalid phrases
    let dyn_batch = client
        .batch_dynamics(
            &["работа +из дома".into(), "\"запрещено\"".into()],
            &DynamicsParams {
                phrase: String::new(),
                period: Period::Monthly,
                from_date: Some("2026-01-01".into()),
                to_date: Some("2026-01-31".into()),
                auto_align_dates: true,
                region_ids: vec!["213".into()],
                devices: vec![Device::Desktop],
            },
            false,
        )
        .await;
    assert!(dyn_batch[0].data.is_some());
    assert!(dyn_batch[1].error.is_some());

    let reg_batch = client
        .batch_regions(
            &["кофе".into(), String::new()],
            &RegionsParams {
                phrase: String::new(),
                region_mode: RegionMode::All,
                devices: vec![Device::Tablet],
            },
            false,
        )
        .await;
    assert!(reg_batch[0].data.is_some());
    assert!(reg_batch[1].error.is_some());
}

#[tokio::test]
async fn handles_empty_and_malformed_http_error_and_success_bodies() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(400).set_body_string(""))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(403).set_body_string("plain text forbidden"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{not json"))
        .mount(&server)
        .await;

    let (client, _) = build_client(&server.uri(), &[]);
    let p = TopRequestsParams {
        phrase: "тест".into(),
        num_phrases: 5,
        region_ids: vec![],
        devices: vec![],
    };

    let e1 = client.top_requests(&p, true).await.expect_err("empty 400");
    assert!(e1.to_string().contains("тело ответа пустое"));

    let e2 = client.top_requests(&p, true).await.expect_err("plain 403");
    assert!(e2.to_string().contains("plain text forbidden"));

    let e3 = client
        .top_requests(&p, true)
        .await
        .expect_err("bad 200 json");
    assert_eq!(e3.kind(), "transport_error");
}

#[tokio::test]
async fn handles_network_timeouts_and_transport_errors_safely() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v2/wordstat/topRequests"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_millis(300))
                .set_body_json(json!({ "totalCount": 1 })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let (client, _) = build_client(&server.uri(), &[("WORDSTAT_TIMEOUT_MS", "100")]);
    let timeout_err = client
        .top_requests(
            &TopRequestsParams {
                phrase: "медленно".into(),
                num_phrases: 5,
                region_ids: vec![],
                devices: vec![],
            },
            true,
        )
        .await
        .expect_err("must timeout without retry on billed endpoint");
    assert_eq!(timeout_err.kind(), "timeout_error");

    // Closed local port for transport error on free endpoint (retries)
    let (closed_client, _) = build_client("http://127.0.0.1:9", &[("WORDSTAT_MAX_RETRIES", "1")]);
    let free_err = closed_client
        .regions_tree(true)
        .await
        .expect_err("conn refused");
    assert_eq!(free_err.kind(), "transport_error");
}
