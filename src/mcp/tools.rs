// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Typed MCP tool registry, flat inlined JSON Schemas, and handlers.

use serde_json::{Map, Value, json};

use crate::analytics::{
    AnalyzeOptions, analyze_dynamics, analyze_top, cluster_phrases, diff_region_snapshots,
    diff_top_snapshots, enrich_regions,
};
use crate::client::{BatchItem, WordstatClient, build_regions_body, build_top_body};
use crate::error::{BudgetPeriod, WordstatError};
use crate::operators::{BuildPhraseInput, PhraseTarget, build_phrase, validate_phrase};
use crate::regions::{RegionIndex, children_of, trim_tree};
use crate::report::{
    CompareOptions, CompareRegionsOptions, DemandReportOptions, build_compare_regions_report,
    build_compare_report, build_demand_report, fetch_device_split,
    fetch_frequency_tiers_with_options, render_compare_markdown, render_report_markdown,
};
use crate::store::StateStore;
use crate::types::{
    Device, DynamicsParams, Period, PhraseCount, RegionMode, RegionsApiResponse, RegionsParams,
    TopRequestsApiResponse, TopRequestsParams, parse_region_id_str, parse_region_ids_json,
    validate_devices,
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
                "description": "Спрос по фразе (или батчу фраз) за последние 30 дней: популярные запросы (results), ассоциации (associations) и totalCount. По умолчанию (analyze=true) также возвращает разметку интента, адресуемый спрос без мусора и список минус-слов. Когда использовать: сбор фраз, проверка базовой частотности и поиск минус-слов; не используйте для истории по месяцам (вызывайте dynamics) или географии (regions).",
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
                        "dedupeOrder": { "type": "boolean", "default": false, "description": "Схлопывать перестановки слов (неявные дубли: «купить кофе» = «кофе купить»)." },
                        "includeAssociations": { "type": "boolean", "default": true, "description": "Включать ли ассоциации в ответ." },
                        "excludeTokens": { "type": "array", "items": { "type": "string" }, "description": "Дополнительные стоп-слова, помечаемые как шум." },
                        "brandTokens": { "type": "array", "items": { "type": "string" }, "description": "Брендовые слова (помечаются как navigational)." },
                        "returnLimit": { "type": "integer", "minimum": 1, "maximum": 2000, "description": "Максимум фраз в возвращаемом ответе (анализ строится по всему numPhrases, затем списки усекаются для экономии контекста)." },
                        "noCache": { "type": "boolean", "default": false, "description": "Игнорировать SQLite-кэш и запросить свежие данные." }
                    }
                }
            },
            {
                "name": "dynamics",
                "title": "Динамика спроса во времени",
                "description": "Дневная, недельная и месячная история спроса {date, count, share}. Поддерживает YYYY-MM-DD, RFC3339 и относительные даты (-24m, -12w, -30d), автовыравнивание границ, а при analyze=true возвращает structuredVerdict (label, confidence, reasons), momChangePct и YoY. Оператор допускается только `+`. Когда использовать: оценка тренда, роста и сезонности; не используйте для списка похожих запросов (top_requests) или распределения по городам (regions).",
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
                        "includePoints": { "type": "boolean", "description": "Возвращать ли массив точек points (по умолчанию включается при <= 36 точках и опускается при > 36 для экономии контекста)." },
                        "noCache": { "type": "boolean", "default": false, "description": "Обойти локальный кэш." }
                    }
                }
            },
            {
                "name": "regions",
                "title": "Распределение спроса по регионам",
                "description": "Географическое распределение спроса за 30 дней: count, share и affinityIndex (>100 — интерес выше среднего). Поддерживает devices, фильтрацию по ветке дерева и обогащение именами (includeNames=true). Когда использовать: поиск приоритетных городов и локального интереса; не используйте для поиска числовых ID регионов (find_region / region_tree) или тренда во времени (dynamics).",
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
                        "withinRegion": { "type": "string", "minLength": 1, "description": "Ограничить выдачу дочерними городами/регионами внутри региона по названию или ID (например «Московская область» или «1»; 0 ₽ оффлайн-фильтр по дереву)." },
                        "includeNames": { "type": "boolean", "default": true, "description": "Подставлять названия и пути регионов из кэшированного справочника." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 20, "description": "Сколько топовых регионов вернуть." },
                        "noCache": { "type": "boolean", "default": false, "description": "Обойти локальный кэш." }
                    }
                }
            },
            {
                "name": "find_region",
                "title": "Поиск ID региона по названию",
                "description": "Бесплатный поиск ID регионов Вордстата по названию или подстроке (с нормализацией ё/е). Вызывайте перед top_requests или dynamics, если регион задан словом; не используйте для замера спроса — для замеров вызывайте top_requests или regions.",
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
                "description": "Бесплатный просмотр иерархии регионов с ограничением глубины или дочерних узлов конкретного regionId. Когда использовать: просмотр дерева или вложенных регионов; для быстрого поиска ID по названию вызывайте find_region, а для замера спроса — top_requests или regions.",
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
                "description": "Группирует фразы по доминирующим модификаторам в черновик групп объявлений с заголовками, доминирующим интентом (dominantIntent) и типом посадочной страницы (suggestedPageType). При передаче items работает полностью оффлайн без расхода квоты. Не используйте как замену комплексного отчёта со спросом и регионами — для этого вызывайте demand_report.",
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
                "description": "Собирает единый консультационный отчёт: топ и адресуемый спрос, смежный спрос (associations), минус-слова, кластеры, 24м сезонность/YoY, регионы и Mermaid-графики + опционально матрёшка частотности и сплит устройств. Когда нужно просто сравнить 2–20 фраз или городов без полного отчёта, дешевле вызвать compare_phrases.",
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
                "title": "Сравнение фраз, брендов и регионов (Share of Search)",
                "description": "Сравнивает 2–20 фраз/конкурентов ИЛИ одну фразу в 2–20 регионах раздельно (phrase + compareRegions): Share of Search (%), лидер, YoY и точная частотность \"!\" + Mermaid-график. Для глубокого аудита одной ниши с кластерами и минус-словами вызывайте demand_report.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "phrases": {
                            "type": "array",
                            "minItems": 2,
                            "maxItems": 20,
                            "items": { "type": "string", "minLength": 1, "maxLength": 400 },
                            "description": "От 2 до 20 фраз или названий брендов для сравнения."
                        },
                        "phrase": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": 400,
                            "description": "Одна фраза для раздельного сравнения между регионами из compareRegions."
                        },
                        "compareRegions": {
                            "type": "array",
                            "minItems": 2,
                            "maxItems": 20,
                            "items": {
                                "anyOf": [
                                    { "type": "integer", "minimum": 1 },
                                    { "type": "string", "pattern": "^\\d+$" }
                                ]
                            },
                            "description": "От 2 до 20 ID регионов для сравнения одной фразы по каждому региону отдельно."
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
                "name": "demand_diff",
                "title": "Сравнение с прошлым снимком спроса (diff)",
                "description": "Сравнивает два последних сохранённых в SQLite снимка (topRequests или regions): новые, выбывшие, выросшие и упавшие запросы или регионы. По умолчанию (refresh=false) стоит 0 ₽. Не используйте при самом первом замере без истории снимков (или передайте refresh=true после предыдущего запроса).",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["phrase"],
                    "properties": {
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Целевая поисковая фраза." },
                        "mode": { "type": "string", "enum": ["top", "regions"], "default": "top", "description": "Режим сравнения снимков: top (фразы) или regions (география)." },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "numPhrases": { "type": "integer", "minimum": 1, "maximum": 2000, "default": 50, "description": "Глубина топа для mode=top (должна совпадать с исходным снимком)." },
                        "regionMode": { "type": "string", "enum": ["all", "cities", "regions"], "default": "all", "description": "Группировка регионов для mode=regions." },
                        "refresh": { "type": "boolean", "default": false, "description": "Если true — запросить свежий снимок в API (noCache) и сравнить с предыдущим; false — сравнить 2 последних локальных снимка за 0 ₽." },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 15, "description": "Максимум строк в каждом списке изменений." }
                    }
                }
            },
            {
                "name": "exact_demand",
                "title": "Матрёшка частотности и сплит устройств",
                "description": "Проверяет раздутие спроса (базовая vs \"фразовая\" vs \"!точная\" и опционально порядок слов \"[!слово]\") и опционально снимает распределение по устройствам (desktop / phone / tablet). Для широкого сбора фраз и минус-слов вызывайте top_requests.",
                "annotations": read_only_annotations(true),
                "inputSchema": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["phrase"],
                    "properties": {
                        "phrase": { "type": "string", "minLength": 1, "maxLength": 400, "description": "Поисковая фраза для проверки срезов." },
                        "regionIds": region_ids_schema(),
                        "devices": devices_schema(),
                        "includeStrictOrder": { "type": "boolean", "default": false, "description": "Добавить 4-й срез с точными формами и фиксированным порядком \"[!слово]\" (+0.02 ₽ без кэша)." },
                        "includeDevices": { "type": "boolean", "default": false, "description": "Также снять сплит desktop / phone / tablet." },
                        "noCache": { "type": "boolean", "default": false }
                    }
                }
            },
            {
                "name": "validate_phrase",
                "title": "Проверка и сборка операторов Вордстата",
                "description": "Локальная (бесплатная) проверка синтаксиса и сборка фразы с операторами !, +, \"\", [], (), |, - с учётом ограничений метода (top, dynamics, regions). Не расходует квоту и не возвращает частотность — для замеров вызывайте top_requests или dynamics.",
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
                "description": "Прямой вызов эндпоинта /v2/wordstat/* (только POST, только в пределах Search API origin и /v2/wordstat/; folderId подставляется автоматически). Используйте только если стандартные типизированные инструменты не покрывают нужный параметр Search API v2.",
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
                "description": "Оффлайн-диагностика: проверка конфигурации, режима авторизации (без секретов), статистики SQLite-кэша и расходов за 1ч/24ч. Вызывайте перед серией платных запросов для проверки лимитов; работает бесплатно (0 ₽).",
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
        "top_requests" => Box::pin(handle_top_requests(client, &map)).await,
        "dynamics" => Box::pin(handle_dynamics(client, &map)).await,
        "regions" => Box::pin(handle_regions(client, &map)).await,
        "find_region" => Box::pin(handle_find_region(client, &map)).await,
        "region_tree" => Box::pin(handle_region_tree(client, &map)).await,
        "cluster_phrases" => Box::pin(handle_cluster_phrases(client, &map)).await,
        "demand_report" => Box::pin(handle_demand_report(client, &map)).await,
        "compare_phrases" => Box::pin(handle_compare_phrases(client, &map)).await,
        "demand_diff" => Box::pin(handle_demand_diff(client, &map)).await,
        "exact_demand" => Box::pin(handle_exact_demand(client, &map)).await,
        "validate_phrase" => handle_validate_phrase(&map),
        "raw_request" => Box::pin(handle_raw_request(client, &map)).await,
        "service_status" => handle_service_status(client),
        _ => return Err(format!("Неизвестный инструмент: {name}")),
    };

    match outcome {
        Ok((text, mut structured)) => {
            if let Value::Object(ref mut obj) = structured {
                obj.entry("ok".to_owned()).or_insert(Value::Bool(true));
                obj.entry("schemaVersion".to_owned()).or_insert(json!(1));
            }
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "structuredContent": structured
            }))
        }
        Err(err) => Ok(tool_error(&err)),
    }
}

