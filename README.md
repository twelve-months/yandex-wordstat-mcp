<div align="right">
  <strong>Русский</strong> · <a href="README.en.md">English</a>
</div>

<div align="center">
  <img src="site/assets/readme-icon.png" width="256" height="256" alt="yandex-wordstat-mcp icon" />
  <h1>yandex-wordstat-mcp</h1>
  <p><strong>Быстрый нативный CLI (<code>wordstat</code>) и локальный MCP-сервер на Rust для Яндекс Вордстата (Yandex Cloud Search API v2)</strong></p>
  <p>
    <sub>Старт за 8.0 мс, постоянный кэш в SQLite WAL, учёт бюджета в копейках, многострочные графики в терминале, диаграммы Mermaid <code>xychart-beta</code>, сравнение брендов, аудит «матрёшки» частотности и выгрузка под Excel / Директ.</sub>
  </p>
  <hr />
  <p>
    <a href="https://twelve-months.github.io/yandex-wordstat-mcp/"><strong>Сайт проекта</strong></a> · <a href="https://github.com/twelve-months/yandex-wordstat-mcp/releases">Релизы</a> · <a href="CONTRIBUTING.md">Правила разработки</a> · <a href="SECURITY.md">Безопасность</a> · <a href="CODE_OF_CONDUCT.md">Кодекс поведения</a> · <a href="AGENTS.md">Инструкция ИИ (AGENTS.md)</a> · <a href="SKILL.md">SKILL.md</a>
  </p>
  <hr />

  <p>
    <a href="https://github.com/twelve-months/yandex-wordstat-mcp/releases"><img src="https://img.shields.io/github/v/release/twelve-months/yandex-wordstat-mcp?display_name=tag&style=flat-square&color=007AFF" alt="Version v0.1.0" /></a>
    <a href="https://github.com/twelve-months/yandex-wordstat-mcp/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/twelve-months/yandex-wordstat-mcp/ci.yml?branch=main&style=flat-square&label=CI" alt="CI Status" /></a>
    <img src="https://img.shields.io/badge/Rust-1.89%2B-DEA584?style=flat-square&logo=rust" alt="Rust 1.89+" />
    <img src="https://img.shields.io/badge/coverage-%E2%89%A595%25-16A34A?style=flat-square" alt="Coverage >=95%" />
    <img src="https://img.shields.io/badge/telemetry-none-16A34A?style=flat-square" alt="Zero Telemetry" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-PolyForm_Strict_1.0.0-16A34A?style=flat-square" alt="PolyForm Strict 1.0.0" /></a>
  </p>
</div>

## Ключевые преимущества

- **Один бинарь для терминала и ИИ-клиентов:** работает и как быстрый CLI (`wordstat ...`),
  и как stdio MCP-сервер (`wordstat mcp`) без Node.js, Python и сторонних прокси.
- **100% покрытие Search API v2 + 12 MCP-инструментов:** `top_requests`, `dynamics`, `regions` (с `devices`),
  бесплатный `region_tree` / `find_region`, `compare_phrases`, `exact_demand`, `demand_report`,
  `cluster_phrases`, `validate_phrase`, `raw_request` (SSRF-защита `/v2/wordstat/*`) и `service_status`.
- **Графики в терминале и в ИИ-чатах:** скруглённые таблицы (`comfy-table`), спарклайны,
  многострочные кривые динамики (`rasciigraph`) с Y-осью, плюс нативные диаграммы `mermaid` `xychart-beta`
  в Markdown-отчётах для Antigravity, Claude Desktop и GitHub.
- **Экономия квоты и контроль копеек:** постоянный кэш SQLite WAL (повторы = `0 ₽`), rate limiter `10 RPS / 100 RPH`,
  атомарный ledger бюджета с лимитами 1ч/24ч и предпросмотр стоимости `--dry-run` без сетевых запросов.
- **Маркетинговая аналитика без воды:** Share of Search (`compare`), матрёшка частотности `broad` / `"quoted"` / `"!exact"`
  (`exact`), сплит по устройствам (`devices`), бесплатный блок допродажи (`associations`), минус-слова и экспорт
  в Excel / Яндекс Директ с UTF-8 `--bom`.
- **Двуязычная справка и строгий код:** `wordstat --help` на русском по умолчанию (или `--lang en` / `WORDSTAT_LANG=en`),
  ноль `unwrap()` / `panic!()` / `unsafe`, ноль телеметрии и покрытие строк тестами `>=95%`.

---

## Пример вывода в терминале

