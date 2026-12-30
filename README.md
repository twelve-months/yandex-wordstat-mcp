# yandex-wordstat-mcp

[![Релиз][b-rel]][u-rel]
[![CI][b-ci]][u-ci]
[![Rust][b-rust]][u-rust]
[![Покрытие][b-cov]][u-ci]
[![Без телеметрии][b-tel]][u-sec]
[![Лицензия MIT][b-lic]][u-lic]

[b-rel]: https://img.shields.io/github/v/release/twelve-months/yandex-wordstat-mcp?display_name=tag&style=flat-square&color=007AFF
[u-rel]: https://github.com/twelve-months/yandex-wordstat-mcp/releases
[b-ci]: https://img.shields.io/github/actions/workflow/status/twelve-months/yandex-wordstat-mcp/ci.yml?branch=main&style=flat-square&label=CI
[u-ci]: https://github.com/twelve-months/yandex-wordstat-mcp/actions/workflows/ci.yml
[b-rust]: https://img.shields.io/badge/Rust-1.89%2B-DEA584?style=flat-square&logo=rust
[u-rust]: https://www.rust-lang.org
[b-cov]: https://img.shields.io/badge/coverage-%E2%89%A595%25-16A34A?style=flat-square
[b-tel]: https://img.shields.io/badge/telemetry-none-16A34A?style=flat-square
[u-sec]: SECURITY.md
[b-lic]: https://img.shields.io/badge/license-MIT-16A34A?style=flat-square
[u-lic]: LICENSE

**Быстрый нативный CLI (`wordstat`) и MCP-сервер на Rust для Яндекс Вордстата (Yandex Cloud Search API v2)** —
мгновенный старт (`~8 мс`), локальный кэш в SQLite, контроль бюджета в копейках, батчинг,
анализ сезонности, кластеризация фраз и готовые отчёты без сторонней телеметрии и посредников.

> [Правила разработки](CONTRIBUTING.md) · [Безопасность](SECURITY.md) ·
> [Инструкция ИИ-агентам](AGENTS.md) · [Скилл консультанта](SKILL.md) · [Лицензия MIT](LICENSE)

---

## Ключевые преимущества

- **Один бинарь для людей и агентов:** единое ядро на Rust работает и как быстрый CLI (`wordstat ...`),
  и как stdio MCP-сервер (`wordstat mcp`) без Node.js, Python и зависимостей окружения.
- **100% покрытие Search API v2:** все 4 метода (`topRequests`, `dynamics`, `regions` с поддержкой `devices`,
  бесплатный `getRegionsTree`) + `raw_request` с проверкой origin и пути `/v2/wordstat/*`.
- **Экономия квоты и защита бюджета:** персистентный SQLite WAL кэш ответов (повторы = `0 ₽`),
  скользящий rate limiter (`10 RPS / 100 RPH`) и атомарный ledger с потолком трат в час и сутки.
- **Безопасность по умолчанию:** нулевая телеметрия, маскирование секретов, поддержка `Api-Key` и `IAM`,
  отказ от автоповтора платных `5xx`/таймаутов (`WORDSTAT_RETRY_BILLED=false`).
- **Аналитика на вашей машине:** разметка интента и мусора, адресуемый спрос, автогенерация минус-слов,
  кластеризация по модификаторам, коэффициент сезонности и YoY, поиск регионов с `ё→е`.

---

## Сравнение с аналогами

