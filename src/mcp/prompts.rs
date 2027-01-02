// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! MCP consultation prompts guiding agents on Wordstat analysis and reporting.

use serde_json::{Map, Value, json};

use crate::error::WordstatError;

/// Returns `prompts/list` payload.
#[must_use]
pub fn list_prompts() -> Value {
    json!({
        "prompts": [
            {
                "name": "consult_demand",
                "title": "Консультация по спросу и отчёт",
                "description": "Полный аудит спроса: объём, очищенный адресуемый спрос, минус-слова, сезонность 24м и география.",
                "arguments": [
                    { "name": "phrase", "description": "Базовая поисковая фраза", "required": true },
                    { "name": "region", "description": "Город или регион (например, Москва)", "required": false },
                    { "name": "goal", "description": "Цель бизнеса (контекст, SEO, запуск ниши)", "required": false }
                ]
            },
            {
                "name": "semantic_core",
                "title": "Сбор и кластеризация семантики",
                "description": "Подбор ключевых фраз, разметка интента, кластеры для групп объявлений и минус-слова.",
                "arguments": [
                    { "name": "phrase", "description": "Целевая фраза", "required": true },
                    { "name": "region", "description": "Регион (по умолчанию все)", "required": false },
                    { "name": "exclude", "description": "Дополнительные стоп-слова через запятую", "required": false }
                ]
            },
            {
                "name": "seasonality_audit",
                "title": "Аудит сезонности и тренда",
                "description": "Анализ пиков, спадов и YoY-динамики для планирования бюджетов.",
                "arguments": [
                    { "name": "phrase", "description": "Фраза для динамики (допускается только оператор +)", "required": true },
                    { "name": "months", "description": "Глубина истории в месяцах (по умолчанию 24)", "required": false }
                ]
            },
            {
                "name": "competitor_compare",
                "title": "Сравнение брендов, фраз и регионов (Share of Search)",
                "description": "Сравнение 2–20 фраз или одной фразы по разным регионам через compareRegions: доли спроса, годовая динамика YoY и график Mermaid.",
                "arguments": [
                    { "name": "phrases", "description": "Список фраз/брендов через запятую (или 1 фраза при compareRegions)", "required": true },
                    { "name": "region", "description": "Город или регион (по умолчанию все)", "required": false },
                    { "name": "months", "description": "Глубина истории в месяцах (по умолчанию 12)", "required": false }
                ]
            },
            {
                "name": "regional_expansion",
                "title": "Оценка спроса по регионам",
                "description": "Поиск регионов с высоким спросом и высоким affinityIndex (>100%).",
                "arguments": [
                    { "name": "phrase", "description": "Целевая фраза", "required": true },
                    { "name": "regionMode", "description": "Группировка: all, cities или regions", "required": false }
                ]
            }
        ]
    })
}

