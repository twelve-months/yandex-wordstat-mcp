<div align="right">
  <strong>Русский</strong> · <a href="README.en.md">English</a>
</div>

<div align="center">
  <img src="site/assets/hero-sculpture-440.png" width="164" height="164" alt="yandex-wordstat-mcp icon" />
  <h1>yandex-wordstat-mcp</h1>
  <p><strong>Быстрый нативный CLI (<code>wordstat</code>) и локальный MCP-сервер на Rust для Яндекс Вордстата (Yandex Cloud Search API v2)</strong></p>
  <p>
    <sub>Старт за 8.0 мс (до 78 раз быстрее Python), кэш в SQLite WAL, лимиты расходов, кривые в терминале, диаграммы Mermaid <code>xychart-beta</code>, сравнение брендов, точная частотность и экспорт для Excel и Директа.</sub>
  </p>
  <hr />
  <p>
    <a href="https://twelve-months.github.io/yandex-wordstat-mcp/"><strong>Сайт проекта</strong></a> · <a href="https://github.com/twelve-months/yandex-wordstat-mcp/releases">Релизы</a> · <a href="CHANGELOG.md">Changelog</a> · <a href="CONTRIBUTING.md">Правила разработки</a> · <a href="SECURITY.md">Безопасность</a> · <a href="CODE_OF_CONDUCT.md">Кодекс поведения</a> · <a href="AGENTS.md">Инструкция ИИ (AGENTS.md)</a> · <a href="SKILL.md">SKILL.md</a> · <a href="skills/wordstat-research/SKILL.md">Skills</a>
  </p>
  <hr />

  <p>
    <a href="https://github.com/twelve-months/yandex-wordstat-mcp/releases"><img src="https://img.shields.io/github/v/release/twelve-months/yandex-wordstat-mcp?display_name=tag&style=flat-square&color=007AFF" alt="Version v0.1.0" /></a>
    <a href="https://github.com/twelve-months/yandex-wordstat-mcp/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/twelve-months/yandex-wordstat-mcp/ci.yml?branch=main&style=flat-square&label=CI" alt="CI Status" /></a>
    <img src="https://img.shields.io/badge/Rust-1.92%2B-DEA584?style=flat-square&logo=rust" alt="Rust 1.92+" />
    <img src="https://img.shields.io/badge/coverage-%E2%89%A595%25-16A34A?style=flat-square" alt="Coverage >=95%" />
    <img src="https://img.shields.io/badge/telemetry-none-16A34A?style=flat-square" alt="Zero Telemetry" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-PolyForm_Strict_1.0.0-16A34A?style=flat-square" alt="PolyForm Strict 1.0.0" /></a>
  </p>
</div>

## Ключевые преимущества

- **Один бинарь для терминала и ИИ-клиентов:** работает как CLI (`wordstat ...`), stdio MCP-сервер (`wordstat mcp`)
  и опциональный локальный Streamable HTTP (`wordstat mcp --http`) без Node.js, Python и сторонних прокси.
- **100% покрытие Search API v2 + 13 MCP-инструментов:** `top_requests`, `dynamics` (`peakYoyChangePct`),
  `regions` (`devices`, `withinRegion`), бесплатный `region_tree` / `find_region`, `compare_phrases`
  (бренды и регионы), `demand_diff`, `exact_demand` (4 уровня до `"[!слово]"`), `demand_report`,
  `cluster_phrases`, `validate_phrase`, `raw_request` (`/v2/wordstat/*`), `service_status` —
  с routing-подсказками, датой `fetchedAt` и единой обёрткой `ok` + `schemaVersion: 1`.
- **Графики в терминале, `charts-rs` SVG и печатный HTML:** таблицы (`comfy-table`), спарклайны,
  многострочные кривые (`rasciigraph`), векторные `--svg` графики динамики и регионов (`charts-rs`),
  печатный `--html` отчёт (оффлайн-калькулятор воронки `0 ₽`, словарь метрик и автоименование `auto`
  без перезаписи), а также Mermaid `xychart-beta` для Antigravity, Claude и GitHub.