| Возможность | `twelve-months/yandex-wordstat-mcp` | `askads/mcp-yandex-wordstat` | `N1arko/yandex-wordstat-mcp` | `marketscore/marketscore-wordstat-mcp` | `baltic-tea/yandex-wordstat-mcp` | `cododel/yandex-wordstat-mcp` | `977ADAM/yandex-wordstat-mcp-golang` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Язык и рантайм | **Rust (нативный бинарь)** | TypeScript (Node ≥20) | Python (FastMCP) | JS прокси (`mcp-remote`) | Python (FastMCP) | TypeScript (Bun) | Go |
| CLI + MCP в одном | **Да (`wordstat` + `mcp`)** | Нет | Нет | Нет | Нет | Нет | Нет |
| API v2: все 4 эндпоинта | **Да** | Да | Нет (`regions` нет) | Скрыто за SaaS | Да | Да | Да |
| `devices` в `regions` | **Да** | Нет | Нет | Скрыто за SaaS | Да | Да | Нет |
| `Api-Key` + `IAM` (`Bearer`) | **Оба** | Только `Api-Key` | Оба | OAuth стороннего SaaS | Оба | Только `Api-Key` | Только `Api-Key` |
| SQLite кэш (TTL на диске) | **Да (WAL)** | Только дерево в RAM | TTL в RAM | На стороне SaaS | JSON в `.saved/` | Только дерево в RAM | В памяти |
| Бюджетный ledger (₽/ч, ₽/д) | **Да (копейки)** | Нет | Нет | Предоплата 6–12× | Нет | Да (SQLite) | Нет |
| Rate limiter (10 RPS / 100 RPH) | **Да (async)** | Нет | Блокирующий `sleep` | На стороне SaaS | Семафор | Да | Только 10 RPS |
| Защита от двойного списания 5xx | **Да (`retry_billed=false`)** | Нет (ретраит 5xx) | Частично | На стороне SaaS | Нет (ретраит 5xx) | Да | Нет (ретраит 5xx) |
| Батчинг + 7 форматов вывода | **Да (`--file`/`--stdin`)** | Нет | Нет | Нет | Батч в MCP | Нет | Нет |
| Интент, шум, минус-слова, кластеры | **Локально (`0 ₽`)** | Нет | Нет | Платно на SaaS | Нет | Нет | Нет |
| Телеметрия | **Нет** | Включена opt-out | Нет | Сторонний сервер | Нет | Нет | Нет |
| Покрытие тестами | **≥95% (`llvm-cov`)** | Unit + smoke | 6 тестов | Нет | Unit + live smoke | Unit | Unit |
| Холодный старт MCP (медиана) | **8.0 мс** | 151.7 мс | Ошибка с `mcp 2.x` | SaaS-прокси (`npx`) | 627.1 мс | 59.0 мс | 13.4 мс (HTTP) |
| Память процесса (peak RSS) | **12.1 МБ** | 82.1 МБ | — | Node + прокси | 107.0 МБ | 52.5 МБ | 16.8 МБ |

### Про скорость честно

- **Где разница кратная:** холодный старт MCP (`8.0 мс` против `59–627 мс` у Bun/Node/Python),
  потребление памяти (`12.1 МБ` RSS против `52.5–107.0 МБ`) и повторные запросы:
  персистентный кэш SQLite WAL на диске отвечает за `9.7 мс` при холодном запуске CLI и стоит `0 ₽`.
- **Где разница минимальна:** одиночный некэшированный запрос в `searchapi.api.cloud.yandex.net`
  упирается в сетевой ответ Яндекса (`~150–400 мс`) независимо от языка реализации;
  здесь выигрыш дают батчинг и локальный кэш, убирающие лишние походы в API.
- **Методика замера:** Apple M3 Max (macOS), медиана 7 холодных запусков `initialize` + `tools/list`
  и `maximum resident set size` (`/usr/bin/time -l`) на одном стенде;
  `N1arko/yandex-wordstat-mcp` при чистой установке с `mcp>=1.0` падает на импорте `FastMCP` (`mcp 2.x`).

---

## Быстрое подключение (скопируй и работай)

### 1. Получите ключи Yandex Cloud (1 минута)