fn tool_error(err: &WordstatError) -> Value {
    let mut err_obj = Map::new();
    err_obj.insert("code".into(), Value::String(err.kind().to_owned()));
    err_obj.insert("message".into(), Value::String(err.to_string()));
    if let Some(status) = err.http_status() {
        err_obj.insert("httpStatus".into(), Value::Number(status.into()));
    }
    match err {
        WordstatError::RateLimit {
            retry_after_secs, ..
        } => {
            err_obj.insert(
                "retryAfterSec".into(),
                Value::Number((*retry_after_secs).into()),
            );
        }
        WordstatError::Config { reason, .. } => {
            err_obj.insert("reason".into(), Value::String(reason.as_code().to_owned()));
        }
        WordstatError::BudgetExceeded {
            period,
            spent_kopecks,
            limit_kopecks,
        } => {
            err_obj.insert(
                "budget".into(),
                json!({
                    "period": match period {
                        BudgetPeriod::Hour => "hour",
                        BudgetPeriod::Day => "day",
                    },
                    "spentRub": *spent_kopecks as f64 / 100.0,
                    "limitRub": *limit_kopecks as f64 / 100.0,
                }),
            );
        }
        _ => {}
    }

    json!({
        "isError": true,
        "content": [{ "type": "text", "text": format!("Ошибка: {err}") }],
        "structuredContent": {
            "ok": false,
            "schemaVersion": 1,
            "error": Value::Object(err_obj),
        }
    })
}