- **Экономия квоты, снимки и контроль расходов:** постоянный кэш SQLite WAL (повторы = `0 ₽`), история
  снимков для `diff`, rate limiter `10 RPS / 100 RPH`, атомарный ledger бюджета с лимитами 1ч/24ч,
  предпросмотр `--dry-run` и запрос подтверждения перед сериями свыше 20 живых вызовов API.
- **Маркетинговая аналитика, пакеты и плагин Claude:** `structuredVerdict` + `momChangePct` +
  `peakYoyChangePct` (межгодовая волатильность пика), `--dedupe-order` (схлопывание дублей порядка слов
  без двойного счёта), `--within-region` (`0 ₽`), `dominantIntent` -> `suggestedPageType`, Share of Search
  (`compare`, `--by-region`), `--from-json`, `-o`, `--bom`, 4 навыка в `skills/` и `.claude-plugin/`.
- **Двуязычная справка и манифест реестра:** `wordstat --help` на русском по умолчанию (`--lang en` /
  `WORDSTAT_LANG=en`), `server.json` для MCP Registry, ноль `unwrap()` / `panic!()` / `unsafe` и покрытие `>=95%`.

---

## Пример вывода в терминале

<p align="center">
  <img src="docs/demo-terminal.png" alt="Вывод wordstat dynamics и diff в терминале" width="780" />
</p>

```sh
wordstat dynamics "кофемашина" --from -12m --format table
wordstat diff "кофемашина" --format table
```

---

## Сравнение с аналогами

| Возможность | `twelve-months/yandex-wordstat-mcp` | `askads/mcp-yandex-wordstat` | `N1arko/yandex-wordstat-mcp` | `marketscore/marketscore-wordstat-mcp` | `baltic-tea/yandex-wordstat-mcp` | `cododel/yandex-wordstat-mcp` | `977ADAM/yandex-wordstat-mcp-golang` | `stufently/yandex-mcp` | `zai-one/yandex-mcp` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Язык и рантайм | **Rust (1 бинарь, install.sh / .ps1)** | TypeScript (Node ≥20) | Python (FastMCP) | JS прокси (`mcp-remote`) | Python (FastMCP) | TypeScript (Bun) | Go | Node ≥22 / Bun (из репо) | Python 3.12+ / `uv` (127 tools) |
| CLI + MCP в одном | **Да (`wordstat`, `mcp`, `--http`)** | Нет | Нет | Нет | Нет | Нет | Нет | Нет (только MCP) | Нет (только MCP) |
| API v2: все 4 эндпоинта + `devices` | **Да** | Без `devices` в `regions` | Нет (`regions` нет) | Скрыто за SaaS | Да | Да | Без `devices` | Да | Да |
| `Api-Key` + `IAM` (`Bearer`) | **Оба** | Только `Api-Key` | Оба | OAuth стороннего SaaS | Оба | Только `Api-Key` | Только `Api-Key` | Только `Api-Key` | Оба |
| SQLite WAL кэш + `diff` + `--dry-run` | **Да** | Только дерево в RAM | TTL в RAM | На стороне SaaS | JSON в `.saved/` | Только дерево в RAM | В памяти | Дерево в RAM на сессию | Без Wordstat `diff` |
| Лимиты расходов (₽/ч, ₽/д) | **Да (атомарный ledger)** | Нет | Нет | Наценка 6–12 раз | Нет | Базовый SQLite | Нет | Нет | Нет RUB-лимитов для Wordstat |
| Защита от дубля 5xx (`retry_billed`) | **Да (`false` по умолч.)** | Нет (ретраит 5xx) | Частично | На стороне SaaS | Нет (ретраит 5xx) | Да | Нет (ретраит 5xx) | Нет (ретраит 5xx) | Без префлайта списания |
| Графики терминала, SVG/HTML + калькулятор | **Да (`rasciigraph`, `charts-rs`, `--html`, `xychart-beta`)** | Нет | Нет | Нет | Нет | Нет | Нет | Нет | Нет |
| `compare`, `diff`, `exact`, `withinRegion`, `export` | **Да (`0 ₽`, BOM, `auto`, `-o`, `--from-json`, `--strict-order`, `--dedupe-order`)** | Нет | Нет | Нет | Нет | Нет | Нет | Нет | Нет |
| 13 MCP-инструментов + плагины + контекст | **Да (0 `$ref`, routing-hints, `fetchedAt`, `.claude-plugin`, `skills/`)** | Базовые | Базовые | SaaS | Базовые | Базовые | Базовые | Есть `.claude-plugin` и 2 навыка | ~22k токенов схем по умолч., есть плагин |
| Телеметрия | **Нет** | Включена opt-out | Нет | Сторонний сервер | Нет | Нет | Нет | Нет | Нет |
| Холодный старт MCP (M3 Max) | **8.0 мс** | 151.7 мс | Ошибка с `mcp 2.x` | SaaS-прокси (`npx`) | 627.1 мс | 59.0 мс | 13.4 мс (HTTP) | Рантайм Node/Bun | Python FastMCP |
| Память процесса (peak RSS) | **12.1 МБ** | 82.1 МБ | — | Node + прокси | 107.0 МБ | 52.5 МБ | 16.8 МБ | Рантайм Node | Рантайм Python |