/// Renders a specific prompt with supplied arguments for `prompts/get`.
pub fn get_prompt(name: &str, args: Option<&Map<String, Value>>) -> Result<Value, WordstatError> {
    let arg = |key: &str| -> Option<String> {
        args.and_then(|m| m.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };

    if name == "competitor_compare" {
        let list = arg("phrases").or_else(|| arg("phrase")).ok_or_else(|| {
            WordstatError::Validation(
                "Промпт 'competitor_compare' требует непустой аргумент phrases".to_owned(),
            )
        })?;
        let region = arg("region").unwrap_or_else(|| "вся выдача".to_owned());
        let months = arg("months").unwrap_or_else(|| "12".to_owned());
        return Ok(json!({
            "description": "Сравнение фраз, брендов и регионов (Share of Search)",
            "messages": [{
                "role": "user",
                "content": {
                    "type": "text",
                    "text": format!(
                        "Сравни спрос по списку «{list}» (регион: {region}, период: {months}м).\n\
                         1. Разбей список на массив строк (или при сравнении одной фразы по городам используй параметр `compareRegions` в `compare_phrases`). При заданном регионе найди ID через `find_region`.\n\
                         2. Вызови `compare_phrases` с `includeDynamics=true`, `months={months}`.\n\
                         3. Покажи таблицу Share of Search (%), лидера, самый растущий запрос по YoY и график."
                    )
                }
            }]
        }));
    }

    let phrase = arg("phrase").ok_or_else(|| {
        WordstatError::Validation(format!("Промпт '{name}' требует непустой аргумент phrase"))
    })?;

    let (description, prompt_text) = match name {
        "consult_demand" => {
            let region = arg("region").unwrap_or_else(|| "не указан (вся выдача)".to_owned());
            let goal = arg("goal").unwrap_or_else(|| "оценка ниши и медиаплан".to_owned());
            (
                "Комплексная консультация по спросу в Яндекс Вордстате",
                format!(
                    "Оцени спрос по фразе «{phrase}» (регион: {region}, цель: {goal}).\n\
                     1. Если указан регион, сначала найди его ID через `find_region`.\n\
                     2. Вызови `demand_report` (включает топ-100 с разметкой шума, кластеры с `dominantIntent` и `suggestedPageType`, 24м динамику с `structuredVerdict`/`momChangePct` и регионы). Для экономии контекста в отдельных вызовах используй `returnLimit` в `top_requests` и `includePoints=false` в `dynamics`, а для сравнения с предыдущим замером — `demand_diff`.\n\
                     3. Начни ответ с главного вердикта и 1–3 конкретных шагов «Что делать» (при первом упоминании числа кратко поясняй его смысл: например, «12 000 показов/мес»); затем дай таблицу KPI, карту кластеров (кластер → тип страницы), минус-слова, сезонность и географию.\n\
                     4. Не выдумывай ID регионов; для точных форм учитывай операторы Вордстата (`!`, `+`, `\"\"`, `[]`)."
                ),
            )
        }
        "semantic_core" => {
            let region = arg("region").unwrap_or_else(|| "вся выдача".to_owned());
            let exclude = arg("exclude").unwrap_or_else(|| "нет".to_owned());
            (
                "Сбор семантического ядра и минус-слов",
                format!(
                    "Собери семантику для «{phrase}» (регион: {region}, доп. исключения: {exclude}).\n\
                     1. Определи ID региона через `find_region` (если задан).\n\
                     2. Вызови `top_requests` с `numPhrases=200` и `analyze=true`.\n\
                     3. Передай очищенные фразы в `cluster_phrases` (через `items`, за 0 ₽) — инструмент вернёт `dominantIntent` и `suggestedPageType` для распределения по страницам.\n\
                     4. Начни с «Что делать»: какие 1–3 страницы создать/усилить первыми, затем дай карту кластеров (кластер → интент → тип страницы) и отдельный блок минус-слов."
                ),
            )
        }
        "seasonality_audit" => {
            let months = arg("months").unwrap_or_else(|| "24".to_owned());
            (
                "Аудит сезонности и годового тренда",
                format!(
                    "Оцени сезонность фразы «{phrase}» за последние {months} месяцев.\n\
                     1. При необходимости очисти операторы через `validate_phrase` с `target=dynamics` (допустим только `+`).\n\
                     2. Вызови `dynamics` с `period=monthly`, `fromDate=-{months}m`, `analyze=true`.\n\
                     3. Начни с вердикта (`structuredVerdict`: label, confidence, reasons) и шагов «Что делать», затем укажи пик, спад, коэффициент сезонности (max/min), `momChangePct` и YoY."
                ),
            )
        }
        "regional_expansion" => {
            let mode = arg("regionMode").unwrap_or_else(|| "cities".to_owned());
            (
                "Региональный спрос и поиск перспективных гео",
                format!(
                    "Оцени географию спроса для «{phrase}» (режим: {mode}).\n\
                     1. Вызови `regions` с `regionMode={mode}`, `includeNames=true`, `limit=30`.\n\
                     2. Раздели вывод на две таблицы: лидеры по абсолютному объёму (`count`) и недооценённые точки роста с максимальным `affinityIndex > 100`.\n\
                     3. При необходимости сравни несколько отобранных городов по объёму и YoY через `compare_phrases` с `compareRegions`.\n\
                     4. Дай рекомендации, в каких регионах выделить отдельные кампании."
                ),
            )
        }
        _ => {
            return Err(WordstatError::Validation(format!(
                "Неизвестный промпт: {name}"
            )));
        }
    };

    Ok(json!({
        "description": description,
        "messages": [{
            "role": "user",
            "content": {
                "type": "text",
                "text": prompt_text
            }
        }]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_renders_all_prompts() {
        let list = list_prompts();
        let prompts = list["prompts"].as_array().expect("prompts");
        assert_eq!(prompts.len(), 5);

        let mut args = Map::new();
        args.insert("phrase".into(), Value::String("ремонт кофемашин".into()));
        args.insert("phrases".into(), Value::String("DeLonghi, Jura".into()));
        args.insert("region".into(), Value::String("Москва".into()));

        for name in [
            "consult_demand",
            "semantic_core",
            "seasonality_audit",
            "competitor_compare",
            "regional_expansion",
        ] {
            let res = get_prompt(name, Some(&args)).expect("prompt");
            let text = res["messages"][0]["content"]["text"].as_str().expect("txt");
            if name == "competitor_compare" {
                assert!(text.contains("DeLonghi, Jura"));
            } else {
                assert!(text.contains("ремонт кофемашин"));
            }
        }

        assert!(get_prompt("consult_demand", None).is_err());
        assert!(get_prompt("unknown_prompt", Some(&args)).is_err());
    }
}
