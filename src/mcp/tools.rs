// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Typed MCP tool registry, flat inlined JSON Schemas, and handlers.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::analytics::{
    AnalyzeOptions, analyze_dynamics, analyze_top, cluster_phrases, enrich_regions,
};
use crate::client::{BatchItem, WordstatClient};
use crate::error::WordstatError;
use crate::operators::{BuildPhraseInput, PhraseTarget, build_phrase, validate_phrase};
use crate::regions::{RegionIndex, children_of, trim_tree};
use crate::report::{
    CompareOptions, DemandReportOptions, build_compare_report, build_demand_report,
    fetch_device_split, fetch_frequency_tiers, render_compare_markdown, render_report_markdown,
};
use crate::types::{
    Device, DynamicsParams, Period, PhraseCount, RegionMode, RegionsParams, TopRequestsParams,
    parse_region_id_str, parse_region_ids_json,
};

fn read_only_annotations(open_world: bool) -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": open_world
    })
}

fn region_ids_schema() -> Value {
    json!({
        "type": "array",
        "description": "ID регионов Яндекса (целые числа или числовые строки, например [213] Москва, [2] СПб). Берётся из find_region.",
        "items": {
            "anyOf": [
                { "type": "integer", "minimum": 1 },
                { "type": "string", "pattern": "^\\d+$" }
            ]
        },
        "maxItems": 100
    })
}

fn devices_schema() -> Value {
    json!({
        "type": "array",
        "description": "Фильтр по устройствам: all, desktop, phone, tablet (до 3 уникальных значений).",
        "items": {
            "type": "string",
            "enum": ["all", "desktop", "phone", "tablet"]
        },
        "maxItems": 3
    })
}

