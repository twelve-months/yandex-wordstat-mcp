---
name: yandex-wordstat-mcp
description: >
  Навык работы с Yandex Wordstat через CLI wordstat и локальный MCP-сервер:
  анализ спроса, динамика, регионы, кластеризация с типом страниц, сравнение брендов,
  сдвиги снимков в SQLite и экспорт SVG/HTML/CSV.
---

# Навык работы с Yandex Wordstat (`wordstat`)

Используйте этот файл и специализированные поднавыки в [skills/](skills/wordstat-research/SKILL.md),
чтобы принимать продуктовые, маркетинговые и SEO-решения с минимальным расходом API-квоты.

## Когда какой инструмент выбрать

| Задача | Команда CLI | Инструмент MCP | Ключевые опции и эффекты |
| --- | --- | --- | --- |
| Комплексный спрос и отчёт | `wordstat report` | `demand_report` | `--exact-check`, `--devices-split`, `--svg`, `--html` |
| Частотность и топ фраз | `wordstat top` | `top_requests` | `--region`, `--from-json`, `--dedupe-order`, `fetchedAt`, `-o` |
| Сезонность и тренды | `wordstat dynamics` | `dynamics` | `--period`, `--svg`, `structuredVerdict`, `momChangePct`, `peakYoyChangePct` |
| География и регионы | `wordstat regions` | `regions` | `--mode`, `--within-region` / `withinRegion`, `--from-json`, `affinityIndex` |
| Поиск региона (`ё -> е`) | `wordstat region find` / `tree` | `find_region` / `region_tree` | `0 ₽`, встроенный индекс регионов |
| Кластеры и тип страницы | `wordstat cluster` | `cluster_phrases` | `0 ₽`, `dominantIntent`, `suggestedPageType` |
| Сравнение брендов/городов | `wordstat compare` | `compare_phrases` | `--by-region`, `--with-dynamics`, `--with-exact` |
| Сдвиги между снимками | `wordstat diff` | `demand_diff` | `0 ₽` поверх истории SQLite WAL (`--mode top\|regions`) |
| Точная частотность и устройства | `wordstat exact` / `devices` | `exact_demand` / `demand_report` | `"!"`, порядок `--strict-order` (`"[!...]"`) и `devices` |
| Выгрузка ядра и минус-слов | `wordstat export` | — | CLI-экспорт в UTF-8 BOM CSV и `minus.txt` (`--out`) |
| Проверка бюджета и схемы | `wordstat budget` / `doctor` / `--dry-run` | `service_status` | `0 ₽`, префлайт стоимости в CLI через `--dry-run` |
| Валидация операторов | `wordstat operator validate` / `build` | `validate_phrase` | `0 ₽`, проверка `"!фраза"`, `+`, `-`, `()` |

## Модульные сценарии (`skills/`)

При установке через `npx skills add twelve-months/yandex-wordstat-mcp` подключаются 4 профильных навыка:

- [skills/wordstat-research/SKILL.md](skills/wordstat-research/SKILL.md) — исследование спроса,
  `structuredVerdict`, графики `--svg` и печатный `--html`.
- [skills/wordstat-clustering/SKILL.md](skills/wordstat-clustering/SKILL.md) — семантика,
  `dominantIntent`, `suggestedPageType`, минус-слова и BOM CSV.
- [skills/wordstat-competitors/SKILL.md](skills/wordstat-competitors/SKILL.md) — Share of Search
  и `demand_diff` между снимками.
- [skills/wordstat-regional/SKILL.md](skills/wordstat-regional/SKILL.md) — география,
  `affinityIndex`, `--by-region` и устройства.

## Правила работы и формат ответа

1. Все MCP-ответы имеют единую обёртку `ok` (`true`/`false`) и `schemaVersion: 1`.
2. Перед серией запросов проверяйте бюджет через `service_status` (MCP) или префлайт `--dry-run` (CLI),
   а перед выполнением **больше ~20 живых вызовов API** запрашивайте подтверждение пользователя.
3. Всегда указывайте в ответе регион, устройства, период и дату актуальности (`fetchedAt`);
   никогда не выдумывайте и не экстраполируйте частотности без ответа инструмента.
4. Всегда начинайте аналитический ответ пользователю с блока **«Вердикт и что делать»**:
   практические выводы и следующие шаги ставьте выше таблиц и сырых показателей.
5. Расшифровывайте метрики понятным языком без нераскрытых сокращений (`momChangePct`,
   `yoyChangePct`, `affinityIndex`).
6. Для экспорта графиков и отчётов используйте `--svg`, `--html` (включает словарь метрик,
   интерактивный оффлайн-калькулятор воронки и графики `charts-rs`) и `-o`; аргумент `auto` или путь
   к папке создаёт имя `YYYY-MM-DD_<фраза>_<регион>_<тип>.<ext>` без перезаписи.
7. Пакетные задания подавайте через `--from-json` — произвольное поле `input` возвращается вместе с результатом.
8. Никогда не выводите и не логируйте значения `WORDSTAT_API_KEY`, `WORDSTAT_IAM_TOKEN` и `WORDSTAT_FOLDER_ID`.
