<div align="right">
  <a href="README.md">Русский</a> · <strong>English</strong>
</div>

<div align="center">
  <img src="site/assets/readme-icon.png" width="256" height="256" alt="yandex-wordstat-mcp icon" />
  <h1>yandex-wordstat-mcp</h1>
  <p><strong>Fast native Rust CLI (<code>wordstat</code>) and local MCP server for Yandex Wordstat (Yandex Cloud Search API v2)</strong></p>
  <p>
    <sub>8.0 ms cold start, persistent SQLite WAL cache, integer kopeck budget ledger, terminal curves, Mermaid <code>xychart-beta</code> charts, brand Share of Search, exact-match audits, and Excel CSV export.</sub>
  </p>
  <hr />
  <p>
    <a href="https://twelve-months.github.io/yandex-wordstat-mcp/?lang=en"><strong>Website</strong></a> · <a href="https://github.com/twelve-months/yandex-wordstat-mcp/releases">Releases</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="SECURITY.md">Security</a> · <a href="CODE_OF_CONDUCT.md">Code of Conduct</a> · <a href="AGENTS.md">AGENTS.md</a> · <a href="SKILL.md">SKILL.md</a>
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

## Key Capabilities

- **One binary for CLI and AI agents:** runs both as an interactive terminal CLI (`wordstat ...`) and an on-demand
  stdio MCP server (`wordstat mcp`) without Node.js, Python, or background daemons.
- **Full Search API v2 + 12 flat MCP tools:** `top_requests`, `dynamics`, `regions` (with `devices`), free offline
  `region_tree` / `find_region`, `compare_phrases`, `exact_demand`, `demand_report`, `cluster_phrases`,
  `validate_phrase`, `raw_request` (SSRF-locked to `/v2/wordstat/*`), and `service_status`.
- **Terminal & chat charts:** rounded Unicode tables (`comfy-table`), sparklines, multi-line terminal curves with Y-axis
  (`rasciigraph`), plus native `mermaid` `xychart-beta` line/bar charts inside Markdown reports and MCP responses.
- **Budget safety & caching:** persistent SQLite WAL response cache (`0 RUB` repeat hits), `10 RPS / 100 RPH` sliding
  rate limiter, atomic kopeck ledger with 1h/24h caps, and zero-network `--dry-run` preflight cost preview.
- **Marketing & SEO research workflows:** 2..=20 brand Share of Search comparison (`compare`), broad vs `"quoted"` vs
  `"!exact"` inflation check (`exact`), `desktop` / `phone` / `tablet` device split (`devices`), `0 RUB` adjacent
  upsell `associations`, minus-word extraction, and UTF-8 `--bom` CSV export for Excel and Yandex Direct.
- **Bilingual CLI help & strict engineering:** Russian `--help` by default or English via `--lang en` /
  `WORDSTAT_LANG=en`, zero `unwrap()` / `panic!()` / `unsafe` in production code, zero telemetry, and >=95% line coverage.

---

## Sample Terminal Output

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

## Comparison

| Capability | `twelve-months/yandex-wordstat-mcp` | `askads/mcp-yandex-wordstat` | `N1arko/yandex-wordstat-mcp` | `marketscore/marketscore-wordstat-mcp` | `baltic-tea/yandex-wordstat-mcp` | `cododel/yandex-wordstat-mcp` | `977ADAM/yandex-wordstat-mcp-golang` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Language & runtime | **Rust (native binary)** | TypeScript (Node >=20) | Python (FastMCP) | JS proxy (`mcp-remote`) | Python (FastMCP) | TypeScript (Bun) | Go |
| CLI + MCP combined | **Yes (`wordstat` + `mcp`)** | No | No | No | No | No | No |
| All 4 v2 endpoints + `devices` | **Yes** | No `devices` in `regions` | No (`regions` missing) | Proxied via SaaS | Yes | Yes | No `devices` |
| `Api-Key` + `IAM` (`Bearer`) | **Both** | `Api-Key` only | Both | Third-party SaaS OAuth | Both | `Api-Key` only | `Api-Key` only |
| SQLite WAL cache + `--dry-run` | **Yes** | Region tree RAM only | In-memory TTL | SaaS side | JSON under `.saved/` | Region tree RAM only | In-memory |
| Kopeck budget caps (1h / 24h) | **Yes (atomic ledger)** | No | No | 6-12x SaaS markup | No | Basic SQLite | No |
| Safe retries (`retry_billed=false`) | **Yes** | Retries 5xx | Partial | SaaS side | Retries 5xx | Yes | Retries 5xx |
| Terminal & Mermaid charts | **Yes (`rasciigraph` + `xychart-beta`)** | No | No | No | No | No | No |
| `compare`, `exact`, `export --bom` | **Yes (`0 RUB` local + BOM)** | No | No | No | No | No | No |
| Telemetry | **None** | Opt-out enabled | None | Third-party server | None | None | None |
| Cold MCP startup (M3 Max) | **8.0 ms** | 151.7 ms | Fails on `mcp 2.x` | SaaS proxy (`npx`) | 627.1 ms | 59.0 ms | 13.4 ms (HTTP) |
| Peak process memory (RSS) | **12.1 MB** | 82.1 MB | - | Node + proxy | 107.0 MB | 52.5 MB | 16.8 MB |