Нужны 2 переменные из консоли [Yandex Cloud](https://yandex.cloud/ru/docs/search-api/):

1. Создайте сервисный аккаунт в каталоге и назначьте роль **`search-api.webSearch.user`**.
2. Выпустите для него **API-ключ** со scope `yc.search-api.execute` — это `WORDSTAT_API_KEY`.
3. Скопируйте ID каталога — это `WORDSTAT_FOLDER_ID`.

Альтернатива: вместо `WORDSTAT_API_KEY` можно передавать временный IAM-токен в `WORDSTAT_IAM_TOKEN`.

### 2. Установите бинарь `wordstat`

Через `mise` (готовые бинари из GitHub Releases, обновляются через `mise upgrade`):

```bash
mise use -g github:twelve-months/yandex-wordstat-mcp@latest
```

Или сборкой через Cargo:

```bash
cargo install --git https://github.com/twelve-months/yandex-wordstat-mcp
```

Или скачайте архив для macOS (`arm64` / `x86_64`) или Linux (`x86_64` / `arm64`) со страницы [Releases][u-rel]
и положите `wordstat` в каталог из `PATH` (например, `/usr/local/bin/wordstat`).

### 3. Подключите к своему MCP-клиенту

#### Вариант А: через ИИ-агента (просто скопируйте промпт в чат)

```text
Установи wordstat из https://github.com/twelve-months/yandex-wordstat-mcp
(через `mise use -g github:twelve-months/yandex-wordstat-mcp@latest` или `cargo install --git`).
Спроси у меня WORDSTAT_API_KEY и WORDSTAT_FOLDER_ID, добавь MCP-сервер `yandex-wordstat`
с командой `wordstat` и аргументом `["mcp"]` в конфиг текущего клиента и проверь подключение
бесплатным вызовом find_region(query="Москва").
```

#### Вариант Б: готовый конфиг вручную

Укажите путь к бинарю `wordstat` (узнать командой `which wordstat`, обычно `~/.local/share/mise/shims/wordstat`
или `~/.cargo/bin/wordstat`):

**Claude Desktop / Cursor / Antigravity (`mcp_config.json`):**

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

**Claude Code (одна команда в терминале):**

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

Перезапустите или переподключите MCP-клиент и проверьте:

```bash
WORDSTAT_API_KEY="..." WORDSTAT_FOLDER_ID="..." wordstat doctor --live
```

В чате с ассистентом вызовите `service_status` или `find_region(query="Москва")` — оба вызова бесплатны.

---

## CLI и форматы вывода

Поддерживаются форматы `--format`: `json`, `pretty`, `jsonl`, `csv`, `tsv`, `table`, `markdown`.
После платных/кэшированных команд CLI выводит цену запроса и траты за 1ч/24ч в `stderr` (отключается флагом `-q`),
а MCP-инструменты возвращают блоки `billing` и `budget`.

```bash
# Найти ID региона (бесплатно, понимает ё/е)
wordstat region find "Королёв" --format table

# Спрос и похожие фразы + разметка шума и минус-слова
wordstat top "купить кофе" --region 213 --num-phrases 100 --format table

# Батчинг из файла или stdin
wordstat top --file phrases.txt --format csv > demand.csv
printf "кофе\nчай\n" | wordstat top --stdin --format jsonl

# Динамика с относительными датами (-24m, -12w, -30d) и автовыравниванием
wordstat dynamics "работа +из дома" --period monthly --from -24m

# География спроса с фильтром устройств и имён регионов
wordstat regions "купить авто" --mode cities --device phone --limit 25

# Кластеризация без траты квоты по уже сохранённому JSON
wordstat cluster --from-file top.json --max-clusters 12 --format table

# Полный консультационный отчёт в Markdown
wordstat report "увлажнитель воздуха" --region 213 --format markdown

# Оффлайн-проверка и сборка операторов Вордстата
wordstat operator validate "работа +из дома" --target dynamics
wordstat operator build "работа из дома" --exact --order --exclude бесплатно

# Кэш и бюджет
wordstat cache stats
wordstat budget
```

---

## MCP: 10 инструментов, 4 промпта и 2 ресурса

| Инструмент | Стоимость | Назначение |
| :--- | :--- | :--- |
| `top_requests` | 0.02 ₽ / промах кэша | Топ и ассоциации за 30 дней, интент, шум, адресуемый спрос, минус-слова |
| `dynamics` | 0.02 ₽ / промах кэша | История по дням/неделям/месяцам, сезонность и YoY (допускается только `+`) |
| `regions` | 0.05 ₽ / промах кэша | Распределение по регионам/городам, `devices`, `share` и `affinityIndex` |
| `demand_report` | ~0.09 ₽ / промах кэша | Единый консультационный отчёт (Markdown + JSON + расчёт стоимости) |
| `find_region` | 0 ₽ | Поиск ID региона по названию с нормализацией `ё→е` |
| `region_tree` | 0 ₽ | Просмотр дерева и дочерних регионов |
| `cluster_phrases` | 0 ₽ по `items` | Кластеризация фраз по модификаторам в черновики групп объявлений |
| `validate_phrase` | 0 ₽ | Оффлайн-проверка и расстановка операторов (`!`, `+`, `""`, `[]`, `()`, `\|`, `-`) |
| `raw_request` | 0–0.05 ₽ | Прямой `POST` на `/v2/wordstat/*` с защитой от SSRF |
| `service_status` | 0 ₽ | Диагностика конфигурации (без секретов), статистики SQLite и трат |

- **Промпты:** `consult_demand`, `semantic_core`, `seasonality_audit`, `regional_expansion`.
- **Ресурсы:** `wordstat://guide/operators`, `wordstat://guide/metrics`.

---

## Переменные окружения

| Переменная | Алиасы | По умолчанию | Описание |
| :--- | :--- | :--- | :--- |
| `WORDSTAT_API_KEY` | `YC_SEARCH_API_KEY`, `YANDEX_*` | - | API-ключ сервисного аккаунта Yandex Cloud |
| `WORDSTAT_IAM_TOKEN` | `YC_IAM_TOKEN`, `YANDEX_IAM_TOKEN` | - | IAM-токен вместо API-ключа |
| `WORDSTAT_FOLDER_ID` | `YC_FOLDER_ID`, `YANDEX_CLOUD_FOLDER_ID` | - | ID каталога Yandex Cloud |
| `WORDSTAT_AUTH_MODE` | - | авто | Принудительно `api_key` или `iam` |
| `WORDSTAT_API_BASE` | `WORDSTAT_BASE_URL` | `https://searchapi.api.cloud.yandex.net` | Базовый URL Search API v2 |
| `WORDSTAT_DB_PATH` | - | кэш ОС | Путь к SQLite-базе кэша и бюджета |
| `WORDSTAT_CACHE_ENABLED` | - | `true` | Включить кэширование в SQLite |
| `WORDSTAT_CACHE_TTL_SEC` | - | `86400` | TTL кэша отчётов (сек) |
| `WORDSTAT_REGIONS_TTL_SEC` | - | `604800` | TTL кэша дерева регионов (сек) |
| `WORDSTAT_RPS` / `WORDSTAT_RPH` | - | `10` / `100` | Локальные лимиты запросов в секунду/час |
| `WORDSTAT_MAX_COST_RUB_PER_HOUR` | - | нет | Потолок расходов за 1 час (₽) |
| `WORDSTAT_MAX_COST_RUB_PER_DAY` | - | нет | Потолок расходов за 24 часа (₽) |
| `WORDSTAT_RETRY_BILLED` | - | `false` | Повторять ли `5xx`/таймауты на платных методах |

---

## Обновление

```bash
mise upgrade                                                       # обновление релиза через mise
cargo install --git https://github.com/twelve-months/yandex-wordstat-mcp --force
mise run install                                                   # локальная пересборка из репозитория
```

После обновления перезапустите MCP-клиент, чтобы он запустил новый бинарь; кэш SQLite сохранится.

---

## Разработка и проверка

```bash
mise install
mise run hooks
mise run check
```

Подробнее о ветках, коммитах и политике секретов — в [CONTRIBUTING.md](CONTRIBUTING.md) и [AGENTS.md](AGENTS.md).
