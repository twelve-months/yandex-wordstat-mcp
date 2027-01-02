// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Embedded MCP documentation resources for Wordstat operators and metrics.

use serde_json::{Value, json};

/// URI for Wordstat operators guide resource.
pub const OPERATORS_URI: &str = "wordstat://guide/operators";
/// URI for Wordstat metrics and cost guide resource.
pub const METRICS_URI: &str = "wordstat://guide/metrics";

const OPERATORS_GUIDE: &str = "\
# Операторы Яндекс Вордстата

| Оператор | Назначение | Пример | Где работает |
| --- | --- | --- | --- |
| `!` | Фиксирует точную словоформу (падеж, число) | `купить !собаку` | `top`, `regions` |
| `+` | Принудительно учитывает стоп-слово (предлог/союз) | `работа +из дома` | `top`, `dynamics`, `regions` |
| `\"...\"` | Фиксирует точное число слов без лишних добавок | `\"купить авто\"` | `top`, `regions` |
| `[...]` | Фиксирует порядок слов | `билеты [из москвы в париж]` | `top`, `regions` |
| `(a\\|b)` | Логическое ИЛИ внутри одной фразы | `заказать (суши\\|пиццу)` | `top`, `regions` |
| `-слово` | Исключает запросы со словом | `курс python -бесплатно` | `top`, `regions` |

Ограничение `dynamics`: Search API v2 разрешает ТОЛЬКО `+`. Перед вызовом `dynamics` уберите `!`, `\"`, `[]`, `()`, `|`, `-` или используйте `validate_phrase`.";

const METRICS_GUIDE: &str = "\
# Метрики, аналитика и квоты Вордстата

- `totalCount`: суммарный спрос по всем запросам с фразой за последние 30 дней (`int64`, не равен числу кликов).
- `addressableDemand`: сумма показов очищенных фраз топа без шума (`бесплатно`, `своими руками`, `вакансии`, `реферат`, `б/у`).
- `share` (в `dynamics` / `regions`): доля от всех поисковых запросов Яндекса в периоде или регионе.
- `affinityIndex` (в `regions`): индекс соответствия; `>100` означает интерес выше среднего по стране.
- `seasonalityRatio`: отношение пикового периода к минимальному (`max / min`); `>=2.0` — выраженная сезонность.
- `structuredVerdict` и `momChangePct`: машинный вердикт динамики (`label`: `rising`/`declining`/`seasonal`/`stable`/`insufficient_data`, `confidence`: `high`/`mid`/`low`, `reasons`) и сдвиг за последний шаг (%).
- `dominantIntent` и `suggestedPageType` в `cluster_phrases` / `demand_report`: доминирующий интент кластера и рекомендуемый тип посадочной страницы (`0 ₽`).
- `dedupeOrder` (в `top_requests` / `--dedupe-order`), `includeStrictOrder` (в `exact_demand` / `--strict-order`: срез `\"[!слово]\"`) и `fetchedAt` (UTC время снимка/ответа в `billing.fetchedAt`).
- Единый конверт MCP: каждый ответ содержит `ok: true|false` и `schemaVersion: 1` в `structuredContent`.
- `demand_diff` / `wordstat diff`: сравнение 2 последних снимков `top` или `regions` в SQLite (`0 ₽` оффлайн, до 20 снимков на ключ).
- `compareRegions` / `--by-region`: сравнение одной фразы в разных городах/регионах с долями и YoY.
- Экономия контекста в MCP: передавайте `returnLimit` в `top_requests` и `includePoints=false` в `dynamics` (при `>36` точках массив усекается автоматически).
- Квоты Yandex Cloud Search API v2: 10 RPS, 100 RPH на каталог. Повторы и кэш в SQLite бесплатны.
- Оценка стоимости: `topRequests` ~ 0.02 ₽, `dynamics` ~ 0.02 ₽, `regions` ~ 0.05 ₽, `getRegionsTree` = 0 ₽.";

/// Returns MCP `resources/list` payload.
#[must_use]
pub fn list_resources() -> Value {
    json!({
        "resources": [
            {
                "uri": OPERATORS_URI,
                "name": "wordstat_operators_guide",
                "title": "Справочник операторов Вордстата",
                "description": "Операторы !, +, \"\", [], (), |, - и ограничения эндпоинта dynamics.",
                "mimeType": "text/markdown"
            },
            {
                "uri": METRICS_URI,
                "name": "wordstat_metrics_guide",
                "title": "Метрики, интерпретация и тарифы",
                "description": "Расшифровка totalCount, addressableDemand, affinityIndex, сезонности и лимитов API.",
                "mimeType": "text/markdown"
            }
        ]
    })
}

/// Reads an embedded resource by URI for `resources/read`.
pub fn read_resource(uri: &str) -> Result<Value, String> {
    let text = match uri {
        OPERATORS_URI => OPERATORS_GUIDE,
        METRICS_URI => METRICS_GUIDE,
        _ => return Err(format!("Неизвестный ресурс: {uri}")),
    };
    Ok(json!({
        "contents": [{
            "uri": uri,
            "mimeType": "text/markdown",
            "text": text
        }]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_reads_embedded_resources() {
        let list = list_resources();
        let arr = list["resources"].as_array().expect("arr");
        assert_eq!(arr.len(), 2);

        let ops = read_resource(OPERATORS_URI).expect("ops");
        assert!(
            ops["contents"][0]["text"]
                .as_str()
                .expect("t")
                .contains("dynamics")
        );
        let met = read_resource(METRICS_URI).expect("met");
        assert!(
            met["contents"][0]["text"]
                .as_str()
                .expect("t")
                .contains("affinityIndex")
        );
        assert!(read_resource("wordstat://unknown").is_err());
    }
}