### Benchmark Notes

- **Where the gap is large:** cold MCP startup (`8.0 ms` vs `59-627 ms` on Bun/Node/Python), memory footprint (`12.1 MB`
  vs `52.5-107.0 MB` RSS), and cached repeats (disk SQLite WAL responds in `9.7 ms` for `0 RUB`).
- **Where network dominates:** an uncached live call to `searchapi.api.cloud.yandex.net` waits on upstream latency
  (`~150-400 ms`) regardless of language; batching and persistent caching remove redundant upstream calls.
- **Methodology:** Apple M3 Max (macOS), median of cold `initialize` + `tools/list` runs and `maximum resident set size`
  (`/usr/bin/time -l`) on the same machine.

---

## Quick Setup

### 1. Create Yandex Cloud Credentials

Fetch two credentials from [Yandex Cloud Search API](https://yandex.cloud/en/docs/search-api/):

1. Create a service account in your folder with role **`search-api.webSearch.user`**.
2. Issue an **API key** (`yc.search-api.execute`) for `WORDSTAT_API_KEY` and copy the folder ID for `WORDSTAT_FOLDER_ID`.
   Temporary IAM tokens are also accepted via `WORDSTAT_IAM_TOKEN`.

### 2. Install `wordstat`

```bash
mise use -g github:twelve-months/yandex-wordstat-mcp@latest
# or build from source:
cargo install --git https://github.com/twelve-months/yandex-wordstat-mcp --locked
```

Prebuilt binaries with `SHA256SUMS.txt` are published on the [Releases page](https://github.com/twelve-months/yandex-wordstat-mcp/releases).

### 3. Connect Your MCP Client

**Claude Desktop / Grok Build / Windsurf / Antigravity (`agy`, `mcp_config.json`):**

```json
{
  "mcpServers": {
    "yandex-wordstat": {
      "command": "wordstat",
      "args": ["mcp"],
      "env": {
        "WORDSTAT_API_KEY": "YOUR_API_KEY",
        "WORDSTAT_FOLDER_ID": "YOUR_FOLDER_ID",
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
  -e WORDSTAT_API_KEY="YOUR_API_KEY" \
  -e WORDSTAT_FOLDER_ID="YOUR_FOLDER_ID" \
  -- wordstat mcp
```

**Codex CLI (`~/.codex/config.toml`):**

```toml
[mcp_servers.yandex_wordstat]
command = "wordstat"
args = ["mcp"]

[mcp_servers.yandex_wordstat.env]
WORDSTAT_API_KEY = "YOUR_API_KEY"
WORDSTAT_FOLDER_ID = "YOUR_FOLDER_ID"
```

### 4. Verify (`0 RUB`)

```bash
wordstat --lang en --help        # English help (Russian by default)
wordstat doctor --live           # verify config, SQLite, and free getRegionsTree
```

---

## CLI Subcommands

Output formats via `--format`: `json`, `pretty`, `jsonl`, `csv`, `tsv`, `table`, `markdown`.
ANSI coloring via `--color auto|always|never` and `NO_COLOR`.

```bash
wordstat --dry-run report "кофемашина" --exact-check --devices-split --format table
wordstat top "купить кофемашину" --region 213 --format table
wordstat dynamics "кофемашина" --period monthly --from -12m --format table
wordstat compare "Philips" "DeLonghi" "Jura" --with-dynamics --with-exact --format table
wordstat exact "купить кофемашину" --format table
wordstat devices "купить кофемашину" --format table
wordstat report "кофемашина" --exact-check --devices-split --format markdown
wordstat export "кофемашина" --out direct.csv --minus-out minus.txt --format table
wordstat region find "Королёв" --format table
wordstat operator build "работа из дома" --exact --order --exclude бесплатно
wordstat cache stats
wordstat budget
```

---

## MCP: 12 Tools, 5 Prompts & 2 Resources

| Tool | Cost | Purpose |
| :--- | :--- | :--- |
| `top_requests` | 0.02 RUB / cache miss | Top and associated queries, intents, noise filter, minus words |
| `dynamics` | 0.02 RUB / cache miss | Daily/weekly/monthly demand series, seasonality, and YoY (`+` only) |
| `regions` | 0.05 RUB / cache miss | Regional/city distribution, `devices`, `share`, and `affinityIndex` |
| `compare_phrases` | from 0.04 RUB / miss | Compare 2..=20 phrases/brands (Share of Search, strict `"!"`, YoY, Mermaid) |
| `exact_demand` | 0.06-0.12 RUB / miss | Broad vs `"quoted"` vs `"!exact"` tiers plus optional device split |
| `demand_report` | from 0.09 RUB / miss | Consulting Markdown report with Mermaid charts, `includeExact`, `includeDevices`, associations |
| `find_region` | 0 RUB | Offline region ID lookup with Russian `ё->е` folding |
| `region_tree` | 0 RUB | Wordstat region hierarchy inspection |
| `cluster_phrases` | 0 RUB via `items` | Local modifier-based clustering into ad-group drafts |
| `validate_phrase` | 0 RUB | Offline operator validation & builder (`!`, `+`, `""`, `[]`, `()`, `\|`, `-`) |
| `raw_request` | 0-0.05 RUB | Raw `POST` against `/v2/wordstat/*` with SSRF allowlist |
| `service_status` | 0 RUB | Redacted config diagnostics, SQLite stats, and 1h/24h budget totals |

- **Prompts:** `consult_demand`, `semantic_core`, `seasonality_audit`, `competitor_compare`, `regional_expansion`.
- **Resources:** `wordstat://guide/operators`, `wordstat://guide/metrics`.

---

## Environment Variables

| Variable | Aliases | Default | Description |
| :--- | :--- | :--- | :--- |
| `WORDSTAT_API_KEY` | `YC_SEARCH_API_KEY`, `YANDEX_*` | - | Yandex Cloud service account API key |
| `WORDSTAT_IAM_TOKEN` | `YC_IAM_TOKEN`, `YANDEX_IAM_TOKEN` | - | Temporary IAM Bearer token |
| `WORDSTAT_FOLDER_ID` | `YC_FOLDER_ID`, `YANDEX_CLOUD_FOLDER_ID` | - | Yandex Cloud folder ID |
| `WORDSTAT_AUTH_MODE` | - | auto | Force `api_key` or `iam` |
| `WORDSTAT_API_BASE` | `WORDSTAT_BASE_URL` | `https://searchapi.api.cloud.yandex.net` | Search API v2 base URL |
| `WORDSTAT_LANG` | - | `ru` | CLI `--help` language (`ru` or `en`) |
| `WORDSTAT_DB_PATH` | - | OS cache dir | Path to SQLite cache & budget ledger DB |
| `WORDSTAT_CACHE_ENABLED` | - | `true` | Enable SQLite response caching |
| `WORDSTAT_CACHE_TTL_SEC` | - | `86400` | Search cache TTL (seconds) |
| `WORDSTAT_REGIONS_TTL_SEC` | - | `604800` | Region tree cache TTL (seconds) |
| `WORDSTAT_RPS` / `WORDSTAT_RPH` | - | `10` / `100` | Local sliding-window rate limits |
| `WORDSTAT_MAX_COST_RUB_PER_HOUR` | - | unset | Max 1h spend ceiling (RUB) |
| `WORDSTAT_MAX_COST_RUB_PER_DAY` | - | unset | Max 24h spend ceiling (RUB) |
| `WORDSTAT_RETRY_BILLED` | - | `false` | Retry billed `5xx`/timeouts automatically |

---

## Development & Verification

```bash
mise run check       # fmt, clippy, cargo deny, machete, taplo/yamllint, rumdl/typos/vale/lychee, gitleaks, >=95% cov
mise run site:build  # build static GitHub Pages output under _site
mise run install     # rebuild and install ~/.cargo/bin/wordstat
```

---

## License & Contact

Source-available for audit and free noncommercial use under the
[PolyForm Strict License 1.0.0](LICENSE). Modification, rebranding, redistribution, and
commercial use require a separate license from the author. For licensing inquiries and feedback:
[twelve.months.one.year@gmail.com](mailto:twelve.months.one.year@gmail.com).
