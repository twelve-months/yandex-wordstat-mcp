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
      "для CLI и ИИ-агентов",
      "до 78 раз быстрее аналогов",
      "с кэшем в SQLite WAL",
      "с контролем расходов",
      "экспорт в Excel и Директ"
    ],
    en: [
      "for CLI & AI agents",
      "up to 78 times faster",
      "with SQLite WAL cache",
      "with budget controls",
      "export to Excel & Direct"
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
    diff: {
      cmd: 'wordstat diff "кофемашина" --format table',
      badge: { ru: "0.00 ₽ · 0 API", en: "0.00 RUB · 0 API" },
      title: { ru: "Сравнение с прошлым снимком (diff)", en: "Historical Snapshot Diff" },
      desc: {
        ru: "Показывает новые, выбывшие, растущие и падающие фразы или регионы поверх истории SQLite",
        en: "Tracks newly emerged, dropped, rising, and declining keywords or regions from SQLite history"
      },
      stdout: [
        'Сдвиги спроса (diff): «кофемашина»  |  482 000 -> 515 000 (+6.8%)',
        '╭────────┬──────────────────────────────┬──────────┬──────────┬──────────╮',
        '│ Статус ┆ Фраза                        ┆     Было ┆    Стало ┆    Сдвиг │',
        '╞════════╪══════════════════════════════╪══════════╪══════════╪══════════╡',
        '│ рост   ┆ купить кофемашину            ┆  124 500 ┆  148 900 ┆  +24 400 │',
        '│ новая  ┆ кофемашина с капучинатором   ┆        — ┆   19 200 ┆  +19 200 │',
        '│ спад   ┆ кофемашина капсульная отзывы ┆   31 400 ┆   24 100 ┆   -7 300 │',
        '╰────────┴──────────────────────────────┴──────────┴──────────┴──────────╯',
        'Спрос изменился: +33 000 (+6.8%); новых фраз: 1, выбыло: 0, выросло: 1, снизилось: 1.'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.00 ₽ (API: 0, кэш: 1) | траты 1ч: 0.04 ₽, 24ч: 0.04 ₽'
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
      cmd: 'wordstat top "кофемашина" --dedupe-order --format table',
      badge: { ru: "0.02 ₽ · 1 API · dedupe", en: "0.02 ₽ · 1 API · dedupe" },
      title: { ru: "Топ запросов, интент и дедупликация", en: "Top Queries, Intent & Word-Order Dedupe" },
      desc: {
        ru: "Локальная разметка интентов, схлопывание дублей порядка слов (--dedupe-order) и сбор минус-слов",
        en: "Zero-cost intent tagging, word-order duplicate folding (--dedupe-order), and negative keywords"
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
      cmd: 'wordstat exact "купить кофемашину" --strict-order --format table',
      badge: { ru: "0.08 ₽ · 4 API", en: "0.08 ₽ · 4 API" },
      title: { ru: "Матрёшка частотности (до 4 уровней)", en: "Wordstat Frequency Tiers (up to 4)" },
      desc: {
        ru: "Замер широкого, фразового \"...\", точного \"!...\" и строгого порядка слов (--strict-order, \"[!...]\")",
        en: "Measures broad, quoted \"...\", strict \"!...\", and fixed word-order (--strict-order, \"[!...]\") tiers"
      },
      stdout: [
        'Матрёшка частотности: «купить кофемашину»  |  Раздутие: в 12.6 раза',
        '╭────────────────┬─────────────────────────┬─────────┬─────────┬────────────╮',
        '│ Тип            ┆ Запрос                  ┆  Показы ┆ От базы ┆ График     │',
        '╞════════════════╪═════════════════════════╪═════════╪═════════╪════════════╡',
        '│ Широкая        ┆ купить кофемашину       ┆ 482 000 ┆  100.0% ┆ ██████████ │',
        '│ Фразовая "..." ┆ "купить кофемашину"     ┆  54 900 ┆   11.4% ┆ █░░░░░░░░░ │',
        '│ Точная "!..."  ┆ "!купить !кофемашину"   ┆  38 400 ┆    8.0% ┆ █░░░░░░░░░ │',
        '│ Порядок "[!]"  ┆ "[!купить !кофемашину]" ┆  34 100 ┆    7.1% ┆ █░░░░░░░░░ │',
        '╰────────────────┴─────────────────────────┴─────────┴─────────┴────────────╯',
        'Сильное раздутие базовой частотности (в 12.6 раза): чистый точный спрос составляет 8.0% — опирайтесь на «"!форма"».'
      ].join('\n'),
      stderr: '[wordstat] стоимость: 0.08 ₽ (API: 4, кэш: 0) | траты 1ч: 0.30 ₽, 24ч: 0.30 ₽'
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
      badge: { ru: "0 ₽ · preflight", en: "0 RUB · preflight" },
      title: { ru: "Предпросмотр цены без запросов в API", en: "Zero-Network Cost & Cache Preflight" },
      desc: {
        ru: "Проверяет попадания в SQLite-кэш, число сетевых вызовов и лимиты бюджета заранее",
        en: "Checks local SQLite cache keys and spend limits before making any API call"
      },
      stdout: [
        'Предпросмотр стоимости (--dry-run, сеть не вызывалась)',
        '╭────────────────────┬──────────╮',
        '│ Метрика            ┆ Значение │',
        '╞════════════════════╪══════════╡',
        '│ Операция           ┆   report │',
        '│ Всего запросов     ┆        8 │',
        '│ В кэше (0 ₽)       ┆        0 │',
        '│ Новых в API        ┆        8 │',
        '│ Оценка стоимости   ┆   0.19 ₽ │',
        '│ Проходит ли бюджет ┆       да │',
        '╰────────────────────┴──────────╯'
      ].join('\n'),
      stderr: '[wordstat] --dry-run: 0 API-запросов, бюджет не списан | оценка: 0.19 ₽'
    },
    report_md: {
      cmd: 'wordstat report "кофемашина" --exact-check --devices-split --svg trend.svg --html report.html --format markdown',
      badge: { ru: "0.19 ₽ · charts-rs + HTML", en: "0.19 ₽ · charts-rs + HTML" },
      title: { ru: "Отчёт в Markdown, SVG (charts-rs) и HTML", en: "Markdown, SVG (charts-rs) & Printable HTML Report" },
      desc: {
        ru: "Кластеры с типом страницы, смежный спрос за 0 ₽, минус-слова, pure-Rust SVG и печатный HTML со словарём метрик",
        en: "Page-type clusters, free associations, negative words, pure-Rust SVG charts, printable HTML with glossary, and Mermaid"
      },
      stdout: [
        '# Отчёт по спросу: `кофемашина`',
        '',
        '| Метрика | Значение |',
        '| --- | ---: |',
        '| Общий спрос (totalCount) | 482000 |',
        '| Адресуемый спрос (топ) | 263200 |',
        '| Доля шума в топе | 10.4% (30600) |',
        '| Стоимость отчёта | 0.19 ₽ (API: 9, кэш: 0) |',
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
      stderr: '[wordstat] стоимость: 0.19 ₽ (API: 9, кэш: 0) | траты 1ч: 0.53 ₽, 24ч: 0.53 ₽'
    },
    export_csv: {
      cmd: 'wordstat export "кофемашина" --out semantics.csv --minus-out minus.txt --format table',
      badge: { ru: 'UTF-8 BOM · Excel', en: 'UTF-8 BOM · Excel' },
      title: { ru: 'Экспорт семантики в Excel и Яндекс Директ', en: 'Export Semantics to Excel & Yandex Direct' },
      desc: {
        ru: 'Автоматический UTF-8 BOM без кракозябр, кластеры групп объявлений и отдельный файл минус-слов (--from-file оффлайн за 0 ₽)',
        en: 'Automatic UTF-8 BOM for clean Cyrillic in Excel, clustered ad groups, and negative-keyword TXT (0 RUB offline via --from-file)'
      },
      stdout: [
        'Экспорт завершён: semantics.csv (UTF-8 BOM) + minus.txt  |  Кластеров: 4  |  Строк: 38',
        '╭─────────────────────────┬──────────────────────────────┬─────────┬───────────────╮',
        '│ Группа объявлений       ┆ Фраза                        ┆  Показы ┆ Интент        │',
        '╞═════════════════════════╪══════════════════════════════╪═════════╪═══════════════╡',
        '│ Коммерция · купить      ┆ купить кофемашину            ┆ 124 500 ┆ transactional │',
        '│ Назначение · дома       ┆ кофемашина для дома          ┆  68 200 ┆ commercial    │',
        '│ Бренд · delonghi        ┆ кофемашина delonghi цена     ┆  41 900 ┆ transactional │',
        '│ Инфо · отзывы           ┆ рейтинг кофемашин отзывы     ┆  28 600 ┆ informational │',
        '╰─────────────────────────┴──────────────────────────────┴─────────┴───────────────╯',
        'minus.txt: -руками -своими -бесплатно -скачать -инструкция -б/у'
      ].join('\n'),
      stderr: '[wordstat] записано: semantics.csv (UTF-8 BOM) и minus.txt (6 слов) | стоимость: 0.02 ₽ (0 ₽ с --from-file)'
    },
    mcp: {
      cmd: 'printf \'{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}\\n\' | wordstat mcp',
      badge: { ru: "13 tools · stdio / HTTP", en: "13 tools · stdio / HTTP" },
      title: { ru: "Нативный MCP-сервер (13 инструментов)", en: "Native MCP Server (13 Tools & 5 Prompts)" },
      desc: {
        ru: "Плоские схемы без $ref, экономия контекста, машинные ошибки schemaVersion и --http для локальных сетей",
        en: "Flat schemas without $ref, context caps, structured schemaVersion errors, and optional loopback HTTP"
      },
      stdout: [
        '{',
        '  "jsonrpc": "2.0",',
        '  "id": 1,',
        '  "result": {',
        '    "protocolVersion": "2025-11-25",',
        '    "serverInfo": { "name": "yandex-wordstat-mcp", "title": "Yandex Wordstat MCP", "version": "0.1.0" },',
        '    "capabilities": {',
        '      "tools": { "listChanged": false },',
        '      "prompts": { "listChanged": false },',
        '      "resources": { "listChanged": false, "subscribe": false }',
        '    }',
        '  }',
        '}',
        '',
        '// 13 tools (0 $ref, all 4 annotations, ok/schemaVersion: 1, context caps):',
        '// top_requests, dynamics, regions, find_region, region_tree, cluster_phrases,',
        '// demand_report, compare_phrases, demand_diff, exact_demand, validate_phrase, raw_request, service_status'
      ].join('\n'),
      stderr: '[wordstat] mcp stdio ready · protocol 2025-11-25 · 13 tools · 0 telemetry'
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
        "SQLite-кэш, diff и лимиты ₽",
        "Защита от двойных списаний",
        "Аналитика (compare, diff, «!», устройства)",
        "Визуализация в терминале и ИИ",
        "CLI, HTTP MCP и экспорт Excel"
      ],
      items: {
        askads: {
          name: "askads/mcp-yandex-wordstat",
          shortAltText: "Сервер на Node.js и TypeScript: нужен установленный Node.js, даёт базовые вызовы API без локального кэша и защиты бюджета.",
          shortShyText: "Нативный бинарник на Rust без Node.js (install.sh / .ps1): старт в 19 раз быстрее, кэш SQLite WAL + diff, лимиты расходов, безопасные ретраи, CLI и 13 MCP-инструментов.",
          whenAlt: [
            "Уже используете Node.js 20+ и нужен только минимальный прокси без кэша",
            "Достаточно базовых ответов API без сравнения брендов, diff и матрёшки частотности",
            "Не требуется CLI с таблицами, --dry-run и экспортом CSV с BOM"
          ],
          whenShy: [
            "Нужен мгновенный старт 8.0 мс, установка без зависимостей и SQLite-кэш + diff",
            "Важен контроль расходов на API и защита от повтора платных 5xx",
            "Нужны Share of Search, exact-аудит, кривые в терминале и Mermaid-графики"
          ],
          rows: [
            [["shy", "8.0 мс (нативный бинарник Rust)"], ["mid", "151.7 мс (Node.js runtime)"]],
            [["shy", "12.1 МБ пик RSS"], ["mid", "82.1 МБ пик RSS"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Без локального кэша, diff и бюджетных лимитов"]],
            [["shy", "429 ретрай с 1 оплатой; 5xx без дубля списаний"], ["no", "Нет бюджетной защиты при сбоях"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Только базовые ручки API без скоринга"]],
            [["shy", "comfy-table + rasciigraph + charts-rs SVG + HTML-отчёт + Mermaid"], ["no", "Сырой JSON без таблиц и графиков"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Только MCP без самостоятельного CLI"]]
          ]
        },
        baltic: {
          name: "baltic-tea/yandex-wordstat-mcp",
          shortAltText: "Python-реализация на FastMCP. Подойдёт, если вы правите сервер под Python, но холодный старт занимает ~627 мс.",
          shortShyText: "В 78 раз быстрее на старте (8.0 мс вместо 627.1 мс), в 8.8 раза меньше памяти, кэш SQLite + diff и ни одной внешней зависимости.",
          whenAlt: [
            "Нужна модификация серверной логики внутри существующего Python-проекта",
            "Время старта ~0.6 с и 107 МБ RAM на процесс не критичны",
            "Лимиты расходов, история diff и локальный SQLite-кэш не требуются"
          ],
          whenShy: [
            "Один статический бинарник (install.sh / .ps1) без uv, pip, virtualenv и Python",
            "Высокая скорость CLI и экономия бюджета за счёт кэша и diff в SQLite",
            "Готовые отчёты, графики кривой, Share of Search и экспорт под Excel"
          ],
          rows: [
            [["shy", "8.0 мс холодный старт"], ["no", "627.1 мс (Python 3.12 + FastMCP)"]],
            [["shy", "12.1 МБ пик RSS"], ["no", "107.0 МБ пик RSS"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Нет постоянного кэша, diff и бюджетного ledger"]],
            [["shy", "Безопасный Retry-After и SSRF-проверка пути"], ["mid", "Базовая обработка HTTP без бюджетной политики"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Базовые вызовы API"]],
            [["shy", "Спарклайны, ASCII-кривые, charts-rs SVG/HTML и Mermaid"], ["no", "Нет терминальных графиков, SVG/HTML и Mermaid"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Нет полноценного аналитического CLI"]]
          ]
        },
        cododel: {
          name: "cododel/yandex-wordstat-mcp",
          shortAltText: "TypeScript-сервер на Bun с быстрым JS-рантаймом (59 мс), но работает только как базовый MCP.",
          shortShyText: "В 7.3 раза быстрее на старте и в 4.3 раза легче по памяти, с SQLite + diff, контролем бюджета и готовыми сценариями для SEO и Директа.",
          whenAlt: [
            "Используете Bun и достаточно простых вызовов Вордстата из MCP",
            "Не нужен локальный кэш, diff, проверка бюджетов и экспорт CSV",
            "Аналитика ограничивается сырым JSON без группировки"
          ],
          whenShy: [
            "Без установки Bun/Node: чистый нативный бинарник CLI + MCP (install.sh / .ps1)",
            "Лимиты расходов, история diff, --dry-run и поиск регионов по названию",
            "Готовые консультационные отчёты с графиками и минус-словами"
          ],
          rows: [
            [["shy", "8.0 мс"], ["ok", "59.0 мс (Bun/TS)"]],
            [["shy", "12.1 МБ"], ["mid", "52.5 МБ"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Нет полноценного кэша и diff в SQLite"]],
            [["shy", "Пре-валидация операторов и выравнивание дат"], ["mid", "Базовая обёртка над API"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["no", "Нет встроенных аналитических сценариев"]],
            [["shy", "Таблицы + rasciigraph + charts-rs SVG/HTML + Mermaid"], ["no", "Только текстовый JSON"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Нет CLI-утилиты"]]
          ]
        },
        adam: {
          name: "977ADAM/yandex-wordstat-mcp-golang",
          shortAltText: "Сервер на Go через HTTP-транспорт (13.4 мс): быстрый бинарник, но требует фонового HTTP-процесса без stdio и CLI.",
          shortShyText: "Ещё быстрее на старте (8.0 мс), работает по stdio без фона и в локальном HTTP (--http), с кэшем diff, лимитами ₽ и 18 командами CLI.",
          whenAlt: [
            "Нужна кодовая база именно на Go с минимальным набором базовых ручек",
            "Автономный CLI, stdio-режим по требованию и снимки diff не нужны",
            "Достаточно базовых эндпоинтов без кэша, бюджета и визуализаций"
          ],
          whenShy: [
            "Выбор между stdio MCP без простоя и опциональным --http на 127.0.0.1",
            "Локальный SQLite WAL кэш, снимки diff, контроль расходов и --dry-run",
            "18 подкоманд CLI, Share of Search, графики, точная «!» и BOM CSV"
          ],
          rows: [
            [["shy", "8.0 мс (stdio по требованию + опц. --http)"], ["ok", "13.4 мс (только HTTP /mcp)"]],
            [["shy", "12.1 МБ RSS"], ["ok", "16.8 МБ RSS"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Нет постоянного кэша, diff и биллинга"]],
            [["shy", "Стоп-кран для платных 5xx + валидация операторов"], ["mid", "Базовый HTTP-клиент"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["no", "Без аналитики интентов и кластеризации"]],
            [["shy", "Терминальные кривые, charts-rs SVG/HTML и Mermaid"], ["no", "Без визуализаций"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Нет CLI-режима с таблицами и экспортом"]]
          ]
        },
        n1arko: {
          name: "N1arko/yandex-wordstat-mcp",
          shortAltText: "Ранний Python-прототип со старыми импортами FastMCP: падает с ModuleNotFoundError на чистой установке mcp >= 1.0.",
          shortShyText: "Актуальный код с CI/CD, покрытием тестами ≥95%, готовыми бинарниками (install.sh / .ps1) и поддержкой MCP 2025-11-25.",
          whenAlt: [
            "Нужен старый минимальный пример кода на Python с ручным фиксом зависимостей",
            "Спецификация MCP, кэш, diff и аналитические отчёты не имеют значения",
            "Планируете полностью переписать обвязку самостоятельно"
          ],
          whenShy: [
            "Работает сразу после установки (без Rust и Python) во всех актуальных клиентах",
            "13 плоских инструментов, 5 промптов, 2 ресурса, 0 $ref и server.json",
            "Полная проверка clippy, cargo deny, gitleaks и покрытие тестами ≥95%"
          ],
          rows: [
            [["shy", "8.0 мс (работает из коробки)"], ["no", "Не стартует на современном mcp (ModuleNotFoundError)"]],
            [["shy", "12.1 МБ статический бинарник"], ["no", "Зависит от устаревших версий пакетов Python"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Отсутствуют"]],
            [["shy", "Strict CI/CD, SHA256 релизы и SSRF-защита"], ["no", "Нет автотестов и CI"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["no", "Минимальный черновик"]],
            [["shy", "Графики терминала, charts-rs SVG/HTML + Mermaid"], ["no", "Отсутствуют"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Отсутствуют"]]
          ]
        },
        marketscore: {
          name: "marketscore/marketscore-wordstat-mcp",
          shortAltText: "Облачный SaaS-прокси через npx mcp-remote с OAuth и платной прослойкой: наценка 6–12 раз поверх тарифа Яндекса.",
          shortShyText: "Прямые запросы к вашему Yandex Cloud по официальной цене без посредников, локальный кэш SQLite + diff, CLI и открытый код.",
          whenAlt: [
            "Нужен облачный хостинг без создания сервисного аккаунта в Yandex Cloud",
            "Готовы оплачивать посредническую наценку и передавать запросы стороннему серверу",
            "Локальный CLI, SQLite-кэш, diff и жёсткие бюджетные стоп-краны не нужны"
          ],
          whenShy: [
            "Работа напрямую со своими ключами Yandex Cloud без наценки 6–12 раз",
            "Все данные, кэш и история снимков diff хранятся локально в SQLite",
            "Нативный бинарник 8.0 мс для 18 команд CLI, Excel (--bom) и stdio/--http MCP"
          ],
          rows: [
            [["shy", "8.0 мс локально на вашей машине"], ["no", "Облачный SaaS-прокси через npx mcp-remote"]],
            [["shy", "12.1 МБ без Node.js и посредников"], ["no", "Node.js + удалённый OAuth SaaS-сервер"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Закрытая биллинг-прослойка с наценкой 6–12 раз"]],
            [["shy", "Открытый аудит, 0 телеметрии, прямая связь с API Яндекса"], ["no", "Внешний SaaS-сервер и закрытый бэкенд"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Определяется облачным API сервиса"]],
            [["shy", "Таблицы с рамками, ASCII-кривые, charts-rs SVG/HTML и Mermaid"], ["no", "Только текстовые ответы MCP"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Только удалённый MCP без CLI"]]
          ]
        },
        stufently: {
          name: "stufently/yandex-mcp",
          shortAltText: "JS/Node-монорепозиторий сразу для 5 API Яндекса (94 инструмента, плагин Claude). Пакет Wordstat запускается из исходников без SQLite diff и CLI.",
          shortShyText: "Один бинарник на Rust (8.0 мс) специально под Вордстат: SQLite WAL + diff, лимиты ₽, без ретраев платных 5xx, 18 команд CLI, SVG/HTML и BOM CSV.",
          whenAlt: [
            "Нужен единый монорепозиторий сразу для Вебмастера, Метрики, Директа, Search и Wordstat",
            "Готовы ставить Node.js ≥22 / Bun и запускать пакет Вордстата из клона репозитория",
            "Дисковый SQLite-кэш, diff снимков, лимиты ₽, CLI и графики не требуются"
          ],
          whenShy: [
            "Выделенный статический бинарник (install.sh / .ps1) без Node.js и клонирования репо",
            "Постоянный кэш SQLite + diff, лимиты расходов в рублях и защита от авто-ретраев 5xx",
            "CLI, Share of Search, матрёшка «!» (--strict-order), графики charts-rs и BOM CSV"
          ],
          rows: [
            [["shy", "8.0 мс (нативный бинарник)"], ["mid", "Node.js ≥22 / Bun (пакет из исходников)"]],
            [["shy", "12.1 МБ пик RSS"], ["mid", "Рантайм Node.js"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Только дерево регионов в RAM на сессию"]],
            [["shy", "429 ретрай с 1 оплатой; 5xx без дубля списаний"], ["no", "Автоматически ретраит 5xx с экспоненциальной паузой"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Сырые ручки Wordstat API + 2 навыка"]],
            [["shy", "Таблицы, ASCII-кривые, charts-rs SVG/HTML и Mermaid"], ["no", "Только текстовый JSON MCP"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Только MCP (есть .claude-plugin, нет CLI)"]]
          ]
        },
        zai: {
          name: "zai-one/yandex-mcp",
          shortAltText: "Комбайн на Python/uv (127 инструментов: Директ, Метрика, Вебмастер, Wordstat, Поиск, Аудитория), по умолчанию грузит ~22k токенов схем без CLI и SQLite diff.",
          shortShyText: "Лёгкий Rust-сервер из 13 плоских инструментов (экономит контекст) и CLI со стартом 8.0 мс, SQLite WAL + diff, лимитами ₽, SVG/HTML и BOM CSV.",
          whenAlt: [
            "Нужны в одном сервере операции записи в Директ/Аудиторию и отчёты Метрики",
            "Удобно фильтровать наборы через YANDEX_TOOLSETS / lazy-режим в Python 3.12+",
            "Не нужны CLI-сценарии, история снимков SQLite diff, --dry-run и графики"
          ],
          whenShy: [
            "Минимальный расход контекста LLM (13 плоских инструментов) без стороннего рантайма",
            "Кэш SQLite WAL + diff, целочисленные лимиты ₽ и предпросмотр стоимости --dry-run",
            "18 CLI-команд, --dedupe-order, --strict-order, charts-rs SVG/HTML и Excel BOM"
          ],
          rows: [
            [["shy", "8.0 мс без Python / uv"], ["no", "Python 3.12+ / uv (127 инструментов, ~22k токенов по умолч.)"]],
            [["shy", "12.1 МБ (минимум токенов схем)"], ["no", "Тяжёлый Python FastMCP + широкий набор платформ"]],
            [["shy", "SQLite WAL + diff + учёт расходов + --dry-run"], ["no", "Нет локального кэша diff и биллинг-лимитов для Wordstat"]],
            [["shy", "Пре-валидация операторов, calendar align, SSRF guard"], ["mid", "Серверные гейты и аннотации без префлайта цены"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Базовые вызовы Wordstat API v2"]],
            [["shy", "Таблицы, ASCII-кривые, charts-rs SVG/HTML и Mermaid"], ["no", "Без графиков Wordstat"]],
            [["shy", "18 подкоманд + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Только MCP (есть .claude-plugin, нет Wordstat CLI)"]]
          ]
        }
      }
    },
    en: {
      criteria: [
        "Cold Startup (M3 Max)",
        "Peak Memory RSS",
        "SQLite Cache, Diff & Spend Caps",
        "Billing Error Protection",
        "Analytics (Compare, Diff, Exact, Devices)",
        "Terminal & Chat Charts",
        "CLI, HTTP MCP & Excel Export"
      ],
      items: {
        askads: {
          name: "askads/mcp-yandex-wordstat",
          shortAltText: "Popular Node.js/TypeScript wrapper requiring a Node runtime and offering raw API endpoints without local caching or budget tracking.",
          shortShyText: "Native Rust binary without Node.js (install.sh / .ps1): 19 times faster startup, SQLite WAL cache + diff, spend limits, safe retries, and CLI + 13 MCP tools.",
          whenAlt: [
            "You already standardize on Node.js 20+ and only want raw API wrappers",
            "Brand comparisons, snapshot diff, exact-match inflation, and device splits aren't needed",
            "You don't need a standalone CLI, --dry-run estimator, or BOM CSV export"
          ],
          whenShy: [
            "You want 8.0 ms startup, zero-dependency install, and SQLite cache + diff",
            "You need hourly and daily spend caps and protection against billed 5xx retries",
            "You use Share of Search, exact checks, terminal curves, and Mermaid charts"
          ],
          rows: [
            [["shy", "8.0 ms (native Rust binary)"], ["mid", "151.7 ms (Node.js runtime)"]],
            [["shy", "12.1 MB peak RSS"], ["mid", "82.1 MB peak RSS"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "No local cache, diff, or spend caps"]],
            [["shy", "429 retry-after (single bill); no auto-retry on 5xx"], ["no", "No billing failure guard"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Raw endpoints without analytics"]],
            [["shy", "comfy-table + rasciigraph + charts-rs SVG/HTML + Mermaid"], ["no", "Plain JSON only"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "MCP only"]]
          ]
        },
        baltic: {
          name: "baltic-tea/yandex-wordstat-mcp",
          shortAltText: "Python FastMCP implementation. Practical if you customize Python code, though cold startup takes ~627 ms.",
          shortShyText: "78 times faster startup (8.0 ms vs 627.1 ms), 8.8 times lower RSS, SQLite cache + diff, and zero runtime dependencies.",
          whenAlt: [
            "You prefer modifying Python code directly inside an existing venv",
            "~0.6s startup delay and 107 MB RSS per session are acceptable",
            "Spend caps, snapshot diff, and persistent SQLite caching aren't needed"
          ],
          whenShy: [
            "Single static binary (install.sh / .ps1) with zero uv/pip/virtualenv setup friction",
            "High CLI throughput plus automatic zero-cost repeat hits & diff from SQLite",
            "Executive Markdown reports, ASCII curves, Share of Search, and CSV BOM"
          ],
          rows: [
            [["shy", "8.0 ms cold start"], ["no", "627.1 ms (Python 3.12 + FastMCP)"]],
            [["shy", "12.1 MB peak RSS"], ["no", "107.0 MB peak RSS"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "No persistent SQLite cache, diff, or ledger"]],
            [["shy", "Retry-After handling + path SSRF allowlist"], ["mid", "Basic HTTP errors"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Basic API calls"]],
            [["shy", "Sparklines, ASCII curves, charts-rs SVG/HTML & Mermaid"], ["no", "No built-in charts"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "No analytical CLI"]]
          ]
        },
        cododel: {
          name: "cododel/yandex-wordstat-mcp",
          shortAltText: "Bun/TypeScript MCP server with fast JS startup (59 ms) focused on core MCP tool forwarding.",
          shortShyText: "7.3 times faster startup, 4.3 times lighter memory, plus SQLite caching + diff, budget controls, and full research automation.",
          whenAlt: [
            "You run Bun and want thin MCP wrappers",
            "You don't need local response caching, diff, or hourly/daily spend limits",
            "Clustering, negative words, and Excel exports happen in external tools"
          ],
          whenShy: [
            "Zero JS runtime needed: native binary for CLI & MCP (install.sh / .ps1)",
            "Built-in cost preview (--dry-run), diff, and human region lookup",
            "Ready-to-paste negative keywords, charts, and consulting Markdown"
          ],
          rows: [
            [["shy", "8.0 ms"], ["ok", "59.0 ms (Bun/TS)"]],
            [["shy", "12.1 MB"], ["mid", "52.5 MB"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "No full SQLite snapshot diff"]],
            [["shy", "Pre-call operator validation + calendar alignment"], ["mid", "Basic wrapper"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["no", "No research workflows"]],
            [["shy", "Tables + rasciigraph + charts-rs SVG/HTML + Mermaid"], ["no", "JSON only"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "No CLI tool"]]
          ]
        },
        adam: {
          name: "977ADAM/yandex-wordstat-mcp-golang",
          shortAltText: "Compiled Go server over HTTP transport (13.4 ms): fast binary, designed around an always-on HTTP /mcp daemon without stdio or CLI.",
          shortShyText: "Faster startup (8.0 ms), supports both zero-idle stdio and optional local HTTP (--http), SQLite cache + diff, spend caps, and 18 CLI subcommands.",
          whenAlt: [
            "You want a minimal Go codebase to fork",
            "On-demand stdio MCP, snapshot diff, and standalone CLI commands aren't needed",
            "Basic endpoints without persistent caching or charts are sufficient"
          ],
          whenShy: [
            "Supports both on-demand stdio MCP and optional loopback --http",
            "Local SQLite WAL cache, snapshot diff, budget ledger, and --dry-run",
            "18 CLI subcommands, Share of Search, ASCII curves, exact tiers, and BOM CSV"
          ],
          rows: [
            [["shy", "8.0 ms (on-demand stdio + opt. --http)"], ["ok", "13.4 ms (HTTP /mcp only)"]],
            [["shy", "12.1 MB RSS"], ["ok", "16.8 MB RSS"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "No persistent cache, diff, or budget ledger"]],
            [["shy", "Billed-5xx protection + operator pre-check"], ["mid", "Standard HTTP client"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["no", "No analytics layer"]],
            [["shy", "Terminal curves, charts-rs SVG/HTML & Mermaid charts"], ["no", "No charts"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "No interactive CLI"]]
          ]
        },
        n1arko: {
          name: "N1arko/yandex-wordstat-mcp",
          shortAltText: "Early Python prototype referencing legacy FastMCP imports; fails with ModuleNotFoundError on clean mcp >= 1.0 installs.",
          shortShyText: "Production-hardened Rust codebase with >=95% test coverage, zero-dependency installers (install.sh / .ps1), and MCP 2025-11-25 compliance.",
          whenAlt: [
            "You want an older minimal Python reference with manual dependency pinning",
            "Modern MCP protocol compliance, caching, diff, and charts aren't needed",
            "You plan to maintain custom dependency patches yourself"
          ],
          whenShy: [
            "Works out of the box (no Rust or Python needed) across Claude, Grok Build, Antigravity (agy), Codex, and Qwen Code",
            "13 flat inline tools (zero $ref, all 4 annotations), 5 prompts, 2 resources, server.json",
            "Full clippy, cargo deny, gitleaks, and >=95% line coverage enforcement"
          ],
          rows: [
            [["shy", "8.0 ms (works out of the box)"], ["no", "Fails startup on clean mcp >= 1.0 (ModuleNotFoundError)"]],
            [["shy", "12.1 MB static binary"], ["no", "Depends on legacy Python package versions"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "Absent"]],
            [["shy", "Strict CI/CD, SHA256 releases, SSRF guard"], ["no", "No tests or CI"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["no", "Minimal prototype"]],
            [["shy", "Terminal curves, charts-rs SVG/HTML + Mermaid charts"], ["no", "Absent"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Absent"]]
          ]
        },
        marketscore: {
          name: "marketscore/marketscore-wordstat-mcp",
          shortAltText: "Hosted SaaS proxy over npx mcp-remote using third-party OAuth and a paid billing intermediary (6–12 times Yandex API cost markup).",
          shortShyText: "Direct calls using your Yandex Cloud credentials at official pricing with zero markup, local SQLite caching + diff, CLI, and open source.",
          whenAlt: [
            "You want hosted SaaS convenience without setting up a Yandex Cloud service account",
            "You accept 6–12 times proxy pricing and routing search queries through a third-party server",
            "Local CLI workflows, offline SQLite cache/diff, and hard spend caps aren't needed"
          ],
          whenShy: [
            "Direct Yandex Cloud Search API v2 billing at official rates with zero intermediary markup",
            "All responses, caches, and snapshot diffs stay local inside SQLite WAL",
            "Fast 8.0 ms native binary for 18 CLI commands, Excel BOM CSV, and stdio/--http MCP"
          ],
          rows: [
            [["shy", "8.0 ms locally on your machine"], ["no", "Remote SaaS proxy via npx mcp-remote"]],
            [["shy", "12.1 MB without Node.js or SaaS middleman"], ["no", "Node.js proxy + third-party OAuth server"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "Hosted billing wrapper with 6–12 times markup"]],
            [["shy", "Auditable source, 0 telemetry, direct API path"], ["no", "Closed hosted backend & third-party server"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Defined by hosted SaaS endpoints"]],
            [["shy", "Unicode tables, ASCII curves, charts-rs SVG/HTML & Mermaid"], ["no", "Textual MCP responses only"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "Remote MCP proxy only"]]
          ]
        },
        stufently: {
          name: "stufently/yandex-mcp",
          shortAltText: "Multi-service JS/Node monorepo across 5 Yandex APIs (94 tools, Claude plugin), where the Wordstat server runs from source without disk SQLite diff or standalone CLI.",
          shortShyText: "Focused native Rust binary (8.0 ms) purpose-built for Wordstat: SQLite WAL + diff, RUB spend caps, billed-5xx guard, 18 CLI commands, SVG/HTML charts, and BOM CSV.",
          whenAlt: [
            "You want a single monorepo spanning Webmaster, Metrika, Direct, Search, and Wordstat",
            "Running Node.js >=22 / Bun from a cloned repo is fine in your workflow",
            "Persistent SQLite diff cache, spend caps, CLI reports, and charts aren't needed"
          ],
          whenShy: [
            "Zero-dependency static binary (install.sh / .ps1) without Node.js or cloning",
            "Persistent SQLite WAL cache + diff, RUB spend limits, and no auto-retry on billed 5xx",
            "18 CLI commands, Share of Search, --strict-order tiers, charts-rs SVG/HTML, and BOM CSV"
          ],
          rows: [
            [["shy", "8.0 ms (native binary)"], ["mid", "Node.js >=22 / Bun (run from source)"]],
            [["shy", "12.1 MB peak RSS"], ["mid", "Node.js process overhead"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "In-memory session region tree only"]],
            [["shy", "429 Retry-After single bill; no 5xx auto-retry"], ["no", "Auto-retries 5xx with exponential backoff"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Raw Wordstat API tools + 2 skills"]],
            [["shy", "Unicode tables, ASCII curves, charts-rs SVG/HTML & Mermaid"], ["no", "JSON MCP output only"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "MCP only (has .claude-plugin, no CLI)"]]
          ]
        },
        zai: {
          name: "zai-one/yandex-mcp",
          shortAltText: "Broad Python/uv suite (127 tools across Direct, Metrika, Webmaster, Wordstat, Search, Audience) costing ~22k prompt tokens by default without Wordstat CLI or SQLite diff.",
          shortShyText: "Focused 13-tool flat Rust server (low prompt overhead) + 8.0 ms CLI, SQLite WAL + diff, RUB spend caps, charts-rs SVG/HTML, and Excel BOM CSV.",
          whenAlt: [
            "You need guarded write tools for Yandex Direct/Audience or Metrika Logs in one server",
            "Filtering via YANDEX_TOOLSETS / lazy loading under Python 3.12+ fits your setup",
            "Standalone Wordstat CLI, SQLite snapshot diffs, --dry-run, and charts aren't needed"
          ],
          whenShy: [
            "Minimal LLM context footprint (13 flat tools) with zero Python/uv runtime dependencies",
            "SQLite WAL caching + diff, exact RUB spend caps, and --dry-run preflight estimation",
            "18 CLI commands, --dedupe-order, --strict-order, charts-rs SVG/HTML, and BOM CSV"
          ],
          rows: [
            [["shy", "8.0 ms without Python or uv"], ["no", "Python 3.12+ / uv (127 tools, ~22k tokens default)"]],
            [["shy", "12.1 MB (compact schema footprint)"], ["no", "Python FastMCP + multi-platform toolset weight"]],
            [["shy", "SQLite WAL + diff + spend caps + --dry-run"], ["no", "No local Wordstat snapshot diff or RUB budget ledger"]],
            [["shy", "Operator pre-check, calendar alignment, SSRF guard"], ["mid", "Server-side gates & hints without cost preflight"]],
            [["shy", "compare (--by-region), diff, exact (+[! ]), devices, dedupeOrder, pageType"], ["mid", "Core Search API v2 Wordstat calls"]],
            [["shy", "Unicode tables, ASCII curves, charts-rs SVG/HTML & Mermaid"], ["no", "No Wordstat charts"]],
            [["shy", "18 CLI + -o + --from-json + .claude-plugin + skills + BOM CSV"], ["no", "MCP only (has .claude-plugin, no Wordstat CLI)"]]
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
      ["README (Русский)", "Подробное руководство по установке без зависимостей, 18 CLI-командам, MCP-клиентам, бюджетам и бенчмаркам.", "README.md"],
      ["README (English)", "Full English documentation covering zero-dependency install, CLI, MCP setup, and benchmarks.", "README.en.md"],
      ["SKILL.md & .claude-plugin/", "Правила для ИИ-агентов, 4 навыка (references + templates), плагин для Claude Code, structuredVerdict, pageType и fetchedAt.", "SKILL.md"],
      ["AGENTS.md & CHANGELOG.md", "Автоустановка и самоудаление для агентов (Раздел 0), архитектура и журнал релиза v0.1.0.", "AGENTS.md"],
      ["CONTRIBUTING.md & SECURITY.md", "Безопасность --http (loopback/Origin), проверка SHA256SUMS.txt, единые мульти-ОС релизы и mise run check.", "CONTRIBUTING.md"],
      ["llms-full.txt", "Сжатый машиночитаемый справочник всех команд, флагов, цен и замеров для LLM.", SITE_BASE + "llms-full.txt"]
    ],
    en: [
      ["README (Russian Default)", "Complete Russian documentation covering zero-dependency install, 18 CLI commands, MCP, and benchmarks.", "README.md"],
      ["README (English)", "Full English documentation covering zero-dependency installation, CLI workflows, MCP tools, and benchmarks.", "README.en.md"],
      ["SKILL.md & .claude-plugin/", "Agent playbook, 4 modular skills (references + templates), Claude Code plugin manifest, structuredVerdict, pageType & fetchedAt.", "SKILL.md"],
      ["AGENTS.md & CHANGELOG.md", "Section 0 agent auto-install & self-uninstall checklist, architecture invariants (>=95% coverage), and v0.1.0 release notes.", "AGENTS.md"],
      ["CONTRIBUTING.md & SECURITY.md", "Loopback HTTP security, SHA256SUMS.txt verification, unified multi-OS releases, and mise run check.", "CONTRIBUTING.md"],
      ["llms-full.txt", "Compact LLM-friendly reference of every subcommand, global flag, cost rules, and benchmark.", SITE_BASE + "llms-full.txt"]
    ]
  };

  var I18N = {
    ru: {
      pageTitle: "yandex-wordstat-mcp (wordstat) — быстрый CLI и MCP-сервер для Яндекс Вордстата на Rust",
      pageDesc: "Быстрый CLI (wordstat) и MCP-сервер на Rust для Яндекс Вордстата (Search API v2): старт за 8 мс, установка без зависимостей (macOS, Linux, Windows), кэш SQLite WAL и снимки diff, лимиты расходов, графики, сравнение брендов, точная частотность и экспорт в Excel / Директ.",
      ogTitle: "yandex-wordstat-mcp — быстрый CLI и MCP-сервер для Яндекс Вордстата",
      ogDesc: "Старт 8 мс, кэш SQLite WAL, история снимков diff, учёт расходов, --dry-run, ASCII-графики и Mermaid xychart-beta, 13 MCP-инструментов без телеметрии.",
      twTitle: "yandex-wordstat-mcp — быстрый CLI и MCP-сервер на Rust",
      twDesc: "Локальный SQLite-кэш, история снимков diff, контроль расходов, графики динамики, Share of Search и 13 MCP-инструментов.",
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
      heroStatic: "MCP Яндекс Вордстат",
      heroSubtitle: "Быстрый CLI (<code>wordstat</code>) и MCP-сервер на Rust для Search API v2: кэширует ответы в SQLite WAL, держит лимиты расходов, строит графики, сравнивает бренды и выгружает ядро в Excel и Яндекс Директ.",
      ctaHeroInstall: "Установить",
      spec1: "PolyForm Strict 1.0.0 · macOS · Linux · Windows",
      spec2: "8.0 мс старт · 12.1 МБ ОЗУ",
      spec3: "13 MCP-инструментов · Без телеметрии",
      scTabDyn: "Динамика",
      scTabDiff: "Сдвиги (diff)",
      scTabCmp: "Сравнение",
      scTabTop: "Топ и минус",
      scTabExact: "Матрёшка \"!\"",
      scTabDev: "Устройства",
      scTabReport: "Отчёт + Mermaid",
      scTabExport: "Экспорт CSV",
      copyBtn: "Копировать",
      copiedBtn: "Скопировано",
      bentoHeading: "Аналитика спроса, графика и контроль бюджета из коробки",
      uiCacheHit: "Повтор / diff",
      b1Title: "Холодный старт за 8 мс",
      b1Text: "Медиана запуска MCP на Apple Silicon — 8.0 мс при 12.1 МБ ОЗУ, без Node.js и Python venv.",
      b2Title: "Кэш SQLite WAL и снимки diff",
      b2Text: "Повторы берутся из кэша за 0 ₽. База хранит до 20 снимков на запрос, чтобы wordstat diff показывал сдвиги.",
      b3Title: "Лимиты трат и --dry-run",
      b3Text: "Считает бюджет точно без потерь на округлении, пишет цену вызова в stderr и спрашивает подтверждение выше 20 живых запросов.",
      b4Title: "Графики в терминале, SVG и чатах",
      b4Text: "Кривые CLI, векторный SVG (charts-rs), печатный --html отчёт с калькулятором воронки 0 ₽ и словарём метрик, плюс Mermaid.",
      b5Title: "Сравнение брендов и регионов",
      b5Text: "Доля спроса (--by-region), фильтр областей --within-region за 0 ₽, точная «!» и волатильность пиков YoY.",
      b6Title: "Матрёшка «!» и срез устройств",
      b6Text: "Показывает раздутие спроса до строгого порядка слов (--strict-order) и делит трафик между ПК, телефонами и планшетами.",
      b7Title: "Смежный спрос и минус-слова",
      b7Text: "Размечает интент, схлопывает дубли порядка слов (--dedupe-order), собирает минус-слова и идеи допродажи из associations (0 ₽).",
      b8Title: "Экспорт с UTF-8 BOM, SVG и HTML",
      b8Text: "7 форматов вывода, пакетный --from-json, сохранение через -o и --html auto без перезаписи, --svg и BOM CSV.",
      b9Title: "Русский и английский --help",
      b9Text: "Справка открывается на русском, а по --lang en или WORDSTAT_LANG=en переключается на английский; есть автодополнение оболочки.",
      hlHeading: "Надёжный MCP-слой и защита от ошибок API",
      hl1Title: "13 плоских инструментов и HTTP-режим",
      hl1Text: "Схемы inline без $ref, подсказки маршрутизации для ИИ, возврат fetchedAt и ok + schemaVersion: 1, навыки в .claude-plugin/ и режим --http.",
      uiRetryHead: "Защита квот и списаний",
      uiNo5xx: "Билл-опасные 5xx по умолч.",
      hl2Title: "Безопасные ретраи и SSRF-щит",
      hl2Text: "Повторяет лимит 429 с одной оплатой и не трогает платные 5xx по умолчанию, пуская raw_request только в v2/wordstat/*.",
      uiOpsHead: "Операторы, даты и ё→е",
      uiDatesRow: "Выравнивание weekly / monthly",
      uiRegionsRow: "Поиск регионов («Королев» → 20728)",
      hl3Title: "Пре-валидатор Вордстата",
      hl3Text: "Ловит запрещённые в dynamics операторы до запроса, выравнивает календарные недели/месяцы и находит --region \"Москва\" по имени (ё→е) за 0 ₽.",
      hl4Title: "Надёжность и ноль телеметрии",
      hl4Text: "Покрытие кода тестами ≥95%, чистый stdout под JSON-RPC, проверка лицензий и ни байта телеметрии.",
      benchHeading: "Реальные замеры на Apple M3 Max",
      benchDesc: "Холодный старт MCP-сервера до ответа initialize/tools (медиана из 10 прогонов) и пиковая память RSS процесса.",
      benchPill1: "8.0 мс холодный старт",
      benchPill2: "12.1 МБ пик RSS",
      benchPill3: "9.7 мс повторный CLI из кэша",
      benchPill4: "До 78 раз быстрее Python",
      benchTableCol: "MCP-сервер (протокол / рантайм)",
      benchMetricCol: "Медиана старта · Пик RSS",
      compareTitle: "Сравнение с аналогами на GitHub",
      compareDisclaimer: "Техническое сравнение по скорости запуска, защите бюджета, аналитике и CLI",
      cmpShowFull: "Показать подробное сравнение",
      cmpHideFull: "Скрыть подробное сравнение",
      faqTitle: "Частые вопросы",
      faq1Q: "Как считается стоимость запросов и как работают лимиты расходов?",
      faq1A: "В Search API v2 вызовы topRequests и dynamics стоят 0.02 ₽, regions — 0.05 ₽, а getRegionsTree и попадания в SQLite-кэш бесплатны (0 ₽). Программа ведёт точный целочисленный учёт в SQLite, печатает цену каждого вызова в stderr и останавливает запрос при превышении часового или суточного лимита. Навыки в SKILL.md и skills/ просят подтверждение перед пачками свыше 20 живых вызовов и всегда фиксируют регион, устройства, период и дату fetchedAt.",
      faq2Q: "Зачем нужен флаг --dry-run перед выполнением команды?",
      faq2A: "Флаг --dry-run проверяет локальный кэш SQLite без выхода в сеть: заранее показывает, сколько запросов возьмётся из кэша за 0 ₽, сколько уйдёт в Yandex Cloud, ориентировочную стоимость и укладывается ли серия в бюджет.",
      faq3Q: "Как устроены графики в терминале, SVG/HTML и ИИ-клиентах?",
      faq3A: "В терминале (--format table) wordstat рисует таблицы со скруглёнными рамками, спарклайны и многострочные кривые динамики (rasciigraph). Для отчётов и пересылки сохраняйте векторный --svg (charts-rs) или печатный --html отчёт в стиле сайта с графиками, оффлайн-калькулятором воронки (0 ₽), словарём метрик и матрицей кластеров (аргумент auto даёт датированное имя без перезаписи), а в Antigravity (agy), Claude Desktop и GitHub уходит Markdown с Mermaid xychart-beta.",
      faq4Q: "Как подключить wordstat к Antigravity (agy), Claude, Grok Build и CLI?",
      faq4A: "Один статический бинарник работает и в терминале (wordstat top ...), и как stdio MCP-сервер (wordstat mcp), и в локальном HTTP-режиме (wordstat mcp --http --port 8787). Установите его один раз через install.sh или install.ps1 и пропишите command: wordstat, args: [\"mcp\"] и ключи WORDSTAT_API_KEY и WORDSTAT_FOLDER_ID в любом клиенте.",
      faq5Q: "Чем полезна команда wordstat exact (матрёшка частотности)?",
      faq5A: "Обычный Вордстат суммирует все вложенные словоформы и шлейфы. Команда exact (и MCP-инструмент exact_demand) одновременно замеряет широкую фразу, точную длину в кавычках (\"...\"), точную словоформу (\"!...\") и опционально фиксированный порядок слов (--strict-order, \"[!...]\") — сразу виден реальный масштаб раздутия.",
      faq6Q: "Как переключить язык справки --help в терминале?",
      faq6A: "По умолчанию wordstat --help выводит справку на русском языке. Передайте --lang en или задайте WORDSTAT_LANG=en в окружении, чтобы переключить справку на английский.",
      faq7Q: "Как открыть экспортированную семантику в Excel без кракозябр?",
      faq7A: "Команда export --out semantics.csv (или глобальный флаг --bom с --format csv/tsv) сама добавляет маркер UTF-8 BOM, поэтому кириллица открывается в Excel без проблем и сразу готова к загрузке в Яндекс Директ.",
      faq8Q: "Есть ли в бинарнике телеметрия или передача ключей на сторону?",
      faq8A: "Нет. Код открыт для аудита и бесплатного некоммерческого использования под лицензией PolyForm Strict 1.0.0. Запросы уходят только на заданный Search API endpoint с проверкой пути от SSRF, кэш и биллинг лежат локально в SQLite, а stdout в режиме MCP отдан строго под JSON-RPC 2.0.",
      faq9Q: "Нужно ли устанавливать Rust, mise, Node.js или Python?",
      faq9A: "Нет. Установщики install.sh (macOS / Linux) и install.ps1 (Windows PowerShell) скачивают готовый нативный бинарник с GitHub Releases и проверяют SHA256SUMS.txt без сторонних зависимостей. Установка через mise или cargo остаётся опциональной.",
      faq10Q: "Как отслеживать рост и падение спроса относительно прошлых замеров?",
      faq10A: "Каждый живой вызов topRequests и regions сохраняет снимок в SQLite (до 20 версий на ключ). Команда wordstat diff и MCP-инструмент demand_diff бесплатно (0 ₽) сравнивают два последних снимка, либо обновляют их через --refresh, и показывают новые, выбывшие, растущие и падающие фразы или регионы.",
      docsTitle: "Документация и гайды",
      docsDesc: "Полная документация на русском и английском, инструкции для ИИ-агентов и правила качества.",
      ctaBottomTitle: "Установить wordstat за минуту",
      installDesc: "Ставится одной командой (install.sh / install.ps1), через mise или cargo; ИИ-агент настроит всё за 1 промпт.",
      ctaDownload: "Скачать релиз",
      installOr: "быстрый старт и настройка MCP",
      instTabBin: "Установка бинаря",
      instTabMcp: "ИИ-агент и MCP",
      instTabCli: "Примеры CLI",
      instHeadUnix: "macOS / Linux · без зависимостей",
      instHeadWin: "Windows · PowerShell",
      instHeadAlt: "mise / cargo · альтернатива",
      aiPromptCode: "Прочитай Раздел 0 в https://github.com/twelve-months/yandex-wordstat-mcp/blob/main/AGENTS.md: установи бинарник wordstat (через install.sh / install.ps1, mise или cargo), спроси WORDSTAT_API_KEY, WORDSTAT_FOLDER_ID (и опционально лимиты бюджета), подключи wordstat mcp в текущий клиент, спроси нужно ли добавить остальные найденные клиенты и проверь через wordstat doctor. Если позже попрошу удалить — выполни чек-лист удаления оттуда же.",
      cargoNote: "Один бинарник закрывает и CLI, и все MCP-клиенты; повторный запуск установщика обновит его до свежего релиза. Архивы и SHA256SUMS.txt лежат в Releases.",
      mcpNote: "Отдайте верхний промпт своему ИИ-агенту — он сам установит бинарь, спросит ключи и настроит MCP. Либо скопируйте конфиг вручную: для Claude, Grok Build, Antigravity (<code>agy</code>), Codex и Qwen Code вызывается один и тот же <code>wordstat mcp</code>.",
      cliNote: "Файлы из --out сразу получают UTF-8 BOM для Excel и Яндекс Директа; также работают --svg, печатный --html, пакетный --from-json и глобальный вывод -o.",
      envSummary: "Переменные окружения кэша, лимитов бюджета и языка (env)",
      footerTagline: "Быстрый CLI и MCP-сервер на Rust для Яндекс Вордстата.",
      ftColProd: "Продукт",
      ftColComp: "Сравнение",
      ftColRes: "Ресурсы",
      ftColProj: "Проект"
    },
    en: {
      pageTitle: "yandex-wordstat-mcp (wordstat) — Fast Native Rust CLI & MCP Server for Yandex Wordstat",
      pageDesc: "Fast CLI (wordstat) and MCP server in Rust for Yandex Wordstat (Search API v2): 8 ms cold start, zero-dependency install (macOS, Linux, Windows), SQLite WAL cache and snapshot diff, spend caps, trend curves, brand comparison, exact-match checks, and Excel export.",
      ogTitle: "yandex-wordstat-mcp — Fast Native Rust CLI & MCP Server for Yandex Wordstat",
      ogDesc: "8 ms startup, SQLite WAL cache, snapshot diff, API spend limits, --dry-run preview, terminal curves, Mermaid charts, and 13 MCP tools with zero telemetry.",
      twTitle: "yandex-wordstat-mcp — Fast Rust CLI & MCP Server",
      twDesc: "Local SQLite cache, snapshot diff, API spend limits, demand dynamics curves, Share of Search, and 13 MCP tools.",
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
      heroStatic: "Yandex Wordstat MCP",
      heroSubtitle: "Fast CLI (<code>wordstat</code>) and MCP server in Rust for Search API v2: caches responses in SQLite WAL, enforces spend caps, draws trend curves, compares brands, checks exact-match demand, and exports to Excel and Yandex Direct.",
      ctaHeroInstall: "Install",
      spec1: "PolyForm Strict 1.0.0 · macOS · Linux · Windows",
      spec2: "8.0 ms start · 12.1 MB RSS",
      spec3: "13 MCP tools · Zero telemetry",
      scTabDyn: "Dynamics",
      scTabDiff: "Snapshot Diff",
      scTabCmp: "Compare",
      scTabTop: "Top & Minus",
      scTabExact: "Exact Tiers",
      scTabDev: "Devices",
      scTabReport: "Report + Mermaid",
      scTabExport: "Export CSV",
      copyBtn: "Copy",
      copiedBtn: "Copied",
      bentoHeading: "Search Analytics, Visual Charts, and Budget Guardrails Built In",
      uiCacheHit: "Cache hit / diff",
      b1Title: "8 ms Cold Startup",
      b1Text: "8.0 ms median cold start on Apple Silicon with 12.1 MB peak RSS. No Node.js or Python venv needed.",
      b2Title: "SQLite WAL Cache & Diff",
      b2Text: "Repeat queries hit SQLite for 0 RUB, and each query key keeps up to 20 rolling snapshots for wordstat diff.",
      b3Title: "Spend Limits & --dry-run",
      b3Text: "Exact integer spend tracking without float drift, per-call cost in stderr, --dry-run preflight, and confirmation prompts above 20 live calls.",
      b4Title: "Terminal, SVG & Chat Charts",
      b4Text: "CLI curves, pure-Rust charts-rs SVG charts, printable --html reports with an offline funnel calculator and metric glossary, plus Mermaid charts.",
      b5Title: "Compare Brands & Regions",
      b5Text: "Share of Search (--by-region), offline --within-region drilldown (0 RUB), strict \"!\" tiers, and Peak YoY volatility.",
      b6Title: "Exact-Match Tiers & Devices",
      b6Text: "Checks demand inflation up to fixed word order \"[!word]\" (--strict-order) and splits impressions across desktop, phone, and tablet.",
      b7Title: "Free Associations & Negative Words",
      b7Text: "Tags query intent, folds word-order duplicates (--dedupe-order), builds negative words, and pulls free upsells from associations (0 RUB).",
      b8Title: "BOM CSV, SVG & HTML Export",
      b8Text: "7 formats, --from-json batches, non-overwriting -o and --html auto naming, --svg charts, BOM CSV, and negative words.",
      b9Title: "Bilingual --help & Completions",
      b9Text: "Russian --help by default and English via --lang en or WORDSTAT_LANG=en, plus zsh, bash, and fish completions.",
      hlHeading: "Hardened MCP Protocol & Quota Safety",
      hl1Title: "13 Flat Tools & Optional HTTP MCP",
      hl1Text: "Zero-$ref inline schemas, routing hints, context caps, ok + schemaVersion: 1 envelopes, fetchedAt provenance, .claude-plugin/ + skills/, and --http.",
      uiRetryHead: "Quota & Billing Safety",
      uiNo5xx: "Billed 5xx by default",
      hl2Title: "Safe Retries & SSRF Guard",
      hl2Text: "Retries 429 with single billing while never auto-retrying billed 5xx, keeping raw_request locked to v2/wordstat/*.",
      uiOpsHead: "Operators, Dates & yo-folding",
      uiDatesRow: "Weekly / monthly auto-align",
      uiRegionsRow: "Region lookup («Королев» → 20728)",
      hl3Title: "Smart Pre-Call Validation",
      hl3Text: "Catches unsupported dynamics operators before billing, aligns calendar periods, and resolves --region \"Москва\" by name offline for 0 RUB.",
      hl4Title: "Zero Telemetry & Verified Rust",
      hl4Text: ">=95% line coverage, zero unwrap/panic/unsafe in production code, pure JSON-RPC stdout, and zero telemetry.",
      benchHeading: "Measured Benchmarks on Apple M3 Max",
      benchDesc: "Cold MCP startup through initialize/tools response (median of 10 runs) and peak process RSS memory.",
      benchPill1: "8.0 ms cold start",
      benchPill2: "12.1 MB peak RSS",
      benchPill3: "9.7 ms cached CLI repeat",
      benchPill4: "Up to 78 times faster than Python",
      benchTableCol: "MCP Server (transport / runtime)",
      benchMetricCol: "Median Startup · Peak RSS",
      compareTitle: "How It Compares on GitHub",
      compareDisclaimer: "Technical comparison across startup latency, billing safety, local analytics, and CLI",
      cmpShowFull: "Show full comparison",
      cmpHideFull: "Hide full comparison",
      faqTitle: "Frequently Asked Questions",
      faq1Q: "How are request costs calculated and how do budget limits work?",
      faq1A: "In Yandex Cloud Search API v2, topRequests and dynamics cost 0.02 RUB, regions costs 0.05 RUB, and getRegionsTree or SQLite cache hits cost 0 RUB. Integer accounting in SQLite prevents float drift, prints every call cost to stderr, and blocks requests once hourly or daily caps trigger. Bundled agent skills in SKILL.md and skills/ also ask confirmation before batches above 20 live API calls and record region, devices, period, and fetchedAt.",
      faq2Q: "What does --dry-run do before running a command?",
      faq2A: "--dry-run hashes canonical payloads against the local SQLite cache without network calls. It shows how many queries hit the cache (0 RUB), how many call the API, and whether budget limits allow the run.",
      faq3Q: "How do terminal curves, SVG/HTML, and chat Mermaid charts work?",
      faq3A: "With --format table, wordstat draws rounded Unicode tables with sparklines and multi-line ASCII curves (rasciigraph). Save pure-Rust charts-rs --svg files or site-styled printable --html consulting reports (action verdict, trend and region bar charts, offline funnel calculator, cluster matrix, and 12-item glossary; passing auto or a dir creates dated non-overwriting filenames), or output Markdown with Mermaid xychart-beta in Antigravity (agy), Claude Desktop, and GitHub.",
      faq4Q: "How do I connect wordstat to Antigravity (agy), Claude, Grok Build, or Codex?",
      faq4A: "A single static binary serves the CLI (wordstat top ...), stdio MCP mode (wordstat mcp), and optional loopback HTTP mode (wordstat mcp --http --port 8787). Install once via install.sh or install.ps1, then point any MCP client to command: wordstat and args: [\"mcp\"] with WORDSTAT_API_KEY and WORDSTAT_FOLDER_ID.",
      faq5Q: "Why run wordstat exact (frequency tiers)?",
      faq5A: "Broad Wordstat counts sum all nested phrases and word forms. wordstat exact (or MCP exact_demand) queries broad, \"quoted\", \"!exact\", and optionally fixed word order (--strict-order, \"[!...]\") side by side so you see true demand inflation immediately.",
      faq6Q: "How do I switch CLI --help between Russian and English?",
      faq6A: "wordstat --help defaults to Russian. Pass --lang en or set WORDSTAT_LANG=en in your shell environment for full English CLI help.",
      faq7Q: "How does CSV export avoid broken Cyrillic characters in Excel?",
      faq7A: "export --out semantics.csv (or passing global --bom with --format csv/tsv) prepends a UTF-8 BOM marker so Excel opens Cyrillic columns cleanly out of the box.",
      faq8Q: "Is there any telemetry or third-party data collection?",
      faq8A: "None. Source-available under PolyForm Strict 1.0.0 for free noncommercial use and security audit. Traffic goes strictly to your configured Search API endpoint, SQLite stays local, and MCP stdout speaks strict JSON-RPC 2.0.",
      faq9Q: "Do I need Rust, mise, Node.js, or Python installed?",
      faq9A: "No. The official install.sh (macOS / Linux) and install.ps1 (Windows PowerShell) installers download prebuilt native binaries from GitHub Releases and verify SHA256SUMS.txt with zero dependencies. Installing via mise or cargo remains an optional alternative.",
      faq10Q: "How do I track rising and falling demand compared to previous runs?",
      faq10A: "Every live topRequests and regions call stores a snapshot in SQLite (up to 20 per key). Run wordstat diff or MCP demand_diff to compare the latest two snapshots offline for 0 RUB (or with --refresh) and see new, dropped, rising, and declining keywords or regions.",
      docsTitle: "Documentation & Guides",
      docsDesc: "Full bilingual documentation, AI agent skills, and strict engineering guidelines.",
      ctaBottomTitle: "Install wordstat in a minute",
      installDesc: "One-command install (install.sh / install.ps1), via mise or cargo, plus 1-prompt AI agent setup.",
      ctaDownload: "Download Release",
      installOr: "quick start & MCP setup",
      instTabBin: "Install Binary",
      instTabMcp: "AI Agent & MCP",
      instTabCli: "CLI Examples",
      instHeadUnix: "macOS / Linux · zero dependencies",
      instHeadWin: "Windows · PowerShell",
      instHeadAlt: "mise / cargo · alternative",
      aiPromptCode: "Read Section 0 of https://github.com/twelve-months/yandex-wordstat-mcp/blob/main/AGENTS.md: install the wordstat binary (via install.sh / install.ps1, mise, or cargo), ask me for WORDSTAT_API_KEY, WORDSTAT_FOLDER_ID (and optional budget caps), register wordstat mcp in my current client, ask whether to add other detected clients, and verify with wordstat doctor. If I ask to uninstall later, follow the uninstall checklist there.",
      cargoNote: "One static binary serves both CLI and every MCP client; re-running the installer updates to the latest release. Archives and SHA256SUMS.txt live in Releases.",
      mcpNote: "Paste the top prompt into your AI agent to install and configure everything for you, or copy the config manually: Claude, Grok Build, Antigravity (<code>agy</code>), Codex, and Qwen Code all run the same <code>wordstat mcp</code> command.",
      cliNote: "Files written via --out prepend a UTF-8 BOM for Excel & Direct; --svg, printable --html, --from-json batches, and -o file output also work everywhere.",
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

  function escapeHtml(s) {
    return String(s)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function termSpan(cls, text) {
    var safe = escapeHtml(text);
    return cls ? '<span class="' + cls + '">' + safe + "</span>" : safe;
  }

  function classifyTableCell(scenarioKey, headerTitle, rawCell) {
    var trimmed = rawCell.trim();
    if (!trimmed) return "";
    if (/^[█░]+$/.test(trimmed)) return "t-cyan";
    if (trimmed === "—" || trimmed === "noise" || trimmed === "выбыла") return "t-muted";
    if (trimmed === "рост" || trimmed === "transactional" || trimmed === "да") return "t-green";
    if (trimmed === "новая" || trimmed === "commercial") return "t-cyan";
    if (trimmed === "спад" || trimmed === "informational") return "t-warn";
    if (/^\+[\d\s]+(\.\d+)?%?$/.test(trimmed)) return "t-green";
    if (/^-[\d\s]+(\.\d+)?%?$/.test(trimmed)) return "t-warn";
    if (scenarioKey === "devices" && headerTitle === "Доля" && parseFloat(trimmed) >= 50) {
      return "t-green";
    }
    if (headerTitle === "Показы" || headerTitle === "Стало" || headerTitle === "Значение") {
      return "t-strong";
    }
    return "";
  }

  function formatTableScenario(key, rawText) {
    var lines = String(rawText || "").split("\n");
    var seenTop = false;
    var inHeader = false;
    var seenBottom = false;
    var headers = [];
    var out = [];

    for (var i = 0; i < lines.length; i++) {
      var line = lines[i];
      var trimmed = line.trim();
      if (!seenTop) {
        if (trimmed.indexOf("╭") === 0) {
          seenTop = true;
          inHeader = true;
          out.push(termSpan("t-border", line));
        } else if (line.indexOf("┤") !== -1 || line.indexOf("┼") !== -1) {
          out.push(termSpan("t-cyan", line));
        } else {
          out.push(termSpan("t-bold", line));
        }
        continue;
      }

      if (trimmed.indexOf("╞") === 0) {
        inHeader = false;
        out.push(termSpan("t-border", line));
        continue;
      }

      if (trimmed.indexOf("╰") === 0) {
        inHeader = false;
        seenBottom = true;
        out.push(termSpan("t-border", line));
        continue;
      }

      if (seenBottom) {
        out.push(termSpan("t-dim", line));
        continue;
      }

      if (trimmed.indexOf("│") === 0) {
        var parts = line.split(/([│┆])/);
        var colIdx = 0;
        var rowOut = [];
        for (var p = 0; p < parts.length; p++) {
          var seg = parts[p];
          if (!seg) continue;
          if (seg === "│" || seg === "┆") {
            rowOut.push(termSpan("t-border", seg));
          } else {
            if (inHeader) {
              headers.push(seg.trim());
              rowOut.push(termSpan("t-th", seg));
            } else {
              rowOut.push(termSpan(classifyTableCell(key, headers[colIdx] || "", seg), seg));
            }
            colIdx += 1;
          }
        }
        out.push(rowOut.join(""));
        continue;
      }

      out.push(escapeHtml(line));
    }

    return out.join("\n");
  }

  function formatMarkdownScenario(rawText) {
    var lines = String(rawText || "").split("\n");
    var inFence = false;
    var out = [];

    for (var i = 0; i < lines.length; i++) {
      var line = lines[i];
      if (line.indexOf("```") === 0) {
        inFence = !inFence;
        out.push(termSpan("t-muted", line));
        continue;
      }

      if (inFence) {
        var mTokens = line.split(/("[^"]*"|-->|\b(?:xychart-beta|title|x-axis|y-axis|line)\b|\b\d+(?:\.\d+)?\b)/g);
        var mOut = [];
        for (var j = 0; j < mTokens.length; j++) {
          var tok = mTokens[j];
          if (!tok) continue;
          if (tok.charAt(0) === '"') {
            mOut.push(termSpan("t-green", tok));
          } else if (tok === "-->") {
            mOut.push(termSpan("t-border", tok));
          } else if (/^(xychart-beta|title|x-axis|y-axis|line)$/.test(tok)) {
            mOut.push(termSpan("t-cyan", tok));
          } else if (/^\d+(?:\.\d+)?$/.test(tok)) {
            mOut.push(termSpan("t-warn", tok));
          } else {
            mOut.push(escapeHtml(tok));
          }
        }
        out.push(mOut.join(""));
        continue;
      }

      if (/^#{1,6}\s/.test(line)) {
        var hParts = line.split(/(`[^`]+`)/g);
        var hOut = [];
        for (var h = 0; h < hParts.length; h++) {
          var hp = hParts[h];
          if (!hp) continue;
          hOut.push(hp.charAt(0) === "`" ? termSpan("t-green", hp) : termSpan("t-th", hp));
        }
        out.push(hOut.join(""));
        continue;
      }

      if (/^\|[\s:-]+(?:\|[\s:-]+)*\|$/.test(line)) {
        out.push(termSpan("t-border", line));
        continue;
      }

      if (/^\|.*\|$/.test(line)) {
        var cells = line.split(/(\|)/g);
        var cOut = [];
        for (var c = 0; c < cells.length; c++) {
          var cell = cells[c];
          if (!cell) continue;
          if (cell === "|") {
            cOut.push(termSpan("t-border", cell));
          } else {
            var trimmed = cell.trim();
            var cls = "";
            if (/^(Метрика|Значение|Похожий запрос|Показы|Интент)$/.test(trimmed)) {
              cls = "t-th";
            } else if (trimmed === "Transactional") {
              cls = "t-green";
            } else if (trimmed === "Commercial") {
              cls = "t-cyan";
            } else if (/^[\d\s]+(?:\.\d+)?%?$/.test(trimmed)) {
              cls = "t-strong";
            }
            cOut.push(termSpan(cls, cell));
          }
        }
        out.push(cOut.join(""));
        continue;
      }

      out.push(escapeHtml(line));
    }

    return out.join("\n");
  }

  function formatMcpScenario(rawText) {
    var lines = String(rawText || "").split("\n");
    var out = [];

    for (var i = 0; i < lines.length; i++) {
      var line = lines[i];
      if (/^\s*\/\//.test(line)) {
        out.push(termSpan("t-dim", line));
        continue;
      }

      var jTokens = line.split(/("[^"\\]*(?:\\.[^"\\]*)*"\s*:|"[^"\\]*(?:\\.[^"\\]*)*"|\b(?:true|false|null)\b|-?\d+(?:\.\d+)?|[{}\[\],:])/g);
      var jOut = [];
      for (var j = 0; j < jTokens.length; j++) {
        var tok = jTokens[j];
        if (!tok) continue;
        if (tok.charAt(0) === '"' && /:\s*$/.test(tok)) {
          var colonIdx = tok.lastIndexOf(":");
          var keyEnd = tok.lastIndexOf('"') + 1;
          jOut.push(termSpan("t-cyan", tok.slice(0, keyEnd)));
          if (colonIdx > keyEnd) jOut.push(escapeHtml(tok.slice(keyEnd, colonIdx)));
          jOut.push(termSpan("t-border", tok.slice(colonIdx)));
        } else if (tok.charAt(0) === '"') {
          jOut.push(termSpan("t-green", tok));
        } else if (/^(?:true|false|null)$/.test(tok) || /^-?\d+(?:\.\d+)?$/.test(tok)) {
          jOut.push(termSpan("t-warn", tok));
        } else if (/^[{}\[\],:]$/.test(tok)) {
          jOut.push(termSpan("t-border", tok));
        } else {
          jOut.push(escapeHtml(tok));
        }
      }
      out.push(jOut.join(""));
    }

    return out.join("\n");
  }

  function formatTerminalOutput(key, rawText) {
    if (key === "report_md") return formatMarkdownScenario(rawText);
    if (key === "mcp") return formatMcpScenario(rawText);
    return formatTableScenario(key, rawText);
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
    if (preEl) preEl.innerHTML = formatTerminalOutput(currentScenario, item.stdout);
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
    headShy.className = "cmp-head is-ours";
    headShy.innerHTML = '<svg class="brand-mark" width="19" height="19" viewBox="0 0 32 32" fill="none" aria-hidden="true"><path d="M6 13.4Q16.5 11.8 26 5.4" stroke="currentColor" stroke-width="4.3" stroke-linecap="round"/><line x1="6" y1="22.2" x2="6" y2="26.4" stroke="currentColor" stroke-width="4.3" stroke-linecap="round"/><line x1="16" y1="19.5" x2="16" y2="26.4" stroke="currentColor" stroke-width="4.3" stroke-linecap="round"/><line x1="26" y1="14.2" x2="26" y2="26.4" stroke="currentColor" stroke-width="4.3" stroke-linecap="round"/></svg><h3></h3>';
    headShy.querySelector("h3").textContent = fixWidows(lang === "en" ? "Choose twelve-months/yandex-wordstat-mcp" : "Выбирайте twelve-months/yandex-wordstat-mcp", lang);
    cols.appendChild(headShy);

    var sumAlt = document.createElement("p");
    sumAlt.className = "cmp-summary is-alt";
    sumAlt.textContent = fixWidows(active.shortAltText, lang);
    cols.appendChild(sumAlt);

    var sumShy = document.createElement("p");
    sumShy.className = "cmp-summary is-ours";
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
    listShy.className = "choice-list is-ours";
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
      cellShy.className = "cmp-detail-cell is-ours" + (idx === lastIdx ? " is-last" : "");
      cellShy.style.setProperty("--row", rowNum);

      var cCritShy = document.createElement("span");
      cCritShy.className = "cmp-criterion";
      cCritShy.textContent = critText;
      cellShy.appendChild(cCritShy);

      var cMobShy = document.createElement("span");
      cMobShy.className = "cmp-mobile-col";
      cMobShy.textContent = "twelve-months/yandex-wordstat-mcp";
      cellShy.appendChild(cMobShy);

      var shyRow = document.createElement("div");
      shyRow.className = "cmp-cell";
      shyRow.innerHTML = '<span class="cmp-icon is-ours">' + ICONS.check + '</span><span></span>';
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