/// Returns the full `tools/list` payload with flat, `$ref`-free JSON Schemas and all 4 annotations.
#[must_use]
pub fn list_tools() -> Value {
    json!({
        "tools": [
            {
                "name": "top_requests",
                "title": "Топ и похожие запросы",
                "description": "Спрос по фразе (или батчу фраз) за последние 30 дней: популярные запросы (results), ассоциации (associations) и totalCount. По умолчанию (analyze=true) также возвращает разметку интента, адресуемый спрос без мусора и список минус-слов.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Поисковая фраза (поддерживаются операторы !, +, \"\", [], (), |, -)." },
                        "phrases": { "type": "array", "minItems": 1, "maxItems": 100, "items": { "type": "string", "minLength": 1, "maxLength": 400 }, "description": "Батч до 100 фраз для параллельного опроса." },
                        "numPhrases": { "type": "integer", "minimum": 1, "maximum": 2000, "default": 50, "description": "Количество фраз в ответе (1..2000, по умолчанию 50)." },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "analyze": { "type": "boolean", "default": true, "description": "Локальная разметка интента/шума, адресуемый спрос и минус-слова (0 доп. запросов)." },
                        "minCount": { "type": "integer", "minimum": 0, "default": 0, "description": "Отфильтровать фразы с частотностью ниже порога." },
                        "dedupe": { "type": "boolean", "default": true, "description": "Дедупликация фраз по пробелам и регистру." },
                        "includeAssociations": { "type": "boolean", "default": true, "description": "Включать ли ассоциации в ответ." },
                        "excludeTokens": { "type": "array", "items": { "type": "string" }, "description": "Дополнительные стоп-слова, помечаемые как шум." },
                        "brandTokens": { "type": "array", "items": { "type": "string" }, "description": "Брендовые слова (помечаются как navigational)." },
                        "noCache": { "type": "boolean", "default": false, "description": "Игнорировать SQLite-кэш и запросить свежие данные." }
                    }
                }
            },
            {
                "name": "dynamics",
                "title": "Динамика спроса во времени",
                "description": "Почасовая/дневная/недельная/месячная история спроса {date, count, share}. Поддерживает YYYY-MM-DD, RFC3339 и относительные даты (-24m, -12w, -30d), автовыравнивание границ и расчёт сезонности/YoY (analyze=true). Оператор допускается только `+`.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Фраза (в dynamics допустим только оператор `+`)." },
                        "phrases": { "type": "array", "minItems": 1, "maxItems": 100, "items": { "type": "string", "minLength": 1, "maxLength": 400 }, "description": "Батч фраз для динамики." },
                        "period": { "type": "string", "enum": ["daily", "weekly", "monthly"], "default": "monthly", "description": "Шаг агрегации: daily, weekly или monthly." },
                        "fromDate": { "type": "string", "description": "Начало диапазона (RFC3339, YYYY-MM-DD или -24m/-12w/-30d). Без параметра: 12м / 52н / 30д." },
                        "toDate": { "type": "string", "description": "Конец диапазона (RFC3339, YYYY-MM-DD или today). Без параметра: последний завершённый период." },
                        "autoAlignDates": { "type": "boolean", "default": true, "description": "Автовыравнивание границ к 1-му/последнему дню месяца или Пн/Вс." },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "analyze": { "type": "boolean", "default": true, "description": "Рассчитать пики, спады, коэффициент сезонности и YoY (0 доп. запросов)." },
                        "noCache": { "type": "boolean", "default": false, "description": "Обойти локальный кэш." }
                    }
                }
            },
            {
                "name": "regions",
                "title": "Распределение спроса по регионам",
                "description": "Географическое распределение спроса за 30 дней: count, share и affinityIndex (>100 — интерес выше среднего). Поддерживает devices, фильтрацию по ветке дерева и обогащение именами (includeNames=true).",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Поисковая фраза." },
                        "phrases": { "type": "array", "minItems": 1, "maxItems": 100, "items": { "type": "string", "minLength": 1, "maxLength": 400 }, "description": "Батч фраз." },
                        "regionMode": { "type": "string", "enum": ["all", "cities", "regions"], "default": "all", "description": "Группировка: all, cities или regions." },
                        "devices": devices_schema(),
                        "filterRegionIds": region_ids_schema(),
                        "includeNames": { "type": "boolean", "default": true, "description": "Подставлять названия и пути регионов из кэшированного справочника." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 20, "description": "Сколько топовых регионов вернуть." },
                        "noCache": { "type": "boolean", "default": false, "description": "Обойти локальный кэш." }
                    }
                }
            },
            {
                "name": "find_region",
                "title": "Поиск ID региона по названию",
                "description": "Бесплатный поиск ID регионов Вордстата по названию или подстроке (с нормализацией ё/е). Вызывайте перед top_requests или dynamics, если регион задан словом.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["query"],
                    "properties": {
                        "query": { "type": "string", "minLength": 1, "description": "Название города, области или страны (например «Москва», «Королёв»)." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 15, "description": "Максимум совпадений." }
                    }
                }
            },
            {
                "name": "region_tree",
                "title": "Дерево регионов Вордстата",
                "description": "Бесплатный просмотр иерархии регионов с ограничением глубины или дочерних узлов конкретного regionId.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "regionId": {
                            "anyOf": [
                                { "type": "integer", "minimum": 1 },
                                { "type": "string", "pattern": "^\\d+$" }
                            ],
                            "description": "Опциональный ID родительского региона для просмотра дочерних узлов."
                        },
                        "depth": { "type": "integer", "minimum": 1, "maximum": 5, "default": 2, "description": "Глубина обхода дерева (1..5)." },
                        "refresh": { "type": "boolean", "default": false, "description": "Принудительно обновить справочник из API." }
                    }
                }
            },
            {
                "name": "cluster_phrases",
                "title": "Кластеризация семантики",
                "description": "Группирует фразы по доминирующим модификаторам в черновик групп объявлений с заголовками. При передаче items работает полностью оффлайн без расхода квоты.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "basePhrase": { "type": "string", "description": "Базовая фраза для исключения общих слов при кластеризации." },
                        "items": {
                            "type": "array",
                            "description": "Готовый список {phrase, count} (0 запросов к API).",
                            "items": {
                                "type": "object",
                                "required": ["phrase", "count"],
                                "properties": {
                                    "phrase": { "type": "string" },
                                    "count": { "type": "integer" }
                                }
                            }
                        },
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Если items не передан — запросить topRequests для этой фразы." },
                        "numPhrases": { "type": "integer", "minimum": 1, "maximum": 2000, "default": 100, "description": "Сколько фраз запросить при передаче phrase." },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "maxClusters": { "type": "integer", "minimum": 1, "maximum": 50, "default": 15, "description": "Максимум кластеров." },
                        "noCache": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "demand_report",
                "title": "Комплексный отчёт по спросу",
                "description": "Собирает единый консультационный отчёт: топ и адресуемый спрос, смежный спрос (associations), минус-слова, кластеры, 24м сезонность/YoY, регионы и Mermaid-графики + опционально матрёшка частотности и сплит устройств.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["phrase"],
                    "properties": {
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Целевая поисковая фраза." },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "numPhrases": { "type": "integer", "minimum": 1, "maximum": 2000, "default": 100, "description": "Глубина топа для анализа и кластеризации." },
                        "includeDynamics": { "type": "boolean", "default": true, "description": "Включить историю сезонности." },
                        "includeRegions": { "type": "boolean", "default": true, "description": "Включить региональное распределение." },
                        "includeExact": { "type": "boolean", "default": false, "description": "Добавить срез базовая / фразовая / !точная (+0.04 ₽ без кэша)." },
                        "includeDevices": { "type": "boolean", "default": false, "description": "Добавить сплит desktop / phone / tablet (+0.06 ₽ без кэша)." },
                        "months": { "type": "integer", "minimum": 1, "maximum": 36, "default": 24, "description": "Число месяцев истории (по умолчанию 24)." },
                        "excludeTokens": { "type": "array", "items": { "type": "string" }, "description": "Дополнительные минус-слова для расчёта адресуемого спроса." },
                        "noCache": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "compare_phrases",
                "title": "Сравнение фраз и брендов (Share of Search)",
                "description": "Сравнивает 2–20 фраз или конкурентов: Share of Search (%), лидер спроса, опционально YoY-динамика и точная частотность \"!\" + Mermaid-график.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["phrases"],
                    "properties": {
                        "phrases": {
                            "type": "array",
                            "minItems": 2,
                            "maxItems": 20,
                            "items": { "type": "string", "minLength": 1, "maxLength": 400 },
                            "description": "От 2 до 20 фраз или названий брендов для сравнения."
                        },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "includeDynamics": { "type": "boolean", "default": false, "description": "Запросить помесячную историю и посчитать YoY-тренд." },
                        "months": { "type": "integer", "minimum": 1, "maximum": 36, "default": 12, "description": "Глубина истории для YoY (по умолчанию 12)." },
                        "includeExact": { "type": "boolean", "default": false, "description": "Дополнительно сравнить по точной словоформе \"!\"." },
                        "noCache": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "exact_demand",
                "title": "Матрёшка частотности и сплит устройств",
                "description": "Проверяет раздутие спроса (базовая vs \"фразовая\" vs \"!точная\") и опционально снимает распределение по устройствам (desktop / phone / tablet).",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["phrase"],
                    "properties": {
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Поисковая фраза для проверки срезов." },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "includeDevices": { "type": "boolean", "default": false, "description": "Также снять сплит desktop / phone / tablet." },
                        "noCache": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "validate_phrase",
                "title": "Проверка и сборка операторов Вордстата",
                "description": "Локальная (бесплатная) проверка синтаксиса и сборка фразы с операторами !, +, \"\", [], (), |, - с учётом ограничений метода (top, dynamics, regions).",
                "annotations": read_only_annotations(false),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "phrase": { "type": "string", "description": "Готовая фраза для проверки синтаксиса." },
                        "target": { "type": "string", "enum": ["top", "dynamics", "regions"], "default": "top", "description": "Целевой метод API." },
                        "basePhrase": { "type": "string", "description": "Исходная фраза для автоматической расстановки операторов." },
                        "exactWordCount": { "type": "boolean", "default": false },
                        "fixedWordOrder": { "type": "boolean", "default": false },
                        "alternatives": { "type": "array", "items": { "type": "string" } },
                        "fixedForms": { "type": "array", "items": { "type": "string" } },
                        "requiredStopWords": { "type": "array", "items": { "type": "string" } },
                        "excludeWords": { "type": "array", "items": { "type": "string" } }
                    }
                }
            },
            {
                "name": "raw_request",
                "title": "Прямой POST-запрос к Wordstat API",
                "description": "Прямой вызов эндпоинта /v2/wordstat/* (только POST, только в пределах Search API origin и /v2/wordstat/; folderId подставляется автоматически).",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["path"],
                    "properties": {
                        "path": { "type": "string", "minLength": 1, "description": "Относительный путь, например v2/wordstat/topRequests." },
                        "method": { "type": "string", "enum": ["POST"], "default": "POST", "description": "Поддерживается только POST." },
                        "body": { "type": "object", "additionalProperties": true, "description": "JSON-тело запроса." },
                        "noCache": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "service_status",
                "title": "Статус сервиса, кэша и бюджета",
                "description": "Оффлайн-диагностика: проверка конфигурации, режима авторизации (без секретов), статистики SQLite-кэша и расходов за 1ч/24ч.",
                "annotations": read_only_annotations(false),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {}
                }
            }
        ]
    })
}