```text
$ wordstat dynamics "кофемашина" --from 2025-12-01 --to 2026-12-31 --format table

Динамика: «кофемашина»  ▃▂▂▁▁▂▃▄▅▆█▇▅  |  сезонность: 2.06x  |  YoY: +23.4%
 511809┤                                      ╭─╮
 474711┤                                    ╭─╯ ╰──╮
 437614┤                                  ╭─╯      ╰─╮
 400517┤                               ╭──╯          ╰─
 363419┤                           ╭───╯
 326322┼╮                      ╭───╯
 289225┤╰───────╮          ╭───╯
 252128┤        ╰──────────╯
╭────────────┬─────────┬─────────┬──────────────╮
│ Дата       ┆  Показы ┆    Доля ┆ График       │
╞════════════╪═════════╪═════════╪══════════════╡
│ 2025-12-01 ┆ 320 000 ┆ 1.6000% ┆ ███████░░░░░ │
│ 2026-04-01 ┆ 250 000 ┆ 1.2500% ┆ ██████░░░░░░ │
│ 2026-10-01 ┆ 515 000 ┆ 2.5750% ┆ ████████████ │
╰────────────┴─────────┴─────────┴──────────────╯
Выраженная сезонность (x2.06): пик 2026-10-01, спад 2026-04-01; YoY +23.4%.
```

---

## Сравнение с аналогами

| Возможность | `twelve-months/yandex-wordstat-mcp` | `askads/mcp-yandex-wordstat` | `N1arko/yandex-wordstat-mcp` | `marketscore/marketscore-wordstat-mcp` | `baltic-tea/yandex-wordstat-mcp` | `cododel/yandex-wordstat-mcp` | `977ADAM/yandex-wordstat-mcp-golang` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Язык и рантайм | **Rust (нативный бинарь)** | TypeScript (Node ≥20) | Python (FastMCP) | JS прокси (`mcp-remote`) | Python (FastMCP) | TypeScript (Bun) | Go |
| CLI + MCP в одном | **Да (`wordstat` + `mcp`)** | Нет | Нет | Нет | Нет | Нет | Нет |
| API v2: все 4 эндпоинта + `devices` | **Да** | Без `devices` в `regions` | Нет (`regions` нет) | Скрыто за SaaS | Да | Да | Без `devices` |
| `Api-Key` + `IAM` (`Bearer`) | **Оба** | Только `Api-Key` | Оба | OAuth стороннего SaaS | Оба | Только `Api-Key` | Только `Api-Key` |
| SQLite WAL кэш + `--dry-run` | **Да** | Только дерево в RAM | TTL в RAM | На стороне SaaS | JSON в `.saved/` | Только дерево в RAM | В памяти |
| Бюджет в копейках (₽/ч, ₽/д) | **Да (атомарный ledger)** | Нет | Нет | Предоплата 6–12× | Нет | Базовый SQLite | Нет |
| Защита от дубля 5xx (`retry_billed`) | **Да (`false` по умолч.)** | Нет (ретраит 5xx) | Частично | На стороне SaaS | Нет (ретраит 5xx) | Да | Нет (ретраит 5xx) |
| Графики терминала + Mermaid | **Да (`rasciigraph` + `xychart-beta`)** | Нет | Нет | Нет | Нет | Нет | Нет |
| `compare`, `exact «!»`, `export --bom` | **Да (локально `0 ₽` + BOM)** | Нет | Нет | Нет | Нет | Нет | Нет |
| Телеметрия | **Нет** | Включена opt-out | Нет | Сторонний сервер | Нет | Нет | Нет |
| Холодный старт MCP (M3 Max) | **8.0 мс** | 151.7 мс | Ошибка с `mcp 2.x` | SaaS-прокси (`npx`) | 627.1 мс | 59.0 мс | 13.4 мс (HTTP) |
| Память процесса (peak RSS) | **12.1 МБ** | 82.1 МБ | — | Node + прокси | 107.0 МБ | 52.5 МБ | 16.8 МБ |

### Про скорость честно

- **Где разница кратная:** холодный старт MCP (`8.0 мс` против `59–627 мс` у Bun/Node/Python),
  память (`12.1 МБ` RSS против `52.5–107.0 МБ`) и повторные запуски CLI —
  локальный кэш SQLite WAL отвечает за `9.7 мс` и стоит `0 ₽`.
- **Где разница минимальна:** одиночный некэшированный запрос в `searchapi.api.cloud.yandex.net`
  ограничен временем ответа Яндекса (`~150–400 мс`) на любом языке; здесь выигрывают кэш и батчинг.
- **Методика замера:** Apple M3 Max (macOS), медиана холодных запусков `initialize` + `tools/list`
  и `maximum resident set size` (`/usr/bin/time -l`) на одном стенде.

---

## Быстрое подключение

### 1. Получите ключи Yandex Cloud