fn tool_error_msg(msg: &str) -> Value {
    json!({
        "isError": true,
        "content": [{ "type": "text", "text": format!("Ошибка: {msg}") }],
        "structuredContent": {
            "ok": false,
            "schemaVersion": 1,
            "error": {
                "code": "validation_error",
                "message": msg,
            }
        }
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

struct TopFormatOpts<'a> {
    analyze: bool,
    min_count: i64,
    dedupe: bool,
    dedupe_order: bool,
    exclude_tokens: &'a [String],
    brand_tokens: &'a [String],
    return_limit: Option<usize>,
}

fn format_top_payload_item(
    phrase: &str,
    mut resp: TopRequestsApiResponse,
    opts: &TopFormatOpts<'_>,
) -> Map<String, Value> {
    let mut obj = Map::new();
    obj.insert("phrase".into(), Value::String(phrase.to_owned()));
    obj.insert("totalCount".into(), Value::Number(resp.total_count.into()));

    if opts.analyze {
        let mut analysis = analyze_top(
            &resp,
            &AnalyzeOptions {
                base_phrase: phrase.to_owned(),
                min_count: opts.min_count,
                dedupe: opts.dedupe,
                dedupe_order: opts.dedupe_order,
                exclude_tokens: opts.exclude_tokens.to_vec(),
                brand_tokens: opts.brand_tokens.to_vec(),
            },
        );
        if let Some(lim) = opts.return_limit {
            let clean_total = analysis.clean_phrases.len();
            let truncated = clean_total > lim
                || analysis.noise_phrases.len() > lim
                || analysis.associations.len() > lim;
            analysis.clean_phrases.truncate(lim);
            analysis.noise_phrases.truncate(lim);
            analysis.associations.truncate(lim);
            obj.insert("truncated".into(), Value::Bool(truncated));
            obj.insert(
                "returnedCount".into(),
                Value::Number(analysis.clean_phrases.len().into()),
            );
            obj.insert("totalBeforeLimit".into(), Value::Number(clean_total.into()));
        }
        if let Ok(a_val) = serde_json::to_value(analysis) {
            obj.insert("analysis".into(), a_val);
        }
    } else {
        if let Some(lim) = opts.return_limit {
            let total_before = resp.results.len();
            let truncated = total_before > lim || resp.associations.len() > lim;
            resp.results.truncate(lim);
            resp.associations.truncate(lim);
            obj.insert("truncated".into(), Value::Bool(truncated));
            obj.insert(
                "returnedCount".into(),
                Value::Number(resp.results.len().into()),
            );
            obj.insert(
                "totalBeforeLimit".into(),
                Value::Number(total_before.into()),
            );
        }
        obj.insert(
            "results".into(),
            serde_json::to_value(resp.results).unwrap_or(Value::Null),
        );
        obj.insert(
            "associations".into(),
            serde_json::to_value(resp.associations).unwrap_or(Value::Null),
        );
    }
    obj
}

fn format_dynamics_item(
    phrase: &str,
    period: Period,
    range: crate::dates::ResolvedDateRange,
    resp: crate::types::DynamicsApiResponse,
    analyze: bool,
    include_points_opt: Option<bool>,
) -> Map<String, Value> {
    let point_count = resp.results.len();
    let include_points = include_points_opt.unwrap_or(point_count <= 36);
    let points_truncated = !include_points && point_count > 0;
    let analysis = analyze.then(|| analyze_dynamics(&resp.results, period));

    let mut obj = Map::new();
    obj.insert("phrase".into(), Value::String(phrase.to_owned()));
    obj.insert(
        "period".into(),
        Value::String(period.short_name().to_owned()),
    );
    obj.insert(
        "range".into(),
        serde_json::to_value(range).unwrap_or(Value::Null),
    );
    obj.insert("pointCount".into(), Value::Number(point_count.into()));
    obj.insert("pointsTruncated".into(), Value::Bool(points_truncated));
    if include_points {
        obj.insert(
            "points".into(),
            serde_json::to_value(resp.results).unwrap_or(Value::Null),
        );
    }
    obj.insert(
        "analysis".into(),
        serde_json::to_value(analysis).unwrap_or(Value::Null),
    );
    obj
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
    let dedupe_order = opt_bool(args, "dedupeOrder", false)?;
    let include_associations = opt_bool(args, "includeAssociations", true)?;
    let exclude_tokens = opt_string_list(args, "excludeTokens")?;
    let brand_tokens = opt_string_list(args, "brandTokens")?;
    let return_limit = opt_optional_u16(args, "returnLimit", 1, 2000)?.map(usize::from);
    let no_cache = opt_bool(args, "noCache", false)?;

    let template = TopRequestsParams {
        phrase: phrases[0].clone(),
        num_phrases,
        region_ids,
        devices,
    };

    let fmt_opts = TopFormatOpts {
        analyze,
        min_count,
        dedupe,
        dedupe_order,
        exclude_tokens: &exclude_tokens,
        brand_tokens: &brand_tokens,
        return_limit,
    };

    if phrases.len() == 1 {
        let (mut resp, billing) = client.top_requests(&template, no_cache).await?;
        if !include_associations {
            resp.associations.clear();
        }
        let mut obj = format_top_payload_item(&template.phrase, resp, &fmt_opts);
        obj.insert(
            "billing".into(),
            serde_json::to_value(billing).unwrap_or(Value::Null),
        );
        obj.insert("budget".into(), budget_snapshot(client));
        let structured = Value::Object(obj);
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
                let mut obj = format_top_payload_item(&item.phrase, resp, &fmt_opts);
                obj.insert(
                    "billing".into(),
                    serde_json::to_value(item.billing).unwrap_or(Value::Null),
                );
                Value::Object(obj)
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
    let include_points = opt_optional_bool(args, "includePoints")?;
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
        let mut obj = format_dynamics_item(
            &template.phrase,
            period,
            range,
            resp,
            analyze,
            include_points,
        );
        obj.insert(
            "billing".into(),
            serde_json::to_value(billing).unwrap_or(Value::Null),
        );
        obj.insert("budget".into(), budget_snapshot(client));
        let structured = Value::Object(obj);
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
                let mut obj = format_dynamics_item(
                    &item.phrase,
                    period,
                    range,
                    resp,
                    analyze,
                    include_points,
                );
                obj.insert(
                    "billing".into(),
                    serde_json::to_value(item.billing).unwrap_or(Value::Null),
                );
                Value::Object(obj)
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
    let mut filter_region_ids = opt_region_ids(args, "filterRegionIds")?;
    let within_region_raw = match args.get("withinRegion") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err(WordstatError::Validation(
                    "withinRegion не должен быть пустым".to_owned(),
                ));
            }
            Some(trimmed.to_owned())
        }
        Some(_) => {
            return Err(WordstatError::Validation(
                "withinRegion должен быть строкой с названием или ID региона".to_owned(),
            ));
        }
    };
    let include_names = opt_bool(args, "includeNames", true)?;
    let limit = usize::from(opt_u16(args, "limit", 20, 1, 200)?);
    let no_cache = opt_bool(args, "noCache", false)?;

    let (tree, index) =
        if include_names || !filter_region_ids.is_empty() || within_region_raw.is_some() {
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
    let resolved_within = match within_region_raw.as_deref() {
        Some(raw) => {
            let (id, label) = resolve_within_region_in_index(raw, &index)?;
            if !filter_region_ids.contains(&id) {
                filter_region_ids.push(id.clone());
            }
            Some((id, label))
        }
        None => None,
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
        let mut structured = json!({
            "phrase": template.phrase,
            "regionMode": region_mode.short_name(),
            "regions": enriched.top_by_volume,
            "topByAffinity": enriched.top_by_affinity,
            "totalRows": enriched.total_rows,
            "billing": billing,
            "budget": budget_snapshot(client),
        });
        if let (Some((id, label)), Some(obj)) = (&resolved_within, structured.as_object_mut()) {
            obj.insert("withinRegion".into(), json!({ "id": id, "label": label }));
        }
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
    let mut structured = json!({
        "items": structured_items,
        "total": structured_items.len(),
        "billing": batch_billing,
        "budget": budget_snapshot(client),
    });
    if let (Some((id, label)), Some(obj)) = (&resolved_within, structured.as_object_mut()) {
        obj.insert("withinRegion".into(), json!({ "id": id, "label": label }));
    }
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
    let devices = opt_devices(args, "devices")?;
    let include_dynamics = opt_bool(args, "includeDynamics", false)?;
    let months = opt_u16(args, "months", 12, 1, 36)?;
    let include_exact = opt_bool(args, "includeExact", false)?;
    let no_cache = opt_bool(args, "noCache", false)?;

    let compare_regions = opt_region_ids(args, "compareRegions")?;
    let report = if !compare_regions.is_empty() {
        if !(2..=20).contains(&compare_regions.len()) {
            return Err(WordstatError::Validation(
                "compareRegions должен содержать от 2 до 20 ID регионов".to_owned(),
            ));
        }
        let phrase = opt_str(args, "phrase")
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                WordstatError::Validation(
                    "При передаче compareRegions укажите целевую фразу в phrase".to_owned(),
                )
            })?
            .to_owned();
        let idx = client.region_index(false).await.ok().map(|(i, _)| i);
        let regions: Vec<(String, String)> = compare_regions
            .into_iter()
            .map(|id| {
                let label = idx
                    .as_ref()
                    .and_then(|i| i.get(&id))
                    .map_or_else(|| id.clone(), |rec| format!("{} ({id})", rec.label));
                (id, label)
            })
            .collect();
        build_compare_regions_report(
            client,
            &CompareRegionsOptions {
                phrase,
                regions,
                devices,
                include_dynamics,
                months,
                include_exact,
                no_cache,
            },
        )
        .await?
    } else {
        let phrases = extract_phrases(args)?;
        let opts = CompareOptions {
            phrases,
            region_ids: opt_region_ids(args, "regionIds")?,
            devices,
            include_dynamics,
            months,
            include_exact,
            no_cache,
        };
        build_compare_report(client, &opts).await?
    };

    let markdown = render_compare_markdown(&report);
    let mut structured =
        serde_json::to_value(&report).map_err(|e| WordstatError::Transport(e.to_string()))?;
    if let Some(obj) = structured.as_object_mut() {
        obj.insert("budget".into(), budget_snapshot(client));
    }
    Ok((markdown, structured))
}