/// Dispatches an MCP `tools/call` invocation and wraps any domain error into `{ isError: true }`.
pub async fn call_tool(client: &WordstatClient, name: &str, args: Value) -> Result<Value, String> {
    let map = match args {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => {
            return Ok(tool_error_msg(
                "Аргументы инструмента должны быть JSON-объектом",
            ));
        }
    };

    let outcome = match name {
        "top_requests" => handle_top_requests(client, &map).await,
        "dynamics" => handle_dynamics(client, &map).await,
        "regions" => handle_regions(client, &map).await,
        "find_region" => handle_find_region(client, &map).await,
        "region_tree" => handle_region_tree(client, &map).await,
        "cluster_phrases" => handle_cluster_phrases(client, &map).await,
        "demand_report" => handle_demand_report(client, &map).await,
        "compare_phrases" => handle_compare_phrases(client, &map).await,
        "exact_demand" => handle_exact_demand(client, &map).await,
        "validate_phrase" => handle_validate_phrase(&map),
        "raw_request" => handle_raw_request(client, &map).await,
        "service_status" => handle_service_status(client),
        _ => return Err(format!("Неизвестный инструмент: {name}")),
    };

    match outcome {
        Ok((text, structured)) => Ok(json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": structured
        })),
        Err(err) => Ok(tool_error(&err)),
    }
}

fn tool_error(err: &WordstatError) -> Value {
    tool_error_msg(&err.to_string())
}

fn tool_error_msg(msg: &str) -> Value {
    json!({
        "isError": true,
        "content": [{ "type": "text", "text": format!("Ошибка: {msg}") }]
    })
}

fn budget_snapshot(client: &WordstatClient) -> Value {
    let cfg = client.config();
    match client
        .store()
        .budget_status(cfg.folder_id.as_deref(), cfg.budget)
    {
        Ok(st) => json!({
            "spentHourRub": st.spent_hour_rub,
            "spentDayRub": st.spent_day_rub,
            "limitHourRub": st.limit_hour_kopecks.map(|k| k as f64 / 100.0),
            "limitDayRub": st.limit_day_kopecks.map(|k| k as f64 / 100.0),
        }),
        Err(_) => Value::Null,
    }
}