Из консоли [Yandex Cloud](https://yandex.cloud/ru/docs/search-api/) понадобятся 2 значения:

1. Создайте сервисный аккаунт в каталоге с ролью **`search-api.webSearch.user`**.
2. Выпустите **API-ключ** (`yc.search-api.execute`) → `WORDSTAT_API_KEY` и скопируйте ID каталога → `WORDSTAT_FOLDER_ID`.
   Вместо API-ключа можно использовать временный `WORDSTAT_IAM_TOKEN`.

### 2. Установите бинарь `wordstat`

```bash
mise use -g github:twelve-months/yandex-wordstat-mcp@latest
# или из исходников:
cargo install --git https://github.com/twelve-months/yandex-wordstat-mcp --locked
```

Также готовые архивы с `SHA256SUMS.txt` доступны на странице [Releases](https://github.com/twelve-months/yandex-wordstat-mcp/releases).

### 3. Подключите к MCP-клиенту

**Claude Desktop / Grok Build / Windsurf / Antigravity (`agy`, `mcp_config.json`):**

```json
{
  "mcpServers": {
    "yandex-wordstat": {
      "command": "wordstat",
      "args": ["mcp"],
      "env": {
        "WORDSTAT_API_KEY": "ВАШ_API_КЛЮЧ",
        "WORDSTAT_FOLDER_ID": "ВАШ_FOLDER_ID",
        "WORDSTAT_MAX_COST_RUB_PER_HOUR": "20",
        "WORDSTAT_MAX_COST_RUB_PER_DAY": "100"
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

Поддерживаются форматы `--format`: `json`, `pretty`, `jsonl`, `csv`, `tsv`, `table`, `markdown`.
Цвет в терминале управляется `--color auto|always|never` и `NO_COLOR`.

```bash
# 1. Предпросмотр числа API-запросов и цены без выхода в сеть
wordstat --dry-run report "кофемашина" --exact-check --devices-split --format table

# 2. Топ запросов, разметка интентов, шум и минус-слова + ассоциации
wordstat top "купить кофемашину" --region 213 --format table

# 3. Динамика, сезонность, YoY и многострочный график
wordstat dynamics "кофемашина" --period monthly --from -12m --format table

# 4. Сравнение 2–20 брендов или фраз (Share of Search, «!» и YoY)
wordstat compare "Philips" "DeLonghi" "Jura" --with-dynamics --with-exact --format table

# 5. Матрёшка частотности: широкая vs "..." vs "!точная"
wordstat exact "купить кофемашину" --format table

# 6. Сплит спроса по устройствам (desktop / phone / tablet)
wordstat devices "купить кофемашину" --format table

# 7. Полный отчёт в Markdown с Mermaid xychart-beta, матрёшкой и устройствами
wordstat report "кофемашина" --exact-check --devices-split --format markdown

# 8. Экспорт кластеров в Excel CSV (UTF-8 BOM) и файла минус-слов
wordstat export "кофемашина" --out direct.csv --minus-out minus.txt --format table

# 9. Бесплатный поиск региона (понимает ё→е), кластеризация и операторы оффлайн
wordstat region find "Королёв" --format table
wordstat cluster --from-file top.json --max-clusters 12 --format table
wordstat operator validate "работа +из дома" --target dynamics
wordstat operator build "работа из дома" --exact --order --exclude бесплатно

# 10. Кэш, бюджет и автодополнение оболочки
wordstat cache stats
wordstat budget
wordstat completions zsh
```

---

## MCP: 12 инструментов, 5 промптов и 2 ресурса

| Инструмент | Стоимость | Назначение |
| :--- | :--- | :--- |
| `top_requests` | 0.02 ₽ / промах кэша | Топ и ассоциации, интент, шум, адресуемый спрос и минус-слова |
| `dynamics` | 0.02 ₽ / промах кэша | История по периодам, сезонность и YoY (только оператор `+`) |
| `regions` | 0.05 ₽ / промах кэша | Распределение по регионам/городам, `devices`, `share` и `affinityIndex` |
| `compare_phrases` | от 0.04 ₽ / промах | Сравнение 2–20 фраз или брендов (Share of Search, опц. `"!"` и YoY + Mermaid) |
| `exact_demand` | 0.06–0.12 ₽ / промах | Матрёшка частотности (`broad` / `"quoted"` / `"!exact"`) + опц. сплит устройств |
| `demand_report` | от 0.09 ₽ / промах | Единый отчёт с Markdown + Mermaid, матрёшкой (`includeExact`), устройствами (`includeDevices`) и ассоциациями |
| `find_region` | 0 ₽ | Поиск ID региона по названию с нормализацией `ё→е` |
| `region_tree` | 0 ₽ | Дерево и дочерние регионы Вордстата |
| `cluster_phrases` | 0 ₽ по `items` | Кластеризация фраз по модификаторам в группы объявлений |
| `validate_phrase` | 0 ₽ | Оффлайн-проверка и сборка операторов (`!`, `+`, `""`, `[]`, `()`, `\|`, `-`) |
| `raw_request` | 0–0.05 ₽ | Прямой `POST` на `/v2/wordstat/*` с проверкой origin/path |
| `service_status` | 0 ₽ | Диагностика конфигурации (без секретов), статистики кэша и бюджета |

- **Промпты:** `consult_demand`, `semantic_core`, `seasonality_audit`, `competitor_compare`, `regional_expansion`.
- **Ресурсы:** `wordstat://guide/operators`, `wordstat://guide/metrics`.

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
| `WORDSTAT_MAX_COST_RUB_PER_HOUR` | — | нет | Потолок расходов за 1 час (₽) |
| `WORDSTAT_MAX_COST_RUB_PER_DAY` | — | нет | Потолок расходов за 24 часа (₽) |
| `WORDSTAT_RETRY_BILLED` | — | `false` | Повторять ли `5xx`/таймауты на платных методах |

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