### Про скорость честно

- **Где разница кратная:** холодный старт MCP (`8.0 мс` против `59–627 мс` у Bun/Node/Python),
  память (`12.1 МБ` RSS против `52.5–107.0 МБ`) и повторные запуски CLI —
  локальный кэш SQLite WAL отвечает за `9.7 мс` и стоит `0 ₽`.
- **Где разница минимальна:** одиночный некэшированный запрос к `searchapi.api.cloud.yandex.net` упирается
  во время ответа Яндекса (`~150–400 мс`) на любом языке; здесь выигрывают кэш и пакетные запросы.
- **Методика замера:** Apple M3 Max (macOS), медиана холодных запусков `initialize` + `tools/list`
  и `maximum resident set size` (`/usr/bin/time -l`) на одном стенде.

---

## Быстрое подключение

### 1. Получите ключи Yandex Cloud

Из консоли [Yandex Cloud](https://yandex.cloud/ru/docs/search-api/) понадобятся 2 значения:

1. Создайте сервисный аккаунт в каталоге с ролью **`search-api.webSearch.user`**.
2. Выпустите **API-ключ** (`yc.search-api.execute`) в `WORDSTAT_API_KEY` и скопируйте ID каталога в `WORDSTAT_FOLDER_ID`.
   Вместо API-ключа подойдёт временный `WORDSTAT_IAM_TOKEN`.

### 2. Установите бинарь `wordstat`

Установщик скачивает готовый бинарник — Rust, `mise`, Node.js и Python не нужны.

**macOS / любой Linux (статический `musl`, без зависимостей, с проверкой `SHA256SUMS.txt`):**

```sh
curl -fsSL https://raw.githubusercontent.com/twelve-months/yandex-wordstat-mcp/main/install.sh | sh
```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/twelve-months/yandex-wordstat-mcp/main/install.ps1 | iex
```

**Альтернатива через `mise` или из исходников (`cargo`):**

```bash
mise use -g github:twelve-months/yandex-wordstat-mcp@latest
# или сборка из исходников:
cargo install --git https://github.com/twelve-months/yandex-wordstat-mcp.git --locked
```

Повторный запуск установщика обновляет `wordstat` до свежего релиза;
готовые архивы с `SHA256SUMS.txt` также доступны на странице [Releases](https://github.com/twelve-months/yandex-wordstat-mcp/releases).

### 3. Установка через ИИ-агента (1 промпт) или вручную

Скопируйте этот промпт своему ИИ-агенту (Claude, Grok Build, Antigravity `agy`, Codex, Qwen Code) —
он сам прочитает [Раздел 0 AGENTS.md](AGENTS.md#0-установка-подключение-mcp-клиентов-и-удаление),
установит бинарь, подключит нужные клиенты, а при необходимости выполнит самоудаление:

```text
Прочитай Раздел 0 в https://github.com/twelve-months/yandex-wordstat-mcp/blob/main/AGENTS.md:
установи бинарник wordstat (через install.sh / install.ps1, mise или cargo), спроси WORDSTAT_API_KEY,
WORDSTAT_FOLDER_ID (и опционально лимиты бюджета), подключи wordstat mcp в текущий клиент, спроси нужно ли
добавить остальные найденные клиенты и проверь через wordstat doctor.
Если позже попрошу удалить — выполни чек-лист удаления оттуда же.
```

Или подключите вручную (**Claude Desktop / Grok Build / Antigravity (`agy`) / Qwen Code**, `mcp_config.json`):

```json
{
  "mcpServers": {
    "yandex-wordstat": {
      "command": "wordstat",
      "args": ["mcp"],
      "env": {
        "WORDSTAT_API_KEY": "ВАШ_API_КЛЮЧ",
        "WORDSTAT_FOLDER_ID": "ВАШ_FOLDER_ID"
      }
    }
  }
}
```

**Claude Code:**

```bash
claude mcp add yandex-wordstat \
  -e WORDSTAT_API_KEY="ВАШ_API_КЛЮЧ" \
  -e WORDSTAT_FOLDER_ID="ВАШ_FOLDER_ID" \
  -- wordstat mcp
```

**Codex CLI (`~/.codex/config.toml`):**

```toml
[mcp_servers.yandex_wordstat]
command = "wordstat"
args = ["mcp"]

[mcp_servers.yandex_wordstat.env]
WORDSTAT_API_KEY = "ВАШ_API_КЛЮЧ"
WORDSTAT_FOLDER_ID = "ВАШ_FOLDER_ID"
```

### 4. Проверка подключения (`0 ₽`)

```bash
wordstat --help                  # русская справка по умолчанию
wordstat --lang en --help        # английская справка (или WORDSTAT_LANG=en)
wordstat doctor --live           # проверка конфигурации, SQLite и getRegionsTree (0 ₽)
```

---

## CLI-команды и сценарии работы

Вывод форматируется через `--format`: `json`, `pretty`, `jsonl`, `csv`, `tsv`, `table`, `markdown` или
записывается в файл ключом `-o` / `--output <PATH>`. Списки фраз подавайте через `--stdin`, `--file` или
`--from-json <PATH>` (с сохранением пользовательского поля `input`). Цвета отключаются флагом `--color auto|always|never`
и `NO_COLOR`; HTTP-таймаут задаётся через `--timeout-ms <MS>`. Флаги `--region` и `--by-region` принимают и
числовые ID, и названия (`--region "Москва"`).

```bash
# 1. Предпросмотр числа API-запросов и цены без выхода в сеть
wordstat --dry-run report "кофемашина" --exact-check --devices-split --format table

# 2. Топ запросов, минус-слова, регион, схлопывание дублей порядка слов и пакетный JSON
wordstat top "купить кофемашину" --region "Москва" --dedupe-order --format table
wordstat top --from-json queries.json -o auto

# 3. Динамика, сезонность, structuredVerdict, momChangePct, peakYoyChangePct и график SVG
wordstat dynamics "кофемашина" --period monthly --from -24m --svg auto --format table

# 4. Сравнение 2–20 брендов ИЛИ городов, плюс города внутри области (--within-region, 0 ₽)
wordstat compare "Philips" "DeLonghi" "Jura" --with-dynamics --with-exact --format table
wordstat compare "кофемашина" --by-region "Москва" --by-region "Санкт-Петербург" --format table
wordstat regions "кофемашина" --mode cities --within-region "Московская область" --format table

# 5. Сравнение с прошлым снимком из SQLite (новые, растущие и упавшие фразы/регионы)
wordstat diff "кофемашина" --format table
wordstat diff "кофемашина" --mode regions --refresh --format table

# 6. Матрёшка частотности (+ опц. порядок "[!...]") и сплит по устройствам
wordstat exact "купить кофемашину" --strict-order --format table
wordstat devices "купить кофемашину" --format table

# 7. Отчёт в Markdown и печатном HTML (графики динамики и регионов, калькулятор воронки, словарь)
wordstat report "кофемашина" --exact-check --devices-split --svg auto --html auto

# 8. Экспорт кластеров в Excel CSV (UTF-8 BOM) и файла минус-слов
wordstat export "кофемашина" --out direct.csv --minus-out minus.txt --format table

# 9. Бесплатный поиск региона (ё→е), кластеры с типом страницы и операторы оффлайн
wordstat region find "Королёв" --format table
wordstat cluster --from-file top.json --max-clusters 12 --format table -o clusters.json
wordstat operator validate "работа +из дома" --target dynamics
wordstat operator build "работа из дома" --exact --order --exclude бесплатно

# 10. Кэш, бюджет, автодополнение и локальный HTTP MCP (опционально)
wordstat cache stats
wordstat budget
wordstat completions zsh
wordstat mcp --http --port 8787
```

---

## MCP: 13 инструментов, 5 промптов и 2 ресурса

Схемы плоские inline (без `$ref`), каждый ответ использует единую обёртку (`ok`, `schemaVersion: 1`,
`billing.fetchedAt`, `error.code`, `retryAfterSec`), в описаниях инструментов есть routing-подсказки
(`Когда использовать / Не используйте`), поддерживаются экономия контекста (`returnLimit`, `includePoints`),
манифест [`server.json`](server.json) и плагин Claude Code [`.claude-plugin/plugin.json`](.claude-plugin/plugin.json).

| Инструмент | Стоимость | Назначение |
| :--- | :--- | :--- |
| `top_requests` | 0.02 ₽ / промах кэша | Топ и ассоциации, интент, `--dedupe-order` (`dedupeOrder`), минус-слова и `returnLimit` |
| `dynamics` | 0.02 ₽ / промах кэша | История, `structuredVerdict`, `momChangePct`, `peakYoyChangePct` (`includePoints` `>36`) |
| `regions` | 0.05 ₽ / промах кэша | Распределение по регионам, `devices`, `withinRegion` (`0 ₽`), `share` и `affinityIndex` |
| `compare_phrases` | от 0.04 ₽ / промах | Сравнение 2–20 фраз или одной фразы по `compareRegions` (Share of Search, `"!"`, YoY) |
| `demand_diff` | 0 ₽ (или 0.02–0.05 ₽ с `refresh`) | Сравнение 2 последних снимков SQLite (`top` или `regions`): рост, спад, новые фразы |
| `exact_demand` | 0.06–0.14 ₽ / промах | Матрёшка (`broad` / `"quoted"` / `"!exact"` / опц. `includeStrictOrder`) + сплит устройств |
| `demand_report` | от 0.09 ₽ / промах | Единый отчёт с Markdown + Mermaid, матрёшкой (`includeExact`), устройствами (`includeDevices`) и ассоциациями |
| `find_region` | 0 ₽ | Поиск ID региона по названию с нормализацией `ё→е` |
| `region_tree` | 0 ₽ | Дерево и дочерние регионы Вордстата |
| `cluster_phrases` | 0 ₽ по `items` | Кластеризация фраз с `dominantIntent` и подбором `suggestedPageType` |
| `validate_phrase` | 0 ₽ | Оффлайн-проверка и сборка операторов (`!`, `+`, `""`, `[]`, `()`, `\|`, `-`) |
| `raw_request` | 0–0.05 ₽ | Прямой `POST` на `/v2/wordstat/*` с проверкой origin/path |
| `service_status` | 0 ₽ | Диагностика конфигурации (без секретов), статистики кэша и бюджета |

- **Промпты:** `consult_demand`, `semantic_core`, `seasonality_audit`, `competitor_compare`, `regional_expansion`.
- **Ресурсы:** `wordstat://guide/operators`, `wordstat://guide/metrics`.
- **Модульные навыки (`skills/`) и плагин (`.claude-plugin/`):** `wordstat-research` (со справочником операторов
  и шаблоном отчёта), `wordstat-clustering`, `wordstat-competitors`, `wordstat-regional` — ставятся через
  `npx skills add twelve-months/yandex-wordstat-mcp` или как плагин Claude Code; навыки запрашивают подтверждение
  при `>20` живых вызовах API, учитывают столичные IP в пригородах и сохраняют отчёты с `auto` без перезаписи.

---

## Переменные окружения

| Переменная | Алиасы | По умолчанию | Описание |
| :--- | :--- | :--- | :--- |
| `WORDSTAT_API_KEY` | `YC_SEARCH_API_KEY`, `YANDEX_*` | — | API-ключ сервисного аккаунта Yandex Cloud |
| `WORDSTAT_IAM_TOKEN` | `YC_IAM_TOKEN`, `YANDEX_IAM_TOKEN` | — | IAM-токен вместо API-ключа |
| `WORDSTAT_FOLDER_ID` | `YC_FOLDER_ID`, `YANDEX_CLOUD_FOLDER_ID` | — | ID каталога Yandex Cloud |
| `WORDSTAT_AUTH_MODE` | — | авто | Принудительно `api_key` или `iam` |
| `WORDSTAT_API_BASE` | `WORDSTAT_BASE_URL` | `https://searchapi.api.cloud.yandex.net` | Базовый URL Search API v2 |
| `WORDSTAT_LANG` | — | `ru` | Язык `--help` (`ru` или `en`) |
| `WORDSTAT_DB_PATH` | — | кэш ОС | Путь к SQLite-базе кэша и бюджета |
| `WORDSTAT_CACHE_ENABLED` | — | `true` | Включить кэширование в SQLite |
| `WORDSTAT_CACHE_TTL_SEC` | — | `86400` | TTL кэша отчётов (сек) |
| `WORDSTAT_REGIONS_TTL_SEC` | — | `604800` | TTL кэша дерева регионов (сек) |
| `WORDSTAT_RPS` / `WORDSTAT_RPH` | — | `10` / `100` | Локальные лимиты запросов в секунду/час |
| `WORDSTAT_TIMEOUT_MS` | — | `30000` | Таймаут HTTP-запроса к API (мс, мин. `100`) |
| `WORDSTAT_MAX_RETRIES` | — | `3` | Число повторов при `429` и сетевых сбоях |
| `WORDSTAT_MAX_CONCURRENCY` | — | `4` | Предел одновременных HTTP-запросов |
| `WORDSTAT_MAX_COST_RUB_PER_HOUR` | — | нет | Потолок расходов за 1 час (₽) |
| `WORDSTAT_MAX_COST_RUB_PER_DAY` | — | нет | Потолок расходов за 24 часа (₽) |
| `WORDSTAT_RETRY_BILLED` | — | `false` | Повторять ли `5xx`/таймауты на платных методах |
| `HTTPS_PROXY` / `HTTP_PROXY` / `NO_PROXY` | — | окружение ОС | Стандартный HTTP(S)-прокси и исключения для сетевого клиента |

---

## Разработка и проверка

```bash
mise run check       # fmt, clippy, cargo deny, machete, taplo/yamllint, rumdl/typos/vale/lychee, gitleaks, >=95% cov
mise run site:build  # собрать статический сайт GitHub Pages в _site
mise run install     # пересобрать и обновить ~/.cargo/bin/wordstat
```

---

## Лицензия и контакты

Исходный код открыт для аудита и бесплатного некоммерческого использования под лицензией
[PolyForm Strict 1.0.0](LICENSE). Модификация, ребрендинг, распространение и коммерческое
использование запрещены без отдельной лицензии автора. По вопросам лицензирования и обратной
связи: [twelve.months.one.year@gmail.com](mailto:twelve.months.one.year@gmail.com).