fn batch_billing_summary<T>(items: &[BatchItem<T>]) -> Value {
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
    json!({
        "costKopecks": cost_kopecks,
        "estimatedCostRub": cost_kopecks as f64 / 100.0,
        "apiCalls": api_calls,
        "cacheHits": cache_hits,
    })
}

async fn handle_top_requests(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let phrases = extract_phrases(args)?;
    let num_phrases = opt_u16(args, "numPhrases", 50, 1, 2000)?;
    let region_ids = opt_region_ids(args, "regionIds")?;
    let devices = opt_devices(args, "devices")?;
    let analyze = opt_bool(args, "analyze", true)?;
    let min_count = opt_i64(args, "minCount", 0, 0)?;
    let dedupe = opt_bool(args, "dedupe", true)?;
    let include_associations = opt_bool(args, "includeAssociations", true)?;
    let exclude_tokens = opt_string_list(args, "excludeTokens")?;
    let brand_tokens = opt_string_list(args, "brandTokens")?;
    let no_cache = opt_bool(args, "noCache", false)?;

    let template = TopRequestsParams {
        phrase: phrases[0].clone(),
        num_phrases,
        region_ids,
        devices,
    };

    if phrases.len() == 1 {
        let (mut resp, billing) = client.top_requests(&template, no_cache).await?;
        if !include_associations {
            resp.associations.clear();
        }
        let structured = if analyze {
            let analysis = analyze_top(
                &resp,
                &AnalyzeOptions {
                    base_phrase: template.phrase.clone(),
                    min_count,
                    dedupe,
                    exclude_tokens,
                    brand_tokens,
                },
            );
            json!({
                "phrase": template.phrase,
                "totalCount": resp.total_count,
                "analysis": analysis,
                "billing": billing,
                "budget": budget_snapshot(client),
            })
        } else {
            json!({
                "phrase": template.phrase,
                "totalCount": resp.total_count,
                "results": resp.results,
                "associations": resp.associations,
                "billing": billing,
                "budget": budget_snapshot(client),
            })
        };
        let text = serde_json::to_string(&structured)
            .map_err(|e| WordstatError::Transport(e.to_string()))?;
        return Ok((text, structured));
    }

    let items = client.batch_top(&phrases, &template, no_cache).await;
    let batch_billing = batch_billing_summary(&items);
    let structured_items: Vec<Value> = items
        .into_iter()
        .map(|item| {
            if let Some(mut resp) = item.data {
                if !include_associations {
                    resp.associations.clear();
                }
                if analyze {
                    let analysis = analyze_top(
                        &resp,
                        &AnalyzeOptions {
                            base_phrase: item.phrase.clone(),
                            min_count,
                            dedupe,
                            exclude_tokens: exclude_tokens.clone(),
                            brand_tokens: brand_tokens.clone(),
                        },
                    );
                    json!({ "phrase": item.phrase, "analysis": analysis, "billing": item.billing })
                } else {
                    json!({ "phrase": item.phrase, "data": resp, "billing": item.billing })
                }
            } else {
                json!({ "phrase": item.phrase, "error": item.error })
            }
        })
        .collect();
    let structured = json!({
        "items": structured_items,
        "total": structured_items.len(),
        "billing": batch_billing,
        "budget": budget_snapshot(client),
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

async fn handle_dynamics(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let phrases = extract_phrases(args)?;
    let period = opt_str(args, "period").map_or(Ok(Period::Monthly), str::parse::<Period>)?;
    let from_date = opt_str(args, "fromDate").map(str::to_owned);
    let to_date = opt_str(args, "toDate").map(str::to_owned);
    let auto_align_dates = opt_bool(args, "autoAlignDates", true)?;
    let region_ids = opt_region_ids(args, "regionIds")?;
    let devices = opt_devices(args, "devices")?;
    let analyze = opt_bool(args, "analyze", true)?;
    let no_cache = opt_bool(args, "noCache", false)?;

    let template = DynamicsParams {
        phrase: phrases[0].clone(),
        period,
        from_date,
        to_date,
        auto_align_dates,
        region_ids,
        devices,
    };

    if phrases.len() == 1 {
        let (resp, range, billing) = client.dynamics(&template, no_cache).await?;
        let analysis = analyze.then(|| analyze_dynamics(&resp.results, period));
        let structured = json!({
            "phrase": template.phrase,
            "period": period.short_name(),
            "range": range,
            "points": resp.results,
            "analysis": analysis,
            "billing": billing,
            "budget": budget_snapshot(client),
        });
        let text = serde_json::to_string(&structured)
            .map_err(|e| WordstatError::Transport(e.to_string()))?;
        return Ok((text, structured));
    }

    let items = client.batch_dynamics(&phrases, &template, no_cache).await;
    let batch_billing = batch_billing_summary(&items);
    let structured_items: Vec<Value> = items
        .into_iter()
        .map(|item| {
            if let Some((resp, range)) = item.data {
                let analysis = analyze.then(|| analyze_dynamics(&resp.results, period));
                json!({
                    "phrase": item.phrase,
                    "range": range,
                    "points": resp.results,
                    "analysis": analysis,
                    "billing": item.billing,
                })
            } else {
                json!({ "phrase": item.phrase, "error": item.error })
            }
        })
        .collect();
    let structured = json!({
        "items": structured_items,
        "total": structured_items.len(),
        "billing": batch_billing,
        "budget": budget_snapshot(client),
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

async fn handle_regions(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let phrases = extract_phrases(args)?;
    let region_mode =
        opt_str(args, "regionMode").map_or(Ok(RegionMode::All), str::parse::<RegionMode>)?;
    let devices = opt_devices(args, "devices")?;
    let filter_region_ids = opt_region_ids(args, "filterRegionIds")?;
    let include_names = opt_bool(args, "includeNames", true)?;
    let limit = usize::from(opt_u16(args, "limit", 20, 1, 200)?);
    let no_cache = opt_bool(args, "noCache", false)?;

    let (tree, index) = if include_names || !filter_region_ids.is_empty() {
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
    let filter_slice = (!filter_region_ids.is_empty()).then_some(filter_region_ids.as_slice());

    let template = RegionsParams {
        phrase: phrases[0].clone(),
        region_mode,
        devices,
    };

    if phrases.len() == 1 {
        let (resp, billing) = client.regions(&template, no_cache).await?;
        let enriched = enrich_regions(&resp.results, &tree, &index, filter_slice, limit);
        let structured = json!({
            "phrase": template.phrase,
            "regionMode": region_mode.short_name(),
            "regions": enriched.top_by_volume,
            "topByAffinity": enriched.top_by_affinity,
            "totalRows": enriched.total_rows,
            "billing": billing,
            "budget": budget_snapshot(client),
        });
        let text = serde_json::to_string(&structured)
            .map_err(|e| WordstatError::Transport(e.to_string()))?;
        return Ok((text, structured));
    }

    let items = client.batch_regions(&phrases, &template, no_cache).await;
    let batch_billing = batch_billing_summary(&items);
    let structured_items: Vec<Value> = items
        .into_iter()
        .map(|item| {
            if let Some(resp) = item.data {
                let enriched = enrich_regions(&resp.results, &tree, &index, filter_slice, limit);
                json!({
                    "phrase": item.phrase,
                    "regions": enriched.top_by_volume,
                    "topByAffinity": enriched.top_by_affinity,
                    "totalRows": enriched.total_rows,
                    "billing": item.billing,
                })
            } else {
                json!({ "phrase": item.phrase, "error": item.error })
            }
        })
        .collect();
    let structured = json!({
        "items": structured_items,
        "total": structured_items.len(),
        "billing": batch_billing,
        "budget": budget_snapshot(client),
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

async fn handle_find_region(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let query = opt_str(args, "query")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            WordstatError::Validation("query обязателен и не должен быть пустым".to_owned())
        })?;
    let limit = usize::from(opt_u16(args, "limit", 15, 1, 100)?);

    let (index, billing) = client.region_index(false).await?;
    let matches = index.find(query, limit);
    let structured = json!({
        "query": query,
        "total": matches.len(),
        "matches": matches,
        "billing": billing,
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

async fn handle_region_tree(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let depth = usize::from(opt_u16(args, "depth", 2, 1, 5)?);
    let refresh = opt_bool(args, "refresh", false)?;
    let region_id = match args.get("regionId") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => {
            let id = n.as_i64().filter(|&v| v > 0).ok_or_else(|| {
                WordstatError::Validation("regionId должен быть положительным числом".to_owned())
            })?;
            Some(id.to_string())
        }
        Some(Value::String(s)) => Some(parse_region_id_str(s)?),
        Some(_) => {
            return Err(WordstatError::Validation(
                "regionId должен быть числом или строкой из цифр".to_owned(),
            ));
        }
    };

    let (tree, billing) = client.regions_tree(refresh).await?;
    let structured = if let Some(id) = region_id {
        let Some((node, children)) = children_of(&tree, &id, depth) else {
            return Err(WordstatError::Validation(format!(
                "Регион {id} не найден в справочнике"
            )));
        };
        json!({
            "region": { "id": node.id, "label": node.label },
            "children": children,
            "depth": depth,
            "billing": billing,
        })
    } else {
        let trimmed = trim_tree(&tree, depth);
        json!({
            "regions": trimmed,
            "depth": depth,
            "billing": billing,
        })
    };
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

async fn handle_cluster_phrases(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let max_clusters = usize::from(opt_u16(args, "maxClusters", 15, 1, 50)?);

    if let Some(items_val) = args.get("items") {
        let items: Vec<PhraseCount> = serde_json::from_value(items_val.clone())
            .map_err(|e| WordstatError::Validation(format!("Некорректный формат items: {e}")))?;
        let base_phrase = opt_str(args, "basePhrase")
            .or_else(|| opt_str(args, "phrase"))
            .unwrap_or("");
        let clusters = cluster_phrases(&items, base_phrase, max_clusters);
        let structured = json!({
            "basePhrase": base_phrase,
            "clusters": clusters,
            "billing": { "method": "LocalCluster", "costKopecks": 0, "estimatedCostRub": 0.0, "cached": true, "apiCalls": 0 },
        });
        let text = serde_json::to_string(&structured)
            .map_err(|e| WordstatError::Transport(e.to_string()))?;
        return Ok((text, structured));
    }

    let phrase = opt_str(args, "phrase")
        .ok_or_else(|| WordstatError::Validation("Передайте items или phrase".to_owned()))?
        .to_owned();
    let num_phrases = opt_u16(args, "numPhrases", 100, 1, 2000)?;
    let region_ids = opt_region_ids(args, "regionIds")?;
    let devices = opt_devices(args, "devices")?;
    let no_cache = opt_bool(args, "noCache", false)?;

    let (resp, billing) = client
        .top_requests(
            &TopRequestsParams {
                phrase: phrase.clone(),
                num_phrases,
                region_ids,
                devices,
            },
            no_cache,
        )
        .await?;
    let base_phrase = opt_str(args, "basePhrase").unwrap_or(&phrase);
    let clusters = cluster_phrases(&resp.results, base_phrase, max_clusters);
    let structured = json!({
        "basePhrase": base_phrase,
        "clusters": clusters,
        "billing": billing,
        "budget": budget_snapshot(client),
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

async fn handle_demand_report(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let phrase = opt_str(args, "phrase")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| WordstatError::Validation("phrase обязателен".to_owned()))?
        .to_owned();
    let opts = DemandReportOptions {
        phrase,
        region_ids: opt_region_ids(args, "regionIds")?,
        devices: opt_devices(args, "devices")?,
        num_phrases: opt_u16(args, "numPhrases", 100, 1, 2000)?,
        include_dynamics: opt_bool(args, "includeDynamics", true)?,
        include_regions: opt_bool(args, "includeRegions", true)?,
        include_exact: opt_bool(args, "includeExact", false)?,
        include_devices: opt_bool(args, "includeDevices", false)?,
        months: opt_u16(args, "months", 24, 1, 36)?,
        exclude_tokens: opt_string_list(args, "excludeTokens")?,
        no_cache: opt_bool(args, "noCache", false)?,
    };

    let report = build_demand_report(client, &opts).await?;
    let markdown = render_report_markdown(&report);
    let mut structured =
        serde_json::to_value(&report).map_err(|e| WordstatError::Transport(e.to_string()))?;
    if let Some(obj) = structured.as_object_mut() {
        obj.insert("budget".into(), budget_snapshot(client));
    }
    Ok((markdown, structured))
}

async fn handle_compare_phrases(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let phrases = extract_phrases(args)?;
    let opts = CompareOptions {
        phrases,
        region_ids: opt_region_ids(args, "regionIds")?,
        devices: opt_devices(args, "devices")?,
        include_dynamics: opt_bool(args, "includeDynamics", false)?,
        months: opt_u16(args, "months", 12, 1, 36)?,
        include_exact: opt_bool(args, "includeExact", false)?,
        no_cache: opt_bool(args, "noCache", false)?,
    };
    let report = build_compare_report(client, &opts).await?;
    let markdown = render_compare_markdown(&report);
    let mut structured =
        serde_json::to_value(&report).map_err(|e| WordstatError::Transport(e.to_string()))?;
    if let Some(obj) = structured.as_object_mut() {
        obj.insert("budget".into(), budget_snapshot(client));
    }
    Ok((markdown, structured))
}

async fn handle_exact_demand(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let phrase = opt_str(args, "phrase")
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| WordstatError::Validation("phrase обязателен".to_owned()))?
        .to_owned();
    let region_ids = opt_region_ids(args, "regionIds")?;
    let devices = opt_devices(args, "devices")?;
    let include_devices = opt_bool(args, "includeDevices", false)?;
    let no_cache = opt_bool(args, "noCache", false)?;

    let (tiers, mut steps) =
        fetch_frequency_tiers(client, &phrase, &region_ids, &devices, no_cache).await?;
    let device_split = if include_devices {
        let (split, dev_steps) = fetch_device_split(client, &phrase, &region_ids, no_cache).await?;
        steps.extend(dev_steps);
        Some(split)
    } else {
        None
    };

    let api_calls: u32 = steps.iter().map(|b| b.api_calls).sum();
    let cache_hits: u32 = steps.iter().filter(|b| b.cached).count() as u32;
    let total_cost_kopecks: i64 = steps.iter().map(|b| b.cost_kopecks).sum();
    let structured = json!({
        "frequencyTiers": tiers,
        "deviceSplit": device_split,
        "billing": {
            "apiCalls": api_calls,
            "cacheHits": cache_hits,
            "totalCostKopecks": total_cost_kopecks,
            "totalCostRub": total_cost_kopecks as f64 / 100.0,
            "steps": steps,
        },
        "budget": budget_snapshot(client),
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

fn handle_validate_phrase(args: &Map<String, Value>) -> Result<(String, Value), WordstatError> {
    let target = opt_str(args, "target").map_or(Ok(PhraseTarget::Top), PhraseTarget::parse)?;

    if let Some(phrase) = opt_str(args, "phrase") {
        let base_override = opt_str(args, "basePhrase");
        if base_override.is_none()
            && !opt_bool(args, "exactWordCount", false)?
            && !opt_bool(args, "fixedWordOrder", false)?
            && opt_string_list(args, "alternatives")?.is_empty()
            && opt_string_list(args, "fixedForms")?.is_empty()
            && opt_string_list(args, "requiredStopWords")?.is_empty()
            && opt_string_list(args, "excludeWords")?.is_empty()
        {
            validate_phrase(phrase, target)?;
            let structured = json!({ "valid": true, "phrase": phrase, "target": target });
            let text = serde_json::to_string(&structured)
                .map_err(|e| WordstatError::Transport(e.to_string()))?;
            return Ok((text, structured));
        }
    }

    let base_phrase = opt_str(args, "basePhrase")
        .or_else(|| opt_str(args, "phrase"))
        .ok_or_else(|| WordstatError::Validation("Укажите phrase или basePhrase".to_owned()))?
        .to_owned();

    let built = build_phrase(BuildPhraseInput {
        base_phrase,
        target: Some(target),
        exact_word_count: opt_bool(args, "exactWordCount", false)?,
        fixed_word_order: opt_bool(args, "fixedWordOrder", false)?,
        alternatives: opt_string_list(args, "alternatives")?,
        fixed_forms: opt_string_list(args, "fixedForms")?,
        required_stop_words: opt_string_list(args, "requiredStopWords")?,
        exclude_words: opt_string_list(args, "excludeWords")?,
    })?;
    let structured =
        serde_json::to_value(&built).map_err(|e| WordstatError::Transport(e.to_string()))?;
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

async fn handle_raw_request(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let path = opt_str(args, "path")
        .ok_or_else(|| WordstatError::Validation("path обязателен".to_owned()))?;
    if let Some(method) = opt_str(args, "method")
        && !method.eq_ignore_ascii_case("POST")
    {
        return Err(WordstatError::Validation(
            "Поддерживается только HTTP-метод POST".to_owned(),
        ));
    }
    let body = args.get("body").cloned();
    let no_cache = opt_bool(args, "noCache", false)?;

    let (data, billing) = client.raw_request(path, body, no_cache).await?;
    let structured = json!({
        "data": data,
        "billing": billing,
        "budget": budget_snapshot(client),
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

fn handle_service_status(client: &WordstatClient) -> Result<(String, Value), WordstatError> {
    let cfg = client.config();
    let cache = client.store().cache_stats()?;
    let budget = client
        .store()
        .budget_status(cfg.folder_id.as_deref(), cfg.budget)?;

    let structured = json!({
        "config": cfg.redacted_status(),
        "cache": cache,
        "budget": budget,
    });
    let text =
        serde_json::to_string(&structured).map_err(|e| WordstatError::Transport(e.to_string()))?;
    Ok((text, structured))
}

fn extract_phrases(args: &Map<String, Value>) -> Result<Vec<String>, WordstatError> {
    if let Some(arr) = args.get("phrases") {
        let items = arr.as_array().ok_or_else(|| {
            WordstatError::Validation("phrases должен быть массивом строк".to_owned())
        })?;
        if items.is_empty() || items.len() > 100 {
            return Err(WordstatError::Validation(
                "phrases должен содержать от 1 до 100 фраз".to_owned(),
            ));
        }
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let s = item.as_str().ok_or_else(|| {
                WordstatError::Validation("Каждый элемент phrases должен быть строкой".to_owned())
            })?;
            out.push(s.to_owned());
        }
        return Ok(out);
    }

    let phrase = opt_str(args, "phrase")
        .ok_or_else(|| WordstatError::Validation("Требуется phrase или phrases".to_owned()))?;
    Ok(vec![phrase.to_owned()])
}

fn opt_str<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn opt_bool(args: &Map<String, Value>, key: &str, default: bool) -> Result<bool, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(WordstatError::Validation(format!(
            "{key} должен быть boolean"
        ))),
    }
}

fn opt_i64(
    args: &Map<String, Value>,
    key: &str,
    default: i64,
    min: i64,
) -> Result<i64, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => {
            let v = n.as_i64().ok_or_else(|| {
                WordstatError::Validation(format!("{key} должен быть целым числом"))
            })?;
            if v < min {
                return Err(WordstatError::Validation(format!(
                    "{key} должен быть >= {min}"
                )));
            }
            Ok(v)
        }
        Some(_) => Err(WordstatError::Validation(format!(
            "{key} должен быть целым числом"
        ))),
    }
}

fn opt_u16(
    args: &Map<String, Value>,
    key: &str,
    default: u16,
    min: u16,
    max: u16,
) -> Result<u16, WordstatError> {
    let raw = opt_i64(args, key, i64::from(default), i64::from(min))?;
    if raw > i64::from(max) {
        return Err(WordstatError::Validation(format!(
            "{key} должен быть в диапазоне {min}..={max}"
        )));
    }
    Ok(u16::try_from(raw).unwrap_or(default))
}

fn opt_region_ids(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => parse_region_ids_json(arr),
        Some(_) => Err(WordstatError::Validation(format!(
            "{key} должен быть массивом ID регионов"
        ))),
    }
}

fn opt_devices(args: &Map<String, Value>, key: &str) -> Result<Vec<Device>, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            let mut seen = HashSet::new();
            for item in arr {
                let s = item.as_str().ok_or_else(|| {
                    WordstatError::Validation("Элемент devices должен быть строкой".to_owned())
                })?;
                let d: Device = s.parse()?;
                if !seen.insert(d) {
                    return Err(WordstatError::Validation(format!(
                        "Дубликат устройства '{}'",
                        d.short_name()
                    )));
                }
                out.push(d);
            }
            if out.len() > 3 {
                return Err(WordstatError::Validation(
                    "devices допускает не более 3 элементов".to_owned(),
                ));
            }
            Ok(out)
        }
        Some(_) => Err(WordstatError::Validation(format!(
            "{key} должен быть массивом строк"
        ))),
    }
}

fn opt_string_list(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item.as_str().ok_or_else(|| {
                    WordstatError::Validation(format!("Элемент {key} должен быть строкой"))
                })?;
                if !s.trim().is_empty() {
                    out.push(s.trim().to_owned());
                }
            }
            Ok(out)
        }
        Some(_) => Err(WordstatError::Validation(format!(
            "{key} должен быть массивом строк"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_ref(val: &Value) -> bool {
        match val {
            Value::Object(map) => map.contains_key("$ref") || map.values().any(has_ref),
            Value::Array(arr) => arr.iter().any(has_ref),
            _ => false,
        }
    }

    #[test]
    fn all_tool_schemas_are_flat_inlined_and_annotated() {
        let payload = list_tools();
        let tools = payload["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 12);

        for tool in tools {
            let name = tool["name"].as_str().expect("name");
            assert!(
                !has_ref(&tool["inputSchema"]),
                "{name} schema must not contain $ref"
            );
            let ann = &tool["annotations"];
            assert_eq!(
                ann["readOnlyHint"],
                Value::Bool(true),
                "{name} readOnlyHint"
            );
            assert_eq!(
                ann["destructiveHint"],
                Value::Bool(false),
                "{name} destructiveHint"
            );
            assert_eq!(
                ann["idempotentHint"],
                Value::Bool(true),
                "{name} idempotentHint"
            );
            assert!(ann["openWorldHint"].is_boolean(), "{name} openWorldHint");
        }
    }

    #[tokio::test]
    async fn validates_all_tool_argument_edge_and_error_cases() {
        use crate::config::Config;
        use crate::rate_limit::{SlidingWindowLimiter, SystemClock};
        use crate::store::StateStore;
        use std::collections::HashMap;
        use std::sync::Arc;

        let cfg = Config::load_or_degraded(&HashMap::new());
        let clock = Arc::new(SystemClock);
        let store = Arc::new(StateStore::open_in_memory(clock.clone()).expect("mem"));
        let limiter = Arc::new(SlidingWindowLimiter::new(10, 100, clock.clone()));
        let client = WordstatClient::with_parts(cfg, store, limiter, clock).expect("cli");

        let bad_cases = vec![
            ("top_requests", json!({})),
            ("top_requests", json!({"phrases": "not-array"})),
            ("top_requests", json!({"phrases": []})),
            ("top_requests", json!({"phrases": [123]})),
            ("top_requests", json!({"phrase": "x", "numPhrases": 0})),
            ("top_requests", json!({"phrase": "x", "numPhrases": 2001})),
            ("top_requests", json!({"phrase": "x", "numPhrases": "ten"})),
            ("top_requests", json!({"phrase": "x", "analyze": "yes"})),
            ("top_requests", json!({"phrase": "x", "minCount": -1})),
            ("top_requests", json!({"phrase": "x", "regionIds": "213"})),
            ("top_requests", json!({"phrase": "x", "devices": "phone"})),
            ("top_requests", json!({"phrase": "x", "devices": [1]})),
            (
                "top_requests",
                json!({"phrase": "x", "devices": ["phone", "phone"]}),
            ),
            (
                "top_requests",
                json!({"phrase": "x", "devices": ["all", "desktop", "phone", "tablet"]}),
            ),
            (
                "top_requests",
                json!({"phrase": "x", "excludeTokens": "bad"}),
            ),
            ("top_requests", json!({"phrase": "x", "excludeTokens": [1]})),
            ("find_region", json!({})),
            ("region_tree", json!({"regionId": true})),
            ("region_tree", json!({"regionId": 0})),
            ("cluster_phrases", json!({})),
            ("cluster_phrases", json!({"items": "bad"})),
            ("demand_report", json!({})),
            ("compare_phrases", json!({})),
            ("compare_phrases", json!({"phrases": ["одна"]})),
            ("exact_demand", json!({})),
            ("validate_phrase", json!({})),
            ("raw_request", json!({})),
        ];

        for (name, args) in bad_cases {
            let res = call_tool(&client, name, args).await.expect("tool error");
            assert_eq!(res["isError"], true, "{name} should return isError");
        }
        assert!(call_tool(&client, "no_such_tool", json!({})).await.is_err());
    }
}
