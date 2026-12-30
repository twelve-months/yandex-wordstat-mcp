(function () {
  var STORAGE_LANG = "wordstat.site.lang";
  var STORAGE_VER_CACHE = "wordstat.site.latestVer";
  var REPO = "twelve-months/yandex-wordstat-mcp";
  var SITE_BASE = "https://twelve-months.github.io/yandex-wordstat-mcp/";
  var BLOB_BASE = "https://github.com/" + REPO + "/blob/main/";
  var WIDOW_RE = {
    ru: /(^|[\s(«„"'>])(а|без|в|во|для|до|за|и|из|или|к|как|ко|на|над|не|ни|но|о|об|от|по|под|при|про|с|со|у|что|это) (?=\S)/gi,
    en: /(^|[\s(«„"'>])(a|an|and|as|at|by|for|from|in|into|is|it|no|of|on|or|over|so|the|to|up|with) (?=\S)/gi
  };

  function fixWidows(text, lang) {
    if (!text) return "";
    var out = String(text).replace(/ — /g, "\u00A0— ");
    var re = WIDOW_RE[lang === "en" ? "en" : "ru"];
    if (!re) return out;
    out = out.replace(re, "$1$2\u00A0");
    out = out.replace(re, "$1$2\u00A0");
    return out;
  }

  function fixWidowsHtml(html, lang) {
    var parts = String(html || "").split(/(<code\b[^>]*>[\s\S]*?<\/code>|<pre\b[^>]*>[\s\S]*?<\/pre>|<[^>]+>)/gi);
    for (var i = 0; i < parts.length; i += 2) {
      parts[i] = fixWidows(parts[i], lang);
    }
    return parts.join("");
  }

  var activeVersion = (function () {
    var m = document.querySelector('meta[name="wordstat-version"]');
    return m && m.content ? m.content.trim() : "0.1.0";
  })();

  var PHRASES = {
    ru: [
      "за 8 мс без переплаты",
      "прямо в терминале и ИИ",
      "с кэшем в SQLite WAL",
      "под контролем копеек"
    ],
    en: [
      "in 8 ms, zero waste",
      "in CLI & AI assistants",
      "with SQLite WAL caching",
      "down to every kopeck"
    ]
  };

  var SCENARIOS = {
    dynamics: {
      cmd: 'wordstat dynamics "кофемашина" --from 2025-12-01 --to 2026-12-31 --format table',
      badge: { ru: "0.02 ₽ · 1 API", en: "0.02 ₽ · 1 API" },
      title: { ru: "Динамика и кривая спроса", en: "Seasonal Curve & YoY Dynamics" },
      desc: {
        ru: "Автовыравнивание дат, спарклайн, индекс сезонности и многострочный ASCII-график",
        en: "Automatic calendar alignment, sparkline, seasonality ratio, and multi-line ASCII curve"
      },
      stdout: [
        'Динамика: «кофемашина»  ▃▂▂▁▁▂▃▄▅▆█▇▅  |  сезонность: 2.06x  |  YoY: +23.4%',
        ' 511809┤                                      ╭─╮       ',
        ' 474711┤                                    ╭─╯ ╰──╮    ',
        ' 437614┤                                  ╭─╯      ╰─╮  ',
        ' 400517┤                               ╭──╯          ╰─ ',
        ' 363419┤                           ╭───╯                ',
        ' 326322┼╮                      ╭───╯                    ',
        ' 289225┤╰───────╮          ╭───╯                        ',
        ' 252128┤        ╰──────────╯                           ',
        '╭────────────┬─────────┬─────────┬──────────────╮',
        '│ Дата       ┆  Показы ┆    Доля ┆ График       │',
        '╞════════════╪═════════╪═════════╪══════════════╡',
        '│ 2025-12-01 ┆ 320 000 ┆ 1.6000% ┆ ███████░░░░░ │',
        '│ 2026-04-01 ┆ 250 000 ┆ 1.2500% ┆ ██████░░░░░░ │',
        '│ 2026-10-01 ┆ 515 000 ┆ 2.5750% ┆ ████████████ │',
        '│ 2026-12-01 ┆ 395 000 ┆ 1.9750% ┆ █████████░░░ │',
        '╰────────────┴─────────┴─────────┴──────────────╯',
        'Выраженная сезонность (x2.06): пик 2026-10-01, спад 2026-04-01; YoY +23.4%.'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.02 ₽ (API: 1, кэш: 0) | траты 1ч: 0.04 ₽, 24ч: 0.04 ₽'
    },
    compare: {
      cmd: 'wordstat compare "Philips" "DeLonghi" "Jura" --with-dynamics --with-exact --format table',
      badge: { ru: "0.18 ₽ · 9 API", en: "0.18 ₽ · 9 API" },
      title: { ru: "Сравнение 2–20 фраз или брендов", en: "Compare 2–20 Brands (Share of Search)" },
      desc: {
        ru: "Доля спроса в категории, точная словоформа «!» и годовой темп роста YoY в одной таблице",
        en: "Side-by-side Share of Search %, optional strict word-form count, and YoY growth rate"
      },
      stdout: [
        'Сравнение спроса (3 фраз)  |  Сумма: 393 800',
        '╭───────────────┬─────────┬───────┬────────────┬────────────┬────────╮',
        '│ Фраза / бренд ┆  Показы ┆ Share ┆ График     ┆ Точная «!» ┆    YoY │',
        '╞═══════════════╪═════════╪═══════╪════════════╪════════════╪════════╡',
        '│ Philips       ┆ 198 400 ┆ 50.4% ┆ █████░░░░░ ┆     14 100 ┆  -3.9% │',
        '│ DeLonghi      ┆ 142 800 ┆ 36.3% ┆ ████░░░░░░ ┆     18 400 ┆ +30.9% │',
        '│ Jura          ┆  52 600 ┆ 13.4% ┆ █░░░░░░░░░ ┆      9 200 ┆ +31.7% │',
        '╰───────────────┴─────────┴───────┴────────────┴────────────┴────────╯',
        'Лидер спроса — «Philips» (50.4% Share of Search, 198 400 показов); быстрее всех растёт «Jura».'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.18 ₽ (API: 9, кэш: 0) | траты 1ч: 0.22 ₽, 24ч: 0.22 ₽'
    },
    top: {
      cmd: 'wordstat top "кофемашина" --format table',
      badge: { ru: "0.02 ₽ · 1 API", en: "0.02 ₽ · 1 API" },
      title: { ru: "Топ запросов, интент и минус-слова", en: "Top Queries, Intent & Negative Keywords" },
      desc: {
        ru: "Локальная разметка коммерческого и информационного спроса и мгновенный сбор минус-слов",
        en: "Zero-cost local intent classification (transactional, commercial, noise) and negative terms"
      },
      stdout: [
        'Фраза: «кофемашина»  |  Общий: 482 000  |  Адресуемый: 263 200  |  Шум: 10.4%',
        '╭─────────────────────────────────────────┬─────────┬──────────┬───────────────╮',
        '│ Фраза                                   ┆  Показы ┆ График   ┆ Интент        │',
        '╞═════════════════════════════════════════╪═════════╪══════════╪═══════════════╡',
        '│ купить кофемашину                       ┆ 124 500 ┆ ████████ ┆ transactional │',
        '│ кофемашина для дома                     ┆  68 200 ┆ ████░░░░ ┆ commercial    │',
        '│ кофемашина delonghi цена                ┆  41 900 ┆ ███░░░░░ ┆ transactional │',
        '│ рейтинг кофемашин отзывы                ┆  28 600 ┆ ██░░░░░░ ┆ informational │',
        '│ ремонт кофемашины своими руками         ┆  19 400 ┆ █░░░░░░░ ┆ noise         │',
        '│ кофемашина бесплатно скачать инструкцию ┆  11 200 ┆ █░░░░░░░ ┆ noise         │',
        '╰─────────────────────────────────────────┴─────────┴──────────┴───────────────╯',
        'Минус-слова: -руками -своими -бесплатно -скачать'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.02 ₽ (API: 1, кэш: 0) | траты 1ч: 0.02 ₽, 24ч: 0.02 ₽'
    },
    exact: {
      cmd: 'wordstat exact "купить кофемашину" --format table',
      badge: { ru: "0.06 ₽ · 3 API", en: "0.06 ₽ · 3 API" },
      title: { ru: "Матрёшка частотности Вордстата", en: "Wordstat Frequency Tiers Audit" },
      desc: {
        ru: "Замер широкого, фразового \"...\" и точного \"!...\" спроса с коэффициентом раздутия",
        en: "Measures broad vs quoted \"...\" vs strict \"!...\" word-form impressions side by side"
      },
      stdout: [
        'Матрёшка частотности: «купить кофемашину»  |  Раздутие: ×12.6',
        '╭────────────────┬───────────────────────┬─────────┬─────────┬────────────╮',
        '│ Тип            ┆ Запрос                ┆  Показы ┆ От базы ┆ График     │',
        '╞════════════════╪═══════════════════════╪═════════╪═════════╪════════════╡',
        '│ Широкая        ┆ купить кофемашину     ┆ 482 000 ┆  100.0% ┆ ██████████ │',
        '│ Фразовая "..." ┆ "купить кофемашину"   ┆  54 900 ┆   11.4% ┆ █░░░░░░░░░ │',
        '│ Точная "!..."  ┆ "!купить !кофемашину" ┆  38 400 ┆    8.0% ┆ █░░░░░░░░░ │',
        '╰────────────────┴───────────────────────┴─────────┴─────────┴────────────╯',
        'Сильное раздутие базовой частотности (×12.6): чистый точный спрос составляет 8.0% — опирайтесь на «"!форма"».'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.06 ₽ (API: 3, кэш: 0) | траты 1ч: 0.28 ₽, 24ч: 0.28 ₽'
    },
    devices: {
      cmd: 'wordstat devices "купить кофемашину" --format table',
      badge: { ru: "0.06 ₽ · 3 API", en: "0.06 ₽ · 3 API" },
      title: { ru: "Сплит по типам устройств", en: "Traffic Split Across Devices" },
      desc: {
        ru: "Соотношение desktop, phone и tablet с выводом для посадочной страницы и ставок",
        en: "Compares desktop, smartphone, and tablet impressions with actionable landing advice"
      },
      stdout: [
        'Сплит по устройствам: «купить кофемашину»  |  Всего: 482 000',
        '╭────────────────────┬─────────┬───────┬──────────────╮',
        '│ Устройство         ┆  Показы ┆  Доля ┆ График       │',
        '╞════════════════════╪═════════╪═══════╪══════════════╡',
        '│ Десктопы (desktop) ┆ 148 200 ┆ 30.7% ┆ ████░░░░░░░░ │',
        '│ Смартфоны (phone)  ┆ 312 400 ┆ 64.8% ┆ ████████░░░░ │',
        '│ Планшеты (tablet)  ┆  21 400 ┆  4.4% ┆ █░░░░░░░░░░░ │',
        '╰────────────────────┴─────────┴───────┴──────────────╯',
        'Мобильная ниша (64.8% смартфоны): критичны mobile-first лендинг, быстрая загрузка и кнопка звонка/мессенджера.'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.06 ₽ (API: 3, кэш: 0) | траты 1ч: 0.34 ₽, 24ч: 0.34 ₽'
    },
    dryrun: {
      cmd: 'wordstat --dry-run report "кофемашина" --exact-check --devices-split --format table',
      badge: { ru: "0 ₽ · preflight", en: "0 ₽ · preflight" },
      title: { ru: "Предпросмотр цены без запросов в API", en: "Zero-Network Cost & Cache Preflight" },
      desc: {
        ru: "Считает попадания в SQLite-кэш, число сетевых вызовов и проверку лимитов заранее",
        en: "Inspects local SQLite cache keys and budget caps before spending a single kopeck"
      },
      stdout: [
        'Предпросмотр стоимости (--dry-run, сеть не вызывалась)',
        '╭────────────────────┬──────────╮',
        '│ Метрика            ┆ Значение │',
        '╞════════════════════╪══════════╡',
        '│ Операция           ┆   report │',
        '│ Всего запросов     ┆        9 │',
        '│ В кэше (0 ₽)       ┆        0 │',
        '│ Новых в API        ┆        9 │',
        '│ Оценка стоимости   ┆   0.21 ₽ │',
        '│ Проходит ли бюджет ┆       да │',
        '╰────────────────────┴──────────╯'
      ].join('\n'),
      stderr: '[wordstat] --dry-run: 0 API-запросов, бюджет не списан | оценка: 0.21 ₽'
    },
    report_md: {
      cmd: 'wordstat report "кофемашина" --exact-check --devices-split --format markdown',
      badge: { ru: "0.21 ₽ · Mermaid", en: "0.21 ₽ · Mermaid" },
      title: { ru: "Отчёт в Markdown + Mermaid xychart-beta", en: "Consulting Markdown Report + Mermaid Charts" },
      desc: {
        ru: "Кластеры, смежный спрос за 0 ₽, минус-слова и диаграммы, которые рендерятся в ИИ-чатах",
        en: "Clusters, free associations upsells, negative words, and native Mermaid charts for LLMs"
      },
      stdout: [
        '# Отчёт по спросу: `кофемашина`',
        '',
        '| Метрика | Значение |',
        '| --- | ---: |',
        '| Общий спрос (totalCount) | 482000 |',
        '| Адресуемый спрос (топ) | 263200 |',
        '| Доля шума в топе | 10.4% (30600) |',
        '| Стоимость отчёта | 0.21 ₽ (API: 10, кэш: 0) |',
        '',
        '## Смежный спрос и точки допродажи (`0 ₽`)',
        '| Похожий запрос | Показы | Интент |',
        '| кофе в зернах арабика | 84 300 | Commercial |',
        '| капучинатор купить | 21 400 | Transactional |',
        '',
        '```mermaid',
        'xychart-beta',
        '    title "Динамика спроса"',
        '    x-axis ["2025-12", "2026-04", "2026-08", "2026-10", "2026-12"]',
        '    y-axis "Показы" 0 --> 515000',
        '    line [320000, 250000, 390000, 515000, 395000]',
        '```'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.21 ₽ (API: 10, кэш: 0) | траты 1ч: 0.55 ₽, 24ч: 0.55 ₽'
    },
    mcp: {
      cmd: 'printf \'{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}\\n\' | wordstat mcp',
      badge: { ru: "stdio JSON-RPC 2.0", en: "stdio JSON-RPC 2.0" },
      title: { ru: "Нативный MCP-сервер (12 инструментов)", en: "Native MCP Server (12 Tools & 5 Prompts)" },
      desc: {
        ru: "Плоские схемы без $ref, degraded-диагностика без ключей и чистый stdout под JSON-RPC",
        en: "Flat inline schemas without $ref, safe degraded diagnostics, and strict JSON-RPC stdout"
      },
      stdout: [
        '{',
        '  "jsonrpc": "2.0",',
        '  "id": 1,',
        '  "result": {',
        '    "protocolVersion": "2025-11-25",',
        '    "serverInfo": { "name": "yandex-wordstat-mcp", "version": "0.1.0" },',
        '    "capabilities": {',
        '      "tools": { "listChanged": false },',
        '      "prompts": { "listChanged": false },',
        '      "resources": { "listChanged": false, "subscribe": false }',
        '    }',
        '  }',
        '}',
        '',
        '// 12 tools (0 $ref, all 4 annotations):',
        '// top_requests, dynamics, regions, find_region, region_tree, cluster_phrases,',
        '// demand_report, compare_phrases, exact_demand, validate_phrase, raw_request, service_status'
      ].join('\n'),
      stderr: '[wordstat] mcp stdio ready · protocol 2025-11-25 · 12 tools · 0 telemetry'
    }
  };

  var ICONS = {
    check: '<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1Zm3.22 5.47-3.75 3.75a.65.65 0 0 1-.92 0L4.78 8.45a.65.65 0 0 1 .92-.92l1.31 1.31 3.29-3.29a.65.65 0 0 1 .92.92Z"/></svg>',
    minus: '<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1Zm-2.6 6.35h5.2a.65.65 0 1 1 0 1.3H5.4a.65.65 0 1 1 0-1.3Z"/></svg>',
    cross: '<svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><path d="M8 1a7 7 0 1 0 0 14A7 7 0 0 0 8 1Zm2.38 8.46a.65.65 0 1 1-.92.92L8 8.92l-1.46 1.46a.65.65 0 1 1-.92-.92L7.08 8 5.62 6.54a.65.65 0 1 1 .92-.92L8 7.08l1.46-1.46a.65.65 0 1 1 .92.92L8.92 8l1.46 1.46Z"/></svg>'
  };

  var COMPARE_DATA = {
    ru: {
      criteria: [
        "Скорость старта (M3 Max)",
        "Память RSS",
        "SQLite-кэш и лимиты ₽",
        "Защита от двойных списаний",
        "Аналитика (сравнение, «!», устройства)",
        "Визуализация в терминале и ИИ",
        "CLI и экспорт для Excel/Директа"
      ],
      items: {
        askads: {
          name: "askads/mcp-yandex-wordstat",
          shortAltText: "Популярный сервер на Node.js/TypeScript, требующий установленного Node.js и дающий базовые вызовы API без локального кэша и защиты бюджета.",
          shortShyText: "Нативный бинарник на Rust: старт в 19× быстрее, кэш SQLite WAL, бюджет в копейках, безопасные ретраи и готовый CLI + 12 MCP-инструментов.",
          whenAlt: [
            "Уже используете Node.js 20+ и нужен только минимальный прокси без кэша",
            "Достаточно базовых ответов API без сравнения брендов и матрёшки частотности",
            "Не требуется CLI с таблицами, --dry-run и экспортом CSV с BOM"
          ],
          whenShy: [
            "Нужен мгновенный старт 8.0 мс и экономия квоты за счёт SQLite-кэша",
            "Важен контроль бюджета в копейках и защита от повтора платных 5xx",
            "Нужны Share of Search, exact-аудит, кривые в терминале и Mermaid-графики"
          ],
          rows: [
            [["shy", "8.0 мс (нативный бинарник Rust)"], ["mid", "151.7 мс (Node.js runtime)"]],
            [["shy", "12.1 МБ пик RSS"], ["mid", "82.1 МБ пик RSS"]],
            [["shy", "SQLite WAL + копеечный ledger + --dry-run"], ["no", "Без локального кэша и бюджетных лимитов"]],
            [["shy", "429 ретрай с 1 оплатой; 5xx без дубля списаний"], ["no", "Нет бюджетной защиты при сбоях"]],
            [["shy", "compare, exact «!», devices, clusters, associations"], ["mid", "Только базовые ручки API без скоринга"]],
            [["shy", "comfy-table + rasciigraph + Mermaid xychart-beta"], ["no", "Сырой JSON без таблиц и графиков"]],
            [["shy", "Полноценный двуязычный CLI + UTF-8 BOM экспорт"], ["no", "Только MCP без самостоятельного CLI"]]
          ]
        },
        baltic: {
          name: "baltic-tea/yandex-wordstat-mcp",
          shortAltText: "Python-реализация поверх FastMCP. Рабочий вариант, если нужна именно Python-среда, но с долгим холодным стартом (~627 мс).",
          shortShyText: "В 78× быстрее на старте (8.0 мс вместо 627.1 мс), в 8.8× меньше памяти и ноль зависимостей на машине пользователя.",
          whenAlt: [
            "Нужна модификация серверной логики внутри существующего Python-проекта",
            "Время старта ~0.6 с и 107 МБ RAM на процесс не критичны",
            "Лимиты в копейках и локальный SQLite-кэш не требуются"
          ],
          whenShy: [
            "Один статический бинарник без uv, pip, virtualenv и конфликтов версий",
            "Высокая скорость CLI и экономия бюджета при частых вызовах агента",
            "Готовые отчёты, графики кривой, Share of Search и экспорт под Excel"
          ],
          rows: [
            [["shy", "8.0 мс холодный старт"], ["no", "627.1 мс (Python 3.12 + FastMCP)"]],
            [["shy", "12.1 МБ пик RSS"], ["no", "107.0 МБ пик RSS"]],
            [["shy", "SQLite WAL + атомарный контроль бюджета"], ["no", "Нет постоянного кэша и бюджетного ledger"]],
            [["shy", "Безопасный Retry-After и SSRF-проверка пути"], ["mid", "Базовая обработка HTTP без бюджетной политики"]],
            [["shy", "Кластеры, матрёшка «!», устройства, сравнение брендов"], ["mid", "Базовые вызовы API"]],
            [["shy", "Спарклайны, ASCII-кривые и Mermaid xychart-beta"], ["no", "Нет терминальных графиков и Mermaid"]],
            [["shy", "CLI + --dry-run + CSV --bom + RU/EN --help"], ["no", "Нет полноценного аналитического CLI"]]
          ]
        },
        cododel: {
          name: "cododel/yandex-wordstat-mcp",
          shortAltText: "TypeScript-сервер на Bun с быстрым JS-рантаймом (59 мс), ориентированный только на базовый MCP.",
          shortShyText: "В 7.3× быстрее на старте, в 4.3× легче по памяти, с локальным SQLite, копеечным контролем и расширенной SEO/Директ-аналитикой.",
          whenAlt: [
            "Используете Bun и достаточно простых вызовов Вордстата из MCP",
            "Не нужен локальный кэш, проверка бюджетов и экспорт CSV",
            "Аналитика ограничивается сырым JSON без группировки"
          ],
          whenShy: [
            "Без установки Bun/Node: чистый нативный бинарник CLI + MCP",
            "Учёт копеек, --dry-run и автоматический поиск «ё→е» регионов",
            "Готовые консультационные отчёты с графиками и минус-словами"
          ],
          rows: [
            [["shy", "8.0 мс"], ["ok", "59.0 мс (Bun/TS)"]],
            [["shy", "12.1 МБ"], ["mid", "52.5 МБ"]],
            [["shy", "SQLite WAL кэш + бюджет 1ч / 24ч"], ["no", "Нет SQLite ledger"]],
            [["shy", "Пре-валидация операторов и выравнивание дат"], ["mid", "Базовая обёртка над API"]],
            [["shy", "Share of Search, матрёшка, устройства, интенты"], ["no", "Нет встроенных аналитических сценариев"]],
            [["shy", "Таблицы + rasciigraph + Mermaid"], ["no", "Только текстовый JSON"]],
            [["shy", "CLI + экспорт для Excel / Яндекс Директа"], ["no", "Нет CLI-утилиты"]]
          ]
        },
        adam: {
          name: "977ADAM/yandex-wordstat-golang",
          shortAltText: "Компилируемый сервер на Go через HTTP-транспорт (13.4 мс): быстрый рантайм, но требует фонового HTTP-процесса.",
          shortShyText: "Ещё быстрее на старте (8.0 мс), работает по стандартному stdio без фонового HTTP-демона и включает полную SEO-аналитику.",
          whenAlt: [
            "В вашей инфраструктуре требуется именно HTTP /mcp сервер на Go",
            "Не нужен stdio-запуск «по требованию» или автономный CLI",
            "Достаточно базовых эндпоинтов без кэша в SQLite"
          ],
          whenShy: [
            "Классический stdio MCP с нулевой нагрузкой в простое",
            "Локальный SQLite WAL кэш, учёт копеек и --dry-run",
            "Графики тренда, сравнение брендов, точная «!» и экспорт с BOM"
          ],
          rows: [
            [["shy", "8.0 мс (stdio по требованию)"], ["ok", "13.4 мс (требует HTTP /mcp)"]],
            [["shy", "12.1 МБ RSS"], ["ok", "16.8 МБ RSS"]],
            [["shy", "SQLite WAL + учёт бюджета в копейках"], ["no", "Нет постоянного кэша и биллинга"]],
            [["shy", "Стоп-кран для платных 5xx + валидация операторов"], ["mid", "Базовый HTTP-клиент"]],
            [["shy", "compare, exact «!», devices, clusters, report"], ["no", "Без аналитики интентов и кластеризации"]],
            [["shy", "Терминальные кривые и Mermaid xychart-beta"], ["no", "Без визуализаций"]],
            [["shy", "17 подкоманд CLI + RU/EN справка + BOM CSV"], ["no", "Нет CLI-режима с таблицами и экспортом"]]
          ]
        },
        n1arko: {
          name: "N1arko/yandex-wordstat-mcp",
          shortAltText: "Ранний Python-проект со старым импортом FastMCP, который падает с ModuleNotFoundError на чистой установке mcp >= 1.0.",
          shortShyText: "Актуальная кодовая база с CI/CD, покрытием тестами ≥95%, совместимая с современной спецификацией MCP 2025-11-25.",
          whenAlt: [
            "Нужен старый минимальный пример кода на Python с ручным фиксом зависимостей",
            "Спецификация MCP, кэш и аналитические отчёты не имеют значения",
            "Планируете полностью переписать обвязку самостоятельно"
          ],
          whenShy: [
            "Работает сразу после скачивания на всех актуальных MCP-клиентах",
            "12 плоских инструментов, 5 промптов, 2 ресурса, 0 $ref в схемах",
            "Полная проверка clippy, cargo deny, gitleaks и покрытие тестами ≥95%"
          ],
          rows: [
            [["shy", "8.0 мс (работает из коробки)"], ["no", "Не стартует на современном mcp (ModuleNotFoundError)"]],
            [["shy", "12.1 МБ статический бинарник"], ["no", "Зависит от устаревших версий пакетов Python"]],
            [["shy", "SQLite кэш + копеечный ledger + лимиты"], ["no", "Отсутствуют"]],
            [["shy", "Strict CI/CD, SHA256 релизы и SSRF-защита"], ["no", "Нет автотестов и CI"]],
            [["shy", "Полный набор SEO и маркетинговой аналитики"], ["no", "Минимальный черновик"]],
            [["shy", "Графики терминала + Mermaid для чатов"], ["no", "Отсутствуют"]],
            [["shy", "Полноценный CLI и Excel BOM экспорт"], ["no", "Отсутствуют"]]
          ]
        }
      }
    },
    en: {
      criteria: [
        "Cold Startup (M3 Max)",
        "Peak Memory RSS",
        "SQLite Cache & Budget Caps",
        "Billing Error Protection",
        "Analytics (Compare, Exact, Devices)",
        "Terminal & Chat Charts",
        "Standalone CLI & Excel Export"
      ],
      items: {
        askads: {
          name: "askads/mcp-yandex-wordstat",
          shortAltText: "Popular Node.js/TypeScript wrapper requiring a Node runtime and offering raw API endpoints without local caching or budget tracking.",
          shortShyText: "Native Rust binary: 19× faster cold start, SQLite WAL cache, atomic kopeck ledger, safe retries, and full CLI + 12 MCP tools.",
          whenAlt: [
            "You already standardize on Node.js 20+ and only want raw API wrappers",
            "Brand comparisons, exact-match inflation, and device splits aren't needed",
            "You don't need a standalone CLI, --dry-run estimator, or BOM CSV export"
          ],
          whenShy: [
            "You want 8.0 ms startup and persistent SQLite caching across sessions",
            "You need kopeck-level spend caps and protection against billed 5xx retries",
            "You use Share of Search, exact checks, terminal curves, and Mermaid charts"
          ],
          rows: [
            [["shy", "8.0 ms (native Rust binary)"], ["mid", "151.7 ms (Node.js runtime)"]],
            [["shy", "12.1 MB peak RSS"], ["mid", "82.1 MB peak RSS"]],
            [["shy", "SQLite WAL cache + kopeck ledger + --dry-run"], ["no", "No local cache or spend caps"]],
            [["shy", "429 retry-after (single bill); no auto-retry on 5xx"], ["no", "No billing failure guard"]],
            [["shy", "compare, exact, devices, clusters, associations"], ["mid", "Raw endpoints without analytics"]],
            [["shy", "comfy-table + rasciigraph + Mermaid xychart-beta"], ["no", "Plain JSON only"]],
            [["shy", "Full bilingual CLI + UTF-8 BOM CSV export"], ["no", "MCP only"]]
          ]
        },
        baltic: {
          name: "baltic-tea/yandex-wordstat-mcp",
          shortAltText: "Python FastMCP implementation. Practical if you customize Python code, though cold startup takes ~627 ms.",
          shortShyText: "78× faster startup (8.0 ms vs 627.1 ms), 8.8× lower RSS, zero Python runtime dependencies, and built-in research tools.",
          whenAlt: [
            "You prefer modifying Python code directly inside an existing venv",
            "~0.6s startup delay and 107 MB RSS per session are acceptable",
            "Kopeck spend caps and persistent SQLite caching aren't needed"
          ],
          whenShy: [
            "Single static binary with zero uv/pip/virtualenv setup friction",
            "High CLI throughput plus automatic zero-cost repeat hits from SQLite",
            "Executive Markdown reports, ASCII curves, Share of Search, and CSV BOM"
          ],
          rows: [
            [["shy", "8.0 ms cold start"], ["no", "627.1 ms (Python 3.12 + FastMCP)"]],
            [["shy", "12.1 MB peak RSS"], ["no", "107.0 MB peak RSS"]],
            [["shy", "SQLite WAL cache + atomic budget ledger"], ["no", "No persistent SQLite ledger"]],
            [["shy", "Retry-After handling + path SSRF allowlist"], ["mid", "Basic HTTP errors"]],
            [["shy", "Clusters, exact tiers, device split, brand compare"], ["mid", "Basic API calls"]],
            [["shy", "Sparklines, ASCII curves, and Mermaid charts"], ["no", "No built-in charts"]],
            [["shy", "CLI + --dry-run + CSV --bom + RU/EN --help"], ["no", "No analytical CLI"]]
          ]
        },
        cododel: {
          name: "cododel/yandex-wordstat-mcp",
          shortAltText: "Bun/TypeScript MCP server with fast JS startup (59 ms) focused on core MCP tool forwarding.",
          shortShyText: "7.3× faster startup, 4.3× lighter memory, plus SQLite caching, kopeck billing controls, and full research automation.",
          whenAlt: [
            "You run Bun and only need thin MCP wrappers",
            "You don't need local response caching or hourly/daily spend limits",
            "Clustering, minus-words, and Excel exports happen in external tools"
          ],
          whenShy: [
            "Zero JS runtime needed — fast native Rust binary for CLI and MCP",
            "Built-in cost preview (--dry-run) and ё→е region normalization",
            "Ready-to-paste negative keywords, charts, and consulting Markdown"
          ],
          rows: [
            [["shy", "8.0 ms"], ["ok", "59.0 ms (Bun/TS)"]],
            [["shy", "12.1 MB"], ["mid", "52.5 MB"]],
            [["shy", "SQLite WAL cache + 1h / 24h limits"], ["no", "No SQLite ledger"]],
            [["shy", "Pre-call operator validation + calendar alignment"], ["mid", "Basic wrapper"]],
            [["shy", "Share of Search, exact, devices, intents"], ["no", "No research workflows"]],
            [["shy", "Tables + rasciigraph + Mermaid xychart-beta"], ["no", "JSON only"]],
            [["shy", "Full CLI + Direct/Excel BOM export"], ["no", "No CLI tool"]]
          ]
        },
        adam: {
          name: "977ADAM/yandex-wordstat-golang",
          shortAltText: "Compiled Go server over HTTP transport (13.4 ms): fast binary, designed around an always-on HTTP /mcp daemon.",
          shortShyText: "Even faster startup (8.0 ms) via zero-idle stdio MCP, plus persistent SQLite cache, kopeck caps, and full CLI workflows.",
          whenAlt: [
            "Your architecture specifically requires an HTTP /mcp endpoint in Go",
            "Zero-idle stdio client spawning and CLI commands are not needed",
            "Persistent caching and local budget accounting aren't required"
          ],
          whenShy: [
            "Native stdio MCP spawned on demand with zero idle background load",
            "Local SQLite WAL cache, kopeck ledger, and --dry-run estimation",
            "ASCII trend curves, Share of Search, exact tiers, and BOM CSV exports"
          ],
          rows: [
            [["shy", "8.0 ms (on-demand stdio)"], ["ok", "13.4 ms (requires HTTP /mcp daemon)"]],
            [["shy", "12.1 MB RSS"], ["ok", "16.8 MB RSS"]],
            [["shy", "SQLite WAL cache + kopeck ledger"], ["no", "No persistent cache or budget ledger"]],
            [["shy", "Billed-5xx protection + operator pre-check"], ["mid", "Standard HTTP client"]],
            [["shy", "compare, exact, devices, clusters, report"], ["no", "No analytics layer"]],
            [["shy", "Terminal curves & Mermaid charts"], ["no", "No charts"]],
            [["shy", "17 CLI subcommands + RU/EN help + BOM CSV"], ["no", "No interactive CLI"]]
          ]
        },
        n1arko: {
          name: "N1arko/yandex-wordstat-mcp",
          shortAltText: "Early Python prototype referencing legacy FastMCP imports; fails with ModuleNotFoundError on clean mcp >= 1.0 installs.",
          shortShyText: "Production-hardened Rust codebase with >=95% test coverage, passing CI, and full MCP 2025-11-25 schema compliance.",
          whenAlt: [
            "You specifically want an older minimal Python reference with manual pinning",
            "Modern MCP protocol compliance, caching, and charts aren't needed",
            "You plan to maintain custom dependency patches yourself"
          ],
          whenShy: [
            "Works out of the box across Antigravity (agy), Claude Desktop, Grok Build, and Windsurf",
            "12 flat inline tools (zero $ref, all 4 annotations), 5 prompts, 2 resources",
            "Full clippy, cargo deny, gitleaks, and >=95% line coverage enforcement"
          ],
          rows: [
            [["shy", "8.0 ms (works out of the box)"], ["no", "Fails startup on clean mcp >= 1.0 (ModuleNotFoundError)"]],
            [["shy", "12.1 MB static binary"], ["no", "Depends on legacy Python package versions"]],
            [["shy", "SQLite cache + kopeck caps"], ["no", "Absent"]],
            [["shy", "Strict CI/CD, SHA256 releases, SSRF guard"], ["no", "No tests or CI"]],
            [["shy", "Full SEO & demand consulting suite"], ["no", "Minimal prototype"]],
            [["shy", "Terminal curves + Mermaid charts"], ["no", "Absent"]],
            [["shy", "Full bilingual CLI + Excel BOM export"], ["no", "Absent"]]
          ]
        }
      }
    }
  };

  var DOC_ICONS = [
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20"/><path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z"/></svg>',
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>',
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" y1="19" x2="20" y2="19"/></svg>',
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/></svg>',
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/></svg>',
    '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><line x1="7" y1="9" x2="17" y2="9"/><line x1="7" y1="13" x2="13" y2="13"/></svg>'
  ];

  var DOCS_META = {
    ru: [
      ["README (Русский)", "Подробное руководство по установке, CLI-командам, MCP-клиентам, бюджетированию и бенчмаркам.", "README.md"],
      ["README (English)", "Full English documentation covering installation, CLI usage, MCP setup, and benchmarks.", "README.en.md"],
      ["SKILL.md", "Правила и сценарии работы для ИИ-агентов (Mermaid-графики, матрёшка «!», сравнение брендов).", "SKILL.md"],
      ["AGENTS.md", "Архитектурные ограничения, запрет panic/unwrap и требование >=95% покрытия тестами.", "AGENTS.md"],
      ["CONTRIBUTING.md & SECURITY.md", "Порядок контрибьюта, pre-commit проверки mise run check и политика безопасности.", "CONTRIBUTING.md"],
      ["llms-full.txt", "Сжатый машиночитаемый справочник всех команд, флагов, цен и замеров для LLM.", SITE_BASE + "llms-full.txt"]
    ],
    en: [
      ["README (Russian Default)", "Complete Russian documentation with CLI commands, MCP client setup, pricing, and benchmarks.", "README.md"],
      ["README (English)", "Full English documentation covering installation, CLI workflows, MCP tools, and Apple Silicon benchmarks.", "README.en.md"],
      ["SKILL.md", "Playbook for AI agents (Mermaid charts, exact-match audits, Share of Search, zero-cost associations).", "SKILL.md"],
      ["AGENTS.md", "Repository engineering invariants: zero unwrap/unsafe, strict stdout JSON-RPC, >=95% coverage.", "AGENTS.md"],
      ["CONTRIBUTING.md & SECURITY.md", "Contributor workflow, mise run check verification gate, and security policy.", "CONTRIBUTING.md"],
      ["llms-full.txt", "Compact LLM-friendly reference of every subcommand, global flag, kopeck cost rule, and benchmark.", SITE_BASE + "llms-full.txt"]
    ]
  };

  var I18N = {
    ru: {
      pageTitle: "yandex-wordstat-mcp (wordstat) — быстрый CLI и MCP-сервер для Яндекс Вордстата на Rust",
      pageDesc: "Нативный Rust CLI (wordstat) и MCP-сервер для Яндекс Вордстата (Search API v2): старт за 8 мс, кэш SQLite WAL, контроль бюджета в копейках, графики тренда, сравнение брендов и аудит матрёшки частотности.",
      ogTitle: "yandex-wordstat-mcp — быстрый CLI и MCP-сервер для Яндекс Вордстата",
      ogDesc: "Старт 8 мс, кэш SQLite WAL, учёт бюджета в копейках, --dry-run, ASCII-графики и Mermaid xychart-beta, 12 MCP-инструментов без телеметрии.",
      twTitle: "yandex-wordstat-mcp — быстрый CLI и MCP-сервер на Rust",
      twDesc: "Локальный SQLite-кэш, контроль бюджета в копейках, графики динамики, Share of Search, матрёшка частотности и 12 MCP-инструментов.",
      navAria: "Основная навигация",
      langAria: "Язык сайта",
      menuOpenAria: "Открыть меню",
      mobileNavAria: "Меню навигации",
      menuCloseAria: "Закрыть меню",
      showcaseAria: "Живые примеры вывода wordstat",
      scenarioTabsAria: "Сценарии работы CLI и MCP",
      compareTabsAria: "Сравнение с альтернативами",
      installTabsAria: "Способы установки",
      navScenarios: "Сценарии",
      navFeatures: "Возможности",
      navBench: "Скорость",
      navCompare: "Сравнение",
      navInstall: "Установка",
      navDocs: "Документация",
      mobResLabel: "Ресурсы",
      mobInstallLabel: "Подключить",
      mobAiSub: "Antigravity (agy) · Claude · Grok Build",
      heroStatic: "Спрос Вордстата",
      heroSubtitle: "Быстрый нативный CLI (<code>wordstat</code>) и MCP-сервер на Rust для Яндекс Вордстата (Search API v2): локальный кэш SQLite WAL, учёт бюджета в копейках, графики тренда, сравнение брендов и аудит матрёшки частотности.",
      ctaHeroInstall: "Установить",
      spec1: "PolyForm Strict 1.0.0 · Rust 1.89+",
      spec2: "8.0 мс старт · 12.1 МБ ОЗУ",
      spec3: "12 MCP-инструментов · Без телеметрии",
      scTabDyn: "Динамика",
      scTabCmp: "Сравнение",
      scTabTop: "Топ и минус",
      scTabExact: "Матрёшка \"!\"",
      scTabDev: "Устройства",
      scTabReport: "Отчёт + Mermaid",
      copyBtn: "Копировать",
      copiedBtn: "Скопировано",
      bentoHeading: "Аналитика спроса, графика и контроль бюджета из коробки",
      uiCacheHit: "Повторный запрос",
      b1Title: "Мгновенный нативный старт",
      b1Text: "Медиана холодного запуска MCP — 8.0 мс на Apple Silicon при 12.1 МБ RAM, без Node.js и Python venv.",
      b2Title: "Постоянный кэш в SQLite WAL",
      b2Text: "Каноническое кэширование ответов с TTL (24ч / 7д для дерева регионов) экономит бюджет и квоту RPH.",
      b3Title: "Бюджет в копейках и --dry-run",
      b3Text: "Атомарный ledger в целых копейках, цена каждого вызова в stderr и предпросмотр стоимости без запросов.",
      b4Title: "Графики в терминале и чатах",
      b4Text: "Многострочные кривые и спарклайны в CLI, плюс нативные Mermaid xychart-beta графики для ИИ-клиентов.",
      b5Title: "Сравнение 2–20 брендов",
      b5Text: "Доля спроса (Share of Search), опциональная точная «!»-частотность и темпы роста YoY в одной команде compare.",
      b6Title: "Матрёшка «!» и устройства",
      b6Text: "Аудит раздутия широкого спроса vs точной словоформы и распределение по десктопам, смартфонам и планшетам.",
      b7Title: "Смежный спрос и минус-слова",
      b7Text: "Авторазметка интентов, готовый список минус-слов и блок точек допродажи из associations бесплатно (0 ₽).",
      b8Title: "Экспорт с UTF-8 BOM для Excel",
      b8Text: "7 форматов вывода, пакеты через --stdin/--file и выгрузка готовых кластеров и минус-слов в CSV и TXT.",
      b9Title: "Двуязычный --help и шелл",
      b9Text: "Русская справка по умолчанию и английская по --lang en или WORDSTAT_LANG=en, плюс автодополнение оболочки.",
      hlHeading: "Надёжный MCP-слой и защита от ошибок API",
      hl1Title: "12 плоских инструментов и 5 промптов",
      hl1Text: "Все JSON-схемы inline без $ref и с 4 MCP-аннотациями для полной совместимости с Antigravity (agy), Claude, Grok Build и Windsurf.",
      uiRetryHead: "Защита квот и списаний",
      uiNo5xx: "Билл-опасные 5xx по умолч.",
      hl2Title: "Безопасные ретраи и SSRF-щит",
      hl2Text: "Автоматически повторяет 429 с одной оплатой и не повторяет биллируемые 5xx, защищая бюджет и ограничивая raw_request.",
      uiOpsHead: "Операторы, даты и ё→е",
      uiDatesRow: "Выравнивание weekly / monthly",
      uiRegionsRow: "Поиск регионов («Королев» → 20728)",
      hl3Title: "Умный пре-валидатор Вордстата",
      hl3Text: "Ловит запрещённые в dynamics операторы до запроса, выравнивает календарные недели/месяцы и ищет ID регионов по «ё→е» бесплатно.",
      hl4Title: "Надёжность и ноль телеметрии",
      hl4Text: "Покрытие строк тестами ≥95%, чистый stdout под JSON-RPC, аудит лицензий и ни байта телеметрии или личных данных.",
      benchHeading: "Реальные замеры на Apple M3 Max",
      benchDesc: "Холодный старт MCP-сервера до ответа initialize/tools (медиана из 10 прогонов) и пиковая память RSS процесса.",
      benchPill1: "8.0 мс холодный старт",
      benchPill2: "12.1 МБ пик RSS",
      benchPill3: "9.7 мс повторный CLI из кэша",
      benchPill4: "До 78× быстрее Python",
      benchTableCol: "MCP-сервер (протокол / рантайм)",
      benchMetricCol: "Медиана старта · Пик RSS",
      compareTitle: "Сравнение с аналогами на GitHub",
      compareDisclaimer: "Техническое сравнение по скорости запуска, защите бюджета, аналитике и CLI",
      cmpShowFull: "Показать подробное сравнение",
      cmpHideFull: "Скрыть подробное сравнение",
      faqTitle: "Частые вопросы",
      faq1Q: "Как считается стоимость запросов и зачем учёт бюджета в копейках?",
      faq1A: "В Search API v2 запросы topRequests и dynamics оцениваются в 0.02 ₽ (2 коп), regions — в 0.05 ₽ (5 коп), а getRegionsTree и попадания в SQLite-кэш стоят 0 ₽. Целочисленный ledger в копейках исключает погрешности float, печатает стоимость каждого вызова в stderr и блокирует превышение часового и суточного лимитов.",
      faq2Q: "Зачем нужен флаг --dry-run перед выполнением команды?",
      faq2A: "Флаг --dry-run проверяет локальный SQLite-кэш без единого сетевого запроса: заранее показывает сколько вызовов возьмутся из кэша (0 ₽), сколько пойдут в Yandex Cloud, ориентировочную цену и укладывается ли операция в бюджет.",
      faq3Q: "Как устроены графики в терминале и в ИИ-клиентах?",
      faq3A: "В терминале (--format table) wordstat строит аккуратные таблицы со скруглёнными рамками, спарклайнами и многострочными кривыми динамики с осями (rasciigraph). В --format markdown и ответах MCP добавляются диаграммы Mermaid xychart-beta, которые Antigravity (agy), Claude Desktop и GitHub рендерят в виде графиков.",
      faq4Q: "Как подключить wordstat к Antigravity (agy), Claude, Grok Build и CLI?",
      faq4A: "Один бинарный файл работает и в терминале (wordstat top ...), и как stdio MCP-сервер (wordstat mcp). Установите его один раз, затем пропишите command: wordstat и args: [\"mcp\"] с ключами WORDSTAT_API_KEY и WORDSTAT_FOLDER_ID в любом клиенте.",
      faq5Q: "Чем полезна команда wordstat exact (матрёшка частотности)?",
      faq5A: "Обычный Вордстат суммирует все вложенные словоформы и шлейфы. Команда exact (или MCP-инструмент exact_demand) одновременно замеряет широкую фразу, точную длину в кавычках (\"...\") и точную словоформу (\"!...\") и сразу показывает коэффициент раздутия спроса.",
      faq6Q: "Как переключить язык справки --help в терминале?",
      faq6A: "По умолчанию wordstat --help выводит справку на русском языке. Передайте --lang en (или задайте WORDSTAT_LANG=en в окружении), чтобы получить полную английскую справку.",
      faq7Q: "Как открыть экспортированную семантику в Excel без кракозябр?",
      faq7A: "Команда export --out semantics.csv (или глобальный флаг --bom с --format csv/tsv) автоматически добавляет маркер UTF-8 BOM, поэтому кириллица открывается корректно в Excel и импортируется в Яндекс Директ без перекодировки.",
      faq8Q: "Есть ли в бинарнике телеметрия или передача ключей на сторону?",
      faq8A: "Нет: код открыт для аудита и бесплатного некоммерческого использования под лицензией PolyForm Strict 1.0.0, все HTTP-вызовы идут строго в указанный Search API endpoint (с SSRF-валидацией пути), кэш и биллинг лежат локально в SQLite, а stdout в режиме MCP зарезервирован строго под JSON-RPC 2.0.",
      docsTitle: "Документация и гайды",
      docsDesc: "Полная документация на русском и английском, инструкции для ИИ-агентов и правила качества.",
      ctaBottomTitle: "Установить wordstat за минуту",
      installDesc: "Готовый бинарник с GitHub Releases, сборка через cargo или mise и готовая конфигурация для любого MCP-клиента.",
      ctaDownload: "Скачать релиз",
      installOr: "быстрый старт и настройка MCP",
      instTabBin: "Установка бинаря",
      instTabMcp: "Подключить MCP",
      instTabCli: "Примеры CLI",
      cargoNote: "Один бинарник подходит сразу для терминала и для всех MCP-клиентов. Готовые архивы для macOS arm64, Linux x86_64/arm64 и Windows с SHA256SUMS.txt доступны в Releases.",
      mcpNote: "Разницы в установке под разные клиенты нет: каждый вызывает один и тот же <code>wordstat mcp</code> (через JSON-конфиг или команду регистрации). Поддерживаются алиасы <code>YC_SEARCH_API_KEY</code>, <code>YC_FOLDER_ID</code> и <code>WORDSTAT_IAM_TOKEN</code>.",
      cliNote: "Файлы --out автоматически получают UTF-8 BOM для Excel и Яндекс Директа; в --format markdown генерируются диаграммы Mermaid.",
      envSummary: "Переменные окружения кэша, лимитов бюджета и языка (env)",
      footerTagline: "Быстрый CLI и MCP-сервер на Rust для Яндекс Вордстата.",
      ftColProd: "Продукт",
      ftColComp: "Сравнение",
      ftColRes: "Ресурсы",
      ftColProj: "Проект"
    },
    en: {
      pageTitle: "yandex-wordstat-mcp (wordstat) — Fast Native Rust CLI & MCP Server for Yandex Wordstat",
      pageDesc: "Fast native Rust CLI (wordstat) and stdio MCP server for Yandex Wordstat (Search API v2): 8 ms cold start, SQLite WAL cache, kopeck budget ledger, terminal curves, brand Share of Search, and exact-match tiers.",
      ogTitle: "yandex-wordstat-mcp — Fast Native Rust CLI & MCP Server for Yandex Wordstat",
      ogDesc: "8 ms startup, SQLite WAL cache, kopeck budget ledger, --dry-run preview, terminal curves & Mermaid charts, 12 MCP tools with zero telemetry.",
      twTitle: "yandex-wordstat-mcp — Fast Rust CLI & MCP Server",
      twDesc: "Local SQLite cache, atomic kopeck spend tracking, demand dynamics curves, Share of Search, exact-match tiers, and 12 MCP tools.",
      navAria: "Primary navigation",
      langAria: "Site language",
      menuOpenAria: "Open menu",
      mobileNavAria: "Navigation menu",
      menuCloseAria: "Close menu",
      showcaseAria: "Live captured wordstat CLI and MCP outputs",
      scenarioTabsAria: "CLI and MCP workflow scenarios",
      compareTabsAria: "Compare alternatives",
      installTabsAria: "Installation methods",
      navScenarios: "Scenarios",
      navFeatures: "Features",
      navBench: "Benchmarks",
      navCompare: "Compare",
      navInstall: "Install",
      navDocs: "Docs",
      mobResLabel: "Resources",
      mobInstallLabel: "Setup",
      mobAiSub: "Antigravity (agy) · Claude · Grok Build",
      heroStatic: "Wordstat Demand",
      heroSubtitle: "Fast native Rust CLI (<code>wordstat</code>) and MCP server for Yandex Wordstat (Search API v2): SQLite WAL caching, kopeck budget ledger, trend curves, brand Share of Search, and exact-match audit.",
      ctaHeroInstall: "Install",
      spec1: "PolyForm Strict 1.0.0 · Rust 1.89+",
      spec2: "8.0 ms start · 12.1 MB RSS",
      spec3: "12 MCP tools · Zero telemetry",
      scTabDyn: "Dynamics",
      scTabCmp: "Compare",
      scTabTop: "Top & Minus",
      scTabExact: "Exact Tiers",
      scTabDev: "Devices",
      scTabReport: "Report + Mermaid",
      copyBtn: "Copy",
      copiedBtn: "Copied",
      bentoHeading: "Search Analytics, Visual Charts, and Budget Guardrails Built In",
      uiCacheHit: "Cache hit",
      b1Title: "Instant Native Startup",
      b1Text: "8.0 ms median cold start on Apple Silicon with 12.1 MB peak RSS — no Node.js or Python venv required.",
      b2Title: "Persistent SQLite WAL Cache",
      b2Text: "Canonical response caching with configurable TTL (24h search / 7d region tree) saves budget and RPH quota.",
      b3Title: "Kopeck Ledger & --dry-run",
      b3Text: "Exact integer kopeck tracking, per-call cost to stderr, and zero-network --dry-run budget estimation.",
      b4Title: "Terminal Curves & Mermaid Charts",
      b4Text: "Multi-line terminal curves and sparklines in CLI plus native Mermaid xychart-beta charts for AI clients.",
      b5Title: "Compare 2–20 Brands",
      b5Text: "Share of Search %, optional strict \"!\" word-form count, and YoY growth rate in one compare command.",
      b6Title: "Exact-Match Tiers & Devices",
      b6Text: "Expose broad vs \"quoted\" vs \"!exact\" inflation along with desktop, phone, and tablet demand share.",
      b7Title: "Free Associations & Minus Words",
      b7Text: "Automatic intent classification, negative keyword extraction, and adjacent upsell ideas at 0 RUB.",
      b8Title: "Excel-Ready UTF-8 BOM CSV",
      b8Text: "7 output formats, --stdin/--file batching, and clustered ad groups exported cleanly to CSV and TXT.",
      b9Title: "Bilingual --help & Completions",
      b9Text: "Russian --help by default and English via --lang en or WORDSTAT_LANG=en, plus zsh/bash/fish completions.",
      hlHeading: "Hardened MCP Protocol & Quota Safety",
      hl1Title: "12 Flat Tools & 5 Prompts",
      hl1Text: "Every tool exposes an inline JSON Schema with zero $ref and all 4 MCP annotations for seamless client interop.",
      uiRetryHead: "Quota & Billing Safety",
      uiNo5xx: "Billed 5xx by default",
      hl2Title: "Safe Retries & SSRF Guard",
      hl2Text: "Retries 429 with single billing while never auto-retrying billed 5xx, keeping raw_request locked to v2/wordstat/*.",
      uiOpsHead: "Operators, Dates & yo-folding",
      uiDatesRow: "Weekly / monthly auto-align",
      uiRegionsRow: "Region lookup («Королев» → 20728)",
      hl3Title: "Smart Pre-Call Validation",
      hl3Text: "Catches unsupported dynamics operators before billing, aligns calendar periods, and searches regions offline for 0 RUB.",
      hl4Title: "Zero Telemetry & Verified Rust",
      hl4Text: ">=95% line coverage, zero unwrap/panic/unsafe in production code, pure JSON-RPC stdout, and zero telemetry.",
      benchHeading: "Measured Benchmarks on Apple M3 Max",
      benchDesc: "Cold MCP startup through initialize/tools response (median of 10 runs) and peak process RSS memory.",
      benchPill1: "8.0 ms cold start",
      benchPill2: "12.1 MB peak RSS",
      benchPill3: "9.7 ms cached CLI repeat",
      benchPill4: "Up to 78× faster than Python",
      benchTableCol: "MCP Server (transport / runtime)",
      benchMetricCol: "Median Startup · Peak RSS",
      compareTitle: "How It Compares on GitHub",
      compareDisclaimer: "Technical comparison across startup latency, billing safety, local analytics, and CLI",
      cmpShowFull: "Show full comparison",
      cmpHideFull: "Hide full comparison",
      faqTitle: "Frequently Asked Questions",
      faq1Q: "How are request costs calculated and why track kopecks in SQLite?",
      faq1A: "In Yandex Cloud Search API v2, topRequests and dynamics estimate at 0.02 RUB (2 kop), regions at 0.05 RUB (5 kop), and getRegionsTree or SQLite cache hits cost 0 RUB. Integer kopeck accounting avoids float rounding drift, reports every call cost to stderr, and enforces hourly/daily spend caps.",
      faq2Q: "What does --dry-run do before running a command?",
      faq2A: "--dry-run hashes canonical payloads against the local SQLite cache without making any network requests, telling you upfront how many queries are cached (0 RUB), how many hit the API, and whether budget limits allow it.",
      faq3Q: "How do terminal curves and chat Mermaid charts work?",
      faq3A: "With --format table, wordstat prints rounded Unicode tables with sparklines and multi-line ASCII curves (rasciigraph). With --format markdown and MCP responses, it embeds Mermaid xychart-beta charts rendered natively in Antigravity (agy), Claude Desktop, and GitHub.",
      faq4Q: "How do I connect wordstat to Antigravity (agy), Claude, Grok Build, or Codex?",
      faq4A: "A single static binary serves both the CLI (wordstat top ...) and stdio MCP mode (wordstat mcp). Install it once, then point any MCP client to command: wordstat and args: [\"mcp\"] with WORDSTAT_API_KEY and WORDSTAT_FOLDER_ID.",
      faq5Q: "Why run wordstat exact (frequency tiers)?",
      faq5A: "Standard broad Wordstat counts aggregate nested phrases and inflections. wordstat exact (or MCP exact_demand) queries broad, \"quoted\", and \"!exact\" together to reveal the true demand inflation factor.",
      faq6Q: "How do I switch CLI --help between Russian and English?",
      faq6A: "wordstat --help defaults to Russian. Pass --lang en or set WORDSTAT_LANG=en in your shell environment for full English CLI help.",
      faq7Q: "How does CSV export avoid broken Cyrillic characters in Excel?",
      faq7A: "export --out semantics.csv (or passing global --bom with --format csv/tsv) automatically prepends a UTF-8 BOM marker so Excel opens Cyrillic columns cleanly out of the box.",
      faq8Q: "Is there any telemetry or third-party data collection?",
      faq8A: "None. Source-available under PolyForm Strict 1.0.0 for free noncommercial use and security audit: traffic goes strictly to your configured Search API endpoint, SQLite stays local, and MCP stdout speaks strict JSON-RPC 2.0.",
      docsTitle: "Documentation & Guides",
      docsDesc: "Full bilingual documentation, AI agent skills, and strict engineering guidelines.",
      ctaBottomTitle: "Install wordstat in a minute",
      installDesc: "Prebuilt binaries on GitHub Releases, cargo install from source, and drop-in configs for every major MCP client.",
      ctaDownload: "Download Release",
      installOr: "quick start & MCP setup",
      instTabBin: "Install Binary",
      instTabMcp: "Connect MCP",
      instTabCli: "CLI Examples",
      cargoNote: "One static binary serves both CLI and every MCP client. Prebuilt archives for macOS arm64, Linux x86_64/arm64, and Windows with SHA256SUMS.txt are published in Releases.",
      mcpNote: "Installation does not differ per client — every client runs the same <code>wordstat mcp</code> command via JSON or CLI registration. Also accepts <code>YC_SEARCH_API_KEY</code>, <code>YC_FOLDER_ID</code>, and <code>WORDSTAT_IAM_TOKEN</code>.",
      cliNote: "Files written via --out include UTF-8 BOM automatically for Excel & Direct; --format markdown embeds Mermaid xychart-beta charts.",
      envSummary: "Cache TTL, rate-limit, spend-cap, and language environment variables",
      footerTagline: "Fast native Rust CLI & MCP server for Yandex Wordstat.",
      ftColProd: "Product",
      ftColComp: "Compare",
      ftColRes: "Resources",
      ftColProj: "Project"
    }
  };

  var HTML_KEYS = { heroSubtitle: true, cargoNote: false, mcpNote: true };
  var currentScenario = "dynamics";
  var phraseIdx = 0;
  var activeCmpKey = "askads";
  var compareExpanded = false;

  function currentLang() {
    return document.documentElement.lang === "en" ? "en" : "ru";
  }

  function detectInitialLang() {
    try {
      var qp = new URLSearchParams(window.location.search).get("lang");
      if (qp === "ru" || qp === "en") return qp;
      var saved = window.localStorage.getItem(STORAGE_LANG);
      if (saved === "ru" || saved === "en") return saved;
    } catch (_) {}
    return "ru";
  }

  function applyVersionToDom(ver) {
    activeVersion = ver;
    var tagUrl = "https://github.com/" + REPO + "/releases/tag/v" + ver;
    var meta = document.querySelector('meta[name="wordstat-version"]');
    if (meta) meta.setAttribute("content", ver);
    document.querySelectorAll("[data-release-link]").forEach(function (a) {
      a.setAttribute("href", tagUrl);
    });
    document.querySelectorAll("[data-version='prefix']").forEach(function (el) {
      el.textContent = "v" + ver;
    });
    document.querySelectorAll("[data-footer-meta]").forEach(function (el) {
      el.textContent = "yandex-wordstat-mcp · PolyForm Strict 1.0.0 · v" + ver;
    });
  }

  function refreshLatestVersionFromGitHub() {
    var now = Date.now();
    try {
      var raw = window.sessionStorage.getItem(STORAGE_VER_CACHE);
      if (raw) {
        var cached = JSON.parse(raw);
        if (cached && cached.ver && now - (cached.ts || 0) < 900000) {
          if (cached.ver !== activeVersion) applyVersionToDom(cached.ver);
          return;
        }
      }
    } catch (_) {}
    if (typeof window.fetch !== "function") return;
    window.fetch("https://api.github.com/repos/" + REPO + "/releases/latest", {
      headers: { Accept: "application/vnd.github+json" }
    })
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (data) {
        if (!data || !data.tag_name) return;
        var v = String(data.tag_name).replace(/^v/, "").trim();
        if (!/^\d+\.\d+\.\d+(?:[-+][A-Za-z0-9.]+)?$/.test(v)) return;
        try {
          window.sessionStorage.setItem(STORAGE_VER_CACHE, JSON.stringify({ ver: v, ts: Date.now() }));
        } catch (_) {}
        if (v !== activeVersion) applyVersionToDom(v);
      })
      .catch(function () {});
  }

  function renderScenario(key, lang) {
    var item = SCENARIOS[key] || SCENARIOS.dynamics;
    currentScenario = key in SCENARIOS ? key : "dynamics";

    var cmdEl = document.getElementById("term-cmd-text");
    var badgeEl = document.getElementById("term-cost-badge");
    var preEl = document.getElementById("term-pre");
    var errEl = document.getElementById("term-stderr");
    var capTitle = document.getElementById("cap-title");
    var capDesc = document.getElementById("cap-desc");

    if (cmdEl) cmdEl.textContent = item.cmd;
    if (badgeEl) badgeEl.textContent = (item.badge && item.badge[lang]) || "";
    if (preEl) preEl.textContent = item.stdout;
    if (errEl) errEl.textContent = item.stderr || "";
    if (capTitle) capTitle.textContent = fixWidows(item.title[lang] || item.title.ru, lang);
    if (capDesc) capDesc.textContent = fixWidows(item.desc[lang] || item.desc.ru, lang);

    document.querySelectorAll("[data-scenario]").forEach(function (btn) {
      var on = btn.getAttribute("data-scenario") === currentScenario;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", on ? "true" : "false");
    });
  }

  function renderDocs(lang) {
    var grid = document.getElementById("docs-grid");
    if (!grid) return;
    var items = DOCS_META[lang] || DOCS_META.ru;
    grid.innerHTML = "";
    items.forEach(function (entry, idx) {
      var a = document.createElement("a");
      a.className = "doc-item";
      a.href = entry[2].indexOf("http") === 0 ? entry[2] : BLOB_BASE + entry[2];
      a.target = "_blank";
      a.rel = "noopener noreferrer";

      var icon = document.createElement("span");
      icon.className = "doc-icon";
      icon.setAttribute("aria-hidden", "true");
      icon.innerHTML = DOC_ICONS[idx % DOC_ICONS.length];

      var body = document.createElement("span");
      body.className = "doc-body";

      var title = document.createElement("span");
      title.className = "doc-title";
      title.textContent = fixWidows(entry[0], lang);

      var desc = document.createElement("span");
      desc.className = "doc-desc";
      desc.textContent = fixWidows(entry[1], lang);

      body.appendChild(title);
      body.appendChild(desc);
      a.appendChild(icon);
      a.appendChild(body);
      grid.appendChild(a);
    });
  }

  function syncCompareToggle(lang) {
    var dict = I18N[lang] || I18N.ru;
    var card = document.getElementById("compare-card");
    var btn = document.getElementById("compare-toggle-btn");
    var lbl = document.getElementById("compare-toggle-label");
    if (card) card.classList.toggle("is-expanded", compareExpanded);
    if (btn) btn.setAttribute("aria-expanded", compareExpanded ? "true" : "false");
    if (lbl) lbl.textContent = fixWidows(compareExpanded ? dict.cmpHideFull : dict.cmpShowFull, lang);
  }

  function renderComparison(lang) {
    var langData = COMPARE_DATA[lang] || COMPARE_DATA.ru;
    var cols = document.getElementById("compare-columns");
    var active = langData.items[activeCmpKey];
    if (!cols || !active) return;

    cols.innerHTML = "";

    var rightBg = document.createElement("div");
    rightBg.className = "compare-right-bg";
    rightBg.setAttribute("aria-hidden", "true");
    cols.appendChild(rightBg);

    var headAlt = document.createElement("div");
    headAlt.className = "cmp-head is-alt";
    var hAlt = document.createElement("h3");
    hAlt.textContent = fixWidows((lang === "en" ? "Choose " : "Выбирайте ") + active.name, lang);
    headAlt.appendChild(hAlt);
    cols.appendChild(headAlt);

    var headShy = document.createElement("div");
    headShy.className = "cmp-head is-shy";
    headShy.innerHTML = '<svg class="brand-mark" width="19" height="19" viewBox="0 0 32 32" fill="none" aria-hidden="true"><path d="M6.5 14.5Q16.5 13 25.5 6" stroke="currentColor" stroke-width="3.6" stroke-linecap="round"/><line x1="6.5" y1="22.6" x2="6.5" y2="26.5" stroke="currentColor" stroke-width="3.6" stroke-linecap="round"/><line x1="16" y1="19.8" x2="16" y2="26.5" stroke="currentColor" stroke-width="3.6" stroke-linecap="round"/><line x1="25.5" y1="14.1" x2="25.5" y2="26.5" stroke="currentColor" stroke-width="3.6" stroke-linecap="round"/></svg><h3></h3>';
    headShy.querySelector("h3").textContent = fixWidows(lang === "en" ? "Choose wordstat" : "Выбирайте wordstat", lang);
    cols.appendChild(headShy);

    var sumAlt = document.createElement("p");
    sumAlt.className = "cmp-summary is-alt";
    sumAlt.textContent = fixWidows(active.shortAltText, lang);
    cols.appendChild(sumAlt);

    var sumShy = document.createElement("p");
    sumShy.className = "cmp-summary is-shy";
    sumShy.textContent = fixWidows(active.shortShyText, lang);
    cols.appendChild(sumShy);

    var checkSvg = '<span class="choice-check" aria-hidden="true"><svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3"><polyline points="20 6 9 17 4 12"/></svg></span>';

    var listAlt = document.createElement("ul");
    listAlt.className = "choice-list is-alt";
    active.whenAlt.forEach(function (t) {
      var li = document.createElement("li");
      li.innerHTML = checkSvg + "<span></span>";
      li.querySelector("span:last-child").textContent = fixWidows(t, lang);
      listAlt.appendChild(li);
    });
    cols.appendChild(listAlt);

    var listShy = document.createElement("ul");
    listShy.className = "choice-list is-shy";
    active.whenShy.forEach(function (t) {
      var li = document.createElement("li");
      li.innerHTML = checkSvg + "<span></span>";
      li.querySelector("span:last-child").textContent = fixWidows(t, lang);
      listShy.appendChild(li);
    });
    cols.appendChild(listShy);

    var lastIdx = active.rows.length - 1;
    active.rows.forEach(function (pair, idx) {
      var critText = fixWidows(langData.criteria[idx], lang);
      var rowNum = String(idx + 4);

      var cellAlt = document.createElement("div");
      cellAlt.className = "cmp-detail-cell is-alt" + (idx === lastIdx ? " is-last" : "");
      cellAlt.style.setProperty("--row", rowNum);

      var cCritAlt = document.createElement("span");
      cCritAlt.className = "cmp-criterion";
      cCritAlt.textContent = critText;
      cellAlt.appendChild(cCritAlt);

      var cMobAlt = document.createElement("span");
      cMobAlt.className = "cmp-mobile-col";
      cMobAlt.textContent = active.name;
      cellAlt.appendChild(cMobAlt);

      var status = pair[1][0];
      var iconHtml = status === "ok" ? ICONS.check : (status === "mid" ? ICONS.minus : ICONS.cross);
      var cls = status === "ok" ? "is-ok" : (status === "mid" ? "is-mid" : "is-no");
      var altRow = document.createElement("div");
      altRow.className = "cmp-cell";
      altRow.innerHTML = '<span class="cmp-icon ' + cls + '">' + iconHtml + '</span><span></span>';
      var altSpan = altRow.querySelector("span:last-child");
      altSpan.textContent = fixWidows(pair[1][1], lang);
      if (status === "no") altSpan.className = "cmp-text-muted";
      cellAlt.appendChild(altRow);
      cols.appendChild(cellAlt);

      var cellShy = document.createElement("div");
      cellShy.className = "cmp-detail-cell is-shy" + (idx === lastIdx ? " is-last" : "");
      cellShy.style.setProperty("--row", rowNum);

      var cCritShy = document.createElement("span");
      cCritShy.className = "cmp-criterion";
      cCritShy.textContent = critText;
      cellShy.appendChild(cCritShy);

      var cMobShy = document.createElement("span");
      cMobShy.className = "cmp-mobile-col";
      cMobShy.textContent = "yandex-wordstat-mcp";
      cellShy.appendChild(cMobShy);

      var shyRow = document.createElement("div");
      shyRow.className = "cmp-cell";
      shyRow.innerHTML = '<span class="cmp-icon is-shy">' + ICONS.check + '</span><span></span>';
      shyRow.querySelector("span:last-child").textContent = fixWidows(pair[0][1], lang);
      cellShy.appendChild(shyRow);
      cols.appendChild(cellShy);
    });

    syncCompareToggle(lang);

    document.querySelectorAll("[data-cmp-tab]").forEach(function (btn) {
      var on = btn.getAttribute("data-cmp-tab") === activeCmpKey;
      btn.classList.toggle("is-active", on);
      btn.setAttribute("aria-selected", on ? "true" : "false");
    });
  }

  function syncLangUrl(lang, fromUserClick) {
    try {
      if (!window.history || typeof window.history.replaceState !== "function") return;
      if (typeof window.URLSearchParams !== "function") return;
      var params = new URLSearchParams(window.location.search);
      if (lang === "en") {
        params.set("lang", "en");
      } else if (lang === "ru" && fromUserClick) {
        params.delete("lang");
      }
      var qs = params.toString();
      var next = window.location.pathname + (qs ? "?" + qs : "") + window.location.hash;
      var current = window.location.pathname + window.location.search + window.location.hash;
      if (next !== current) {
        window.history.replaceState(null, "", next);
      }
    } catch (_) {}
  }

  function applyLang(lang, fromUserClick) {
    var dict = I18N[lang] || I18N.ru;
    document.documentElement.lang = lang;
    document.title = dict.pageTitle;
    var canonicalUrl = SITE_BASE + (lang === "en" ? "?lang=en" : "");
    var metaDesc = document.querySelector('meta[name="description"]');
    if (metaDesc && dict.pageDesc) metaDesc.setAttribute("content", dict.pageDesc);
    var canonicalLink = document.querySelector('link[rel="canonical"]');
    if (canonicalLink) canonicalLink.setAttribute("href", canonicalUrl);
    var ogTitle = document.querySelector('meta[property="og:title"]');
    if (ogTitle && dict.ogTitle) ogTitle.setAttribute("content", dict.ogTitle);
    var ogDesc = document.querySelector('meta[property="og:description"]');
    if (ogDesc && dict.ogDesc) ogDesc.setAttribute("content", dict.ogDesc);
    var ogUrl = document.querySelector('meta[property="og:url"]');
    if (ogUrl) ogUrl.setAttribute("content", canonicalUrl);
    var ogLocale = document.querySelector('meta[property="og:locale"]');
    if (ogLocale) ogLocale.setAttribute("content", lang === "en" ? "en_US" : "ru_RU");
    var twTitle = document.querySelector('meta[name="twitter:title"]');
    if (twTitle && dict.twTitle) twTitle.setAttribute("content", dict.twTitle);
    var twDesc = document.querySelector('meta[name="twitter:description"]');
    if (twDesc && dict.twDesc) twDesc.setAttribute("content", dict.twDesc);
    try {
      window.localStorage.setItem(STORAGE_LANG, lang);
    } catch (_) {}
    syncLangUrl(lang, Boolean(fromUserClick));
    document.querySelectorAll("[data-scroll-top]").forEach(function (el) {
      el.setAttribute("href", lang === "en" ? "./?lang=en" : "./");
    });

    document.querySelectorAll("[data-i18n]").forEach(function (el) {
      var key = el.getAttribute("data-i18n");
      if (!(key in dict)) return;
      if (HTML_KEYS[key]) {
        el.innerHTML = fixWidowsHtml(dict[key], lang);
      } else {
        el.textContent = fixWidows(dict[key], lang);
      }
    });

    document.querySelectorAll("[data-i18n-aria]").forEach(function (el) {
      var key = el.getAttribute("data-i18n-aria");
      if (key in dict) el.setAttribute("aria-label", dict[key]);
    });

    document.querySelectorAll("[data-set-lang]").forEach(function (btn) {
      var active = btn.getAttribute("data-set-lang") === lang;
      btn.classList.toggle("is-active", active);
      btn.setAttribute("aria-pressed", active ? "true" : "false");
    });

    document.querySelectorAll(".copy-btn, .terminal-copy-btn").forEach(function (btn) {
      if (!btn.classList.contains("is-copied")) {
        btn.textContent = dict.copyBtn;
      }
    });

    var phraseEl = document.getElementById("hero-phrase");
    if (phraseEl) {
      var list = PHRASES[lang] || PHRASES.ru;
      phraseEl.querySelectorAll(".hero-phrase-item.is-exit").forEach(function (n) { n.remove(); });
      var curItem = phraseEl.querySelector(".hero-phrase-item.is-current") || phraseEl.querySelector(".hero-phrase-item");
      var phraseTxt = fixWidows(list[phraseIdx % list.length], lang);
      if (curItem) {
        curItem.textContent = phraseTxt;
      } else {
        var span = document.createElement("span");
        span.className = "hero-phrase-item is-current";
        span.textContent = phraseTxt;
        phraseEl.textContent = "";
        phraseEl.appendChild(span);
      }
    }

    renderScenario(currentScenario, lang);
    renderDocs(lang);
    renderComparison(lang);
    applyVersionToDom(activeVersion);
  }

  function setupMobileOverlay() {
    var toggle = document.getElementById("menu-toggle");
    var closeBtn = document.getElementById("mobile-close");
    var overlay = document.getElementById("mobile-overlay");
    var themeMeta = document.querySelector('meta[name="theme-color"]');
    if (!toggle || !overlay) return;

    function setOpen(open) {
      toggle.setAttribute("aria-expanded", open ? "true" : "false");
      if (open) {
        var toggleRect = toggle.getBoundingClientRect();
        var sw = window.innerWidth - document.documentElement.clientWidth;
        document.documentElement.classList.add("menu-open");
        document.body.style.paddingRight = sw > 0 ? sw + "px" : "";
        overlay.removeAttribute("hidden");
        overlay.scrollTop = 0;
        var pr = Math.max(18, Math.round(overlay.clientWidth - toggleRect.right));
        overlay.style.setProperty("--close-pr", pr + "px");
        if (themeMeta) themeMeta.setAttribute("content", "#1c1c1e");
      } else {
        overlay.setAttribute("hidden", "");
        document.documentElement.classList.remove("menu-open");
        document.body.style.paddingRight = "";
        overlay.style.removeProperty("--close-pr");
        if (themeMeta) themeMeta.setAttribute("content", "#f9f9f9");
      }
    }

    toggle.addEventListener("click", function () {
      setOpen(overlay.hasAttribute("hidden"));
    });
    if (closeBtn) {
      closeBtn.addEventListener("click", function () { setOpen(false); });
    }
    overlay.addEventListener("click", function (e) {
      if (e.target === overlay) setOpen(false);
    });
    overlay.querySelectorAll("a, [data-set-lang]").forEach(function (el) {
      el.addEventListener("click", function () { setOpen(false); });
    });
    document.addEventListener("keydown", function (e) {
      if (e.key === "Escape") setOpen(false);
    });
    window.addEventListener("resize", function () {
      if (window.innerWidth > 960) setOpen(false);
    });
  }

  function scrollChildX(container, child) {
    if (!container || !child) return;
    if (container.scrollWidth <= container.clientWidth + 1) return;
    var left = child.offsetLeft - (container.clientWidth - child.offsetWidth) / 2;
    var maxScroll = container.scrollWidth - container.clientWidth;
    var clamped = Math.max(0, Math.min(maxScroll, left));
    container.scrollTo({ left: clamped, behavior: "smooth" });
  }

  function setupEdgeFade(el) {
    if (!el) return function () {};
    function update() {
      var maxScroll = el.scrollWidth - el.clientWidth;
      if (maxScroll <= 2) {
        el.style.setProperty("--fade-start", "0px");
        el.style.setProperty("--fade-end", "0px");
        return;
      }
      var sl = el.scrollLeft;
      el.style.setProperty("--fade-start", sl > 2 ? "48px" : "0px");
      el.style.setProperty("--fade-end", sl < maxScroll - 2 ? "48px" : "0px");
    }
    el.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    if (typeof window.ResizeObserver === "function") {
      new window.ResizeObserver(update).observe(el);
    }
    update();
    window.setTimeout(update, 80);
    return update;
  }

  function setupPhraseRotator() {
    var el = document.getElementById("hero-phrase");
    if (!el) return;
    if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    window.setInterval(function () {
      if (document.hidden) return;
      el.querySelectorAll(".hero-phrase-item.is-exit").forEach(function (n) { n.remove(); });
      var prev = el.querySelector(".hero-phrase-item.is-current");
      var list = PHRASES[currentLang()] || PHRASES.ru;
      phraseIdx = (phraseIdx + 1) % list.length;

      var next = document.createElement("span");
      next.className = "hero-phrase-item is-enter";
      next.textContent = fixWidows(list[phraseIdx], currentLang());
      el.appendChild(next);
      void next.offsetHeight;

      if (prev) {
        prev.classList.remove("is-current");
        prev.classList.add("is-exit");
        window.setTimeout(function () {
          if (prev.parentNode === el) prev.remove();
        }, 1180);
      }
      next.classList.remove("is-enter");
      next.classList.add("is-current");
    }, 5400);
  }

  function setupScenarioTabs() {
    var scrollWrap = document.getElementById("scenario-tabs-scroll");
    var refreshFade = setupEdgeFade(scrollWrap);
    document.querySelectorAll("[data-scenario]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        var key = btn.getAttribute("data-scenario") || "dynamics";
        renderScenario(key, currentLang());
        scrollChildX(scrollWrap, btn);
        refreshFade();
      });
    });

    var termCopyBtn = document.getElementById("term-copy-btn");
    if (termCopyBtn) {
      termCopyBtn.addEventListener("click", function () {
        var item = SCENARIOS[currentScenario] || SCENARIOS.dynamics;
        var text = item.cmd || "";
        var copiedLabel = I18N[currentLang()].copiedBtn;
        var onCopied = function () {
          termCopyBtn.classList.add("is-copied");
          termCopyBtn.textContent = copiedLabel;
          window.setTimeout(function () {
            termCopyBtn.classList.remove("is-copied");
            termCopyBtn.textContent = I18N[currentLang()].copyBtn;
          }, 1600);
        };
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(text).then(onCopied).catch(function () {});
        }
      });
    }
  }

  function setupCompareTabs() {
    var scrollWrap = document.getElementById("compare-tabs-scroll");
    var refreshFade = setupEdgeFade(scrollWrap);
    document.querySelectorAll("[data-cmp-tab]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        activeCmpKey = btn.getAttribute("data-cmp-tab") || "askads";
        renderComparison(currentLang());
        scrollChildX(scrollWrap, btn);
        refreshFade();
      });
    });
    var toggleBtn = document.getElementById("compare-toggle-btn");
    if (toggleBtn) {
      toggleBtn.addEventListener("click", function () {
        compareExpanded = !compareExpanded;
        syncCompareToggle(currentLang());
      });
    }
    document.querySelectorAll("[data-jump-cmp]").forEach(function (a) {
      a.addEventListener("click", function () {
        activeCmpKey = a.getAttribute("data-jump-cmp") || "askads";
        renderComparison(currentLang());
      });
    });
  }

  function setupInstallTabs() {
    var tabs = document.querySelectorAll(".install-tab");
    var panes = document.querySelectorAll(".install-pane");
    tabs.forEach(function (tab) {
      tab.addEventListener("click", function () {
        var target = tab.getAttribute("data-tab");
        tabs.forEach(function (t) {
          var isSel = t === tab;
          t.classList.toggle("is-active", isSel);
          t.setAttribute("aria-selected", isSel ? "true" : "false");
        });
        panes.forEach(function (p) {
          p.classList.toggle("is-active", p.getAttribute("data-pane") === target);
        });
      });
    });
  }

  function setupCopyButtons() {
    document.querySelectorAll(".copy-btn").forEach(function (btn) {
      btn.addEventListener("click", function () {
        var targetId = btn.getAttribute("data-copy-target");
        var codeEl = targetId ? document.getElementById(targetId) : null;
        if (!codeEl) return;
        var text = codeEl.textContent || "";
        var copiedLabel = I18N[currentLang()].copiedBtn;
        var onCopied = function () {
          btn.classList.add("is-copied");
          btn.textContent = copiedLabel;
          window.setTimeout(function () {
            btn.classList.remove("is-copied");
            btn.textContent = I18N[currentLang()].copyBtn;
          }, 1600);
        };
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(text).then(onCopied).catch(function () {});
        }
      });
    });
  }

  function setupScrollTopLinks() {
    if (window.location.hash === "#top") {
      window.scrollTo(0, 0);
      try {
        if (window.history && typeof window.history.replaceState === "function") {
          window.history.replaceState(null, "", window.location.pathname + window.location.search);
        }
      } catch (_) {}
    }

    document.querySelectorAll("[data-scroll-top]").forEach(function (link) {
      link.addEventListener("click", function (e) {
        if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
        e.preventDefault();
        var reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        window.scrollTo({ top: 0, behavior: reduced ? "auto" : "smooth" });
        if (window.location.hash) {
          try {
            if (window.history && typeof window.history.replaceState === "function") {
              window.history.replaceState(null, "", window.location.pathname + window.location.search);
            }
          } catch (_) {}
        }
      });
    });
  }

  document.addEventListener("DOMContentLoaded", function () {
    document.querySelectorAll("[data-set-lang]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        applyLang(btn.getAttribute("data-set-lang"), true);
      });
    });
    setupMobileOverlay();
    setupPhraseRotator();
    setupScenarioTabs();
    setupCompareTabs();
    setupInstallTabs();
    setupCopyButtons();
    setupScrollTopLinks();
    applyLang(detectInitialLang(), false);
    refreshLatestVersionFromGitHub();
  });
})();