async fn handle_demand_diff(
    client: &WordstatClient,
    args: &Map<String, Value>,
) -> Result<(String, Value), WordstatError> {
    let phrase = opt_str(args, "phrase")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| WordstatError::Validation("phrase обязателен".to_owned()))?
        .to_owned();
    let mode = opt_str(args, "mode").unwrap_or("top");
    let region_ids = opt_region_ids(args, "regionIds")?;
    let devices = opt_devices(args, "devices")?;
    let num_phrases = opt_u16(args, "numPhrases", 50, 1, 2000)?;
    let region_mode =
        opt_str(args, "regionMode").map_or(Ok(RegionMode::All), str::parse::<RegionMode>)?;
    let refresh = opt_bool(args, "refresh", false)?;
    let limit = usize::from(opt_u16(args, "limit", 15, 1, 100)?);

    let zero_billing = json!({
        "method": "LocalSnapshotDiff",
        "costKopecks": 0,
        "estimatedCostRub": 0.0,
        "cached": true,
        "apiCalls": 0,
    });

    match mode {
        "top" => {
            let params = TopRequestsParams {
                phrase: phrase.clone(),
                num_phrases,
                region_ids,
                devices,
            };
            let body = build_top_body(&params)?;
            let cache_key = StateStore::canonical_cache_key("v2/wordstat/topRequests", &body);
            let billing = if refresh {
                let (_, b) = client.top_requests(&params, true).await?;
                serde_json::to_value(b).unwrap_or(zero_billing)
            } else {
                zero_billing
            };
            let pair = client.store().snapshots_latest_pair(&cache_key)?;
            if pair.len() < 2 {
                return Err(WordstatError::Validation(format!(
                    "Недостаточно сохранённых снимков для diff по «{phrase}» (найдено {}, нужно минимум 2). Выполните повторный запрос с refresh=true.",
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
            let text = diff.verdict.clone();
            let structured = json!({
                "mode": "top",
                "diff": diff,
                "billing": billing,
                "budget": budget_snapshot(client),
            });
            Ok((text, structured))
        }
        "regions" => {
            let params = RegionsParams {
                phrase: phrase.clone(),
                region_mode,
                devices,
            };
            let body = build_regions_body(&params)?;
            let cache_key = StateStore::canonical_cache_key("v2/wordstat/regions", &body);
            let billing = if refresh {
                let (_, b) = client.regions(&params, true).await?;
                serde_json::to_value(b).unwrap_or(zero_billing)
            } else {
                zero_billing
            };
            let pair = client.store().snapshots_latest_pair(&cache_key)?;
            if pair.len() < 2 {
                return Err(WordstatError::Validation(format!(
                    "Недостаточно сохранённых снимков регионов для diff по «{phrase}» (найдено {}, нужно минимум 2). Выполните повторный запрос с refresh=true.",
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
            let text = diff.verdict.clone();
            let structured = json!({
                "mode": "regions",
                "diff": diff,
                "billing": billing,
                "budget": budget_snapshot(client),
            });
            Ok((text, structured))
        }
        other => Err(WordstatError::Validation(format!(
            "Неизвестный режим diff '{other}' (ожидается top или regions)"
        ))),
    }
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
    let include_strict_order = opt_bool(args, "includeStrictOrder", false)?;
    let include_devices = opt_bool(args, "includeDevices", false)?;
    let no_cache = opt_bool(args, "noCache", false)?;

    let (tiers, mut steps) = fetch_frequency_tiers_with_options(
        client,
        &phrase,
        &region_ids,
        &devices,
        no_cache,
        include_strict_order,
    )
    .await?;
    let device_split = if include_devices {
        let (split, dev_steps) = fetch_device_split(client, &phrase, &region_ids, no_cache).await?;
        steps.extend(dev_steps);
        Some(split)
    } else {
        None
    };

    let api_calls: u32 = steps.iter().map(|b| b.api_calls).sum();
    let cache_hits: u32 = steps.iter().map(|b| u32::from(b.cached)).sum();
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

fn opt_optional_bool(args: &Map<String, Value>, key: &str) -> Result<Option<bool>, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(WordstatError::Validation(format!(
            "{key} должен быть boolean"
        ))),
    }
}

fn opt_bool(args: &Map<String, Value>, key: &str, default: bool) -> Result<bool, WordstatError> {
    Ok(opt_optional_bool(args, key)?.unwrap_or(default))
}

fn opt_optional_u16(
    args: &Map<String, Value>,
    key: &str,
    min: u16,
    max: u16,
) -> Result<Option<u16>, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => opt_u16(args, key, min, min, max).map(Some),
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

fn resolve_within_region_in_index(
    raw: &str,
    index: &RegionIndex,
) -> Result<(String, String), WordstatError> {
    if raw.bytes().all(|b| b.is_ascii_digit()) {
        let id = parse_region_id_str(raw)?;
        let label = index.name_of(&id).unwrap_or(&id).to_owned();
        return Ok((id, label));
    }
    let matches = index.find(raw, 6);
    if let Some(hit) = matches
        .iter()
        .find(|m| m.match_type == crate::regions::MatchType::Exact)
        .or_else(|| matches.first())
    {
        Ok((hit.id.clone(), hit.label.clone()))
    } else {
        Err(WordstatError::Validation(format!(
            "Регион «{raw}» не найден для withinRegion"
        )))
    }
}

fn opt_devices(args: &Map<String, Value>, key: &str) -> Result<Vec<Device>, WordstatError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item.as_str().ok_or_else(|| {
                    WordstatError::Validation("Элемент devices должен быть строкой".to_owned())
                })?;
                out.push(s.parse::<Device>()?);
            }
            validate_devices(&out)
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
        assert_eq!(tools.len(), 13);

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
            (
                "compare_phrases",
                json!({"phrase": "авто", "compareRegions": ["213"]}),
            ),
            ("compare_phrases", json!({"compareRegions": ["213", "2"]})),
            ("demand_diff", json!({})),
            ("demand_diff", json!({"phrase": "авто", "mode": "bad"})),
            ("exact_demand", json!({})),
            ("regions", json!({"phrase": "x", "withinRegion": 123})),
            ("validate_phrase", json!({})),
            ("raw_request", json!({})),
        ];

        for (name, args) in bad_cases {
            let res = call_tool(&client, name, args).await.expect("tool error");
            assert_eq!(res["isError"], true, "{name} should return isError");
            assert_eq!(res["structuredContent"]["ok"], false);
            assert_eq!(res["structuredContent"]["schemaVersion"], 1);
            assert!(res["structuredContent"]["error"]["code"].is_string());
        }
        assert!(call_tool(&client, "no_such_tool", json!({})).await.is_err());

        let rl_err = tool_error(&WordstatError::RateLimit {
            message: "hour quota".into(),
            retry_after_secs: 42,
        });
        assert_eq!(
            rl_err["structuredContent"]["error"]["code"],
            "rate_limit_error"
        );
        assert_eq!(rl_err["structuredContent"]["error"]["retryAfterSec"], 42);

        let b_err = tool_error(&WordstatError::BudgetExceeded {
            period: BudgetPeriod::Day,
            spent_kopecks: 200,
            limit_kopecks: 100,
        });
        assert_eq!(
            b_err["structuredContent"]["error"]["code"],
            "budget_exceeded"
        );
        assert_eq!(
            b_err["structuredContent"]["error"]["budget"]["period"],
            "day"
        );

        let cfg_err = tool_error(&WordstatError::Config {
            reason: crate::error::ConfigReason::InvalidUrl,
            message: "bad url".into(),
        });
        assert_eq!(
            cfg_err["structuredContent"]["error"]["reason"],
            "invalid_url"
        );

        let reg_diff_err = call_tool(
            &client,
            "demand_diff",
            json!({"phrase": "тест", "mode": "regions"}),
        )
        .await
        .expect("reg diff err");
        assert_eq!(reg_diff_err["isError"], true);
    }
}
