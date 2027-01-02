<div align="right">
  <a href="README.md">Русский</a> · <strong>English</strong>
</div>

<div align="center">
  <img src="site/assets/hero-sculpture-440.png" width="164" height="164" alt="yandex-wordstat-mcp icon" />
  <h1>yandex-wordstat-mcp</h1>
  <p><strong>Fast native Rust CLI (<code>wordstat</code>) and local MCP server for Yandex Wordstat (Yandex Cloud Search API v2)</strong></p>
  <p>
    <sub>8.0 ms cold start, persistent SQLite WAL cache, API spend limits, terminal curves, Mermaid <code>xychart-beta</code> charts, brand Share of Search, exact-match audits, and Excel CSV export.</sub>
  </p>
  <hr />
  <p>
    <a href="https://twelve-months.github.io/yandex-wordstat-mcp/?lang=en"><strong>Website</strong></a> · <a href="https://github.com/twelve-months/yandex-wordstat-mcp/releases">Releases</a> · <a href="CHANGELOG.md">Changelog</a> · <a href="CONTRIBUTING.md">Contributing</a> · <a href="SECURITY.md">Security</a> · <a href="CODE_OF_CONDUCT.md">Code of Conduct</a> · <a href="AGENTS.md">AGENTS.md</a> · <a href="SKILL.md">SKILL.md</a> · <a href="skills/wordstat-research/SKILL.md">Skills</a>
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

## Key Capabilities

- **One binary for CLI, stdio MCP & HTTP MCP:** runs as an interactive terminal CLI (`wordstat ...`), on-demand
  stdio MCP server (`wordstat mcp`), or loopback Streamable HTTP server (`wordstat mcp --http`) without Node.js
  or Python.
- **Full Search API v2 + 13 flat MCP tools:** `top_requests` (`dedupeOrder` folds word-order duplicates without
  double counting), `dynamics` (`peakYoyChangePct`), `regions` (`devices` & `withinRegion`), free offline
  `region_tree` / `find_region`, `compare_phrases` (phrases or multiple regions), `demand_diff`, `exact_demand`
  (optional 4th strict-order tier `"[!word]"`), `demand_report`, `cluster_phrases`, `validate_phrase`,
  `raw_request` (`/v2/wordstat/*`), `service_status`. Responses carry routing hints, `fetchedAt`
  provenance, and unified `ok` + `schemaVersion: 1` envelopes.
- **Terminal, `charts-rs` SVG & printable HTML:** rounded tables (`comfy-table`), sparklines, terminal curves
  (`rasciigraph`), pure-Rust `charts-rs` `--svg` trend & region bar charts, site-styled printable `--html` reports
  (with offline funnel calculator, 12-item glossary, and non-overwriting `auto` naming), plus Mermaid
  `xychart-beta` charts in Markdown.
- **Budget safety, snapshots & caching:** persistent SQLite WAL cache (`0 RUB` repeat hits), snapshot history for
  `diff`, `10 RPS / 100 RPH` rate limiter, atomic budget ledger with 1h/24h caps, `--dry-run` preflight preview,
  and agent confirmation guardrails above 20 live API calls.
- **Marketing analytics & plugins:** `structuredVerdict` + `momChangePct` + `peakYoyChangePct` (multi-year peak
  volatility), `--dedupe-order`, `--within-region` (`0 RUB`), zero-cost `dominantIntent` + `suggestedPageType`,
  Share of Search (`compare` / `--by-region`), `--from-json`, `-o`, UTF-8 `--bom` CSV, 4 Agent Skills with
  references/templates in `skills/`, and `.claude-plugin/` manifests.
- **Bilingual CLI help, `server.json` & strict code:** Russian `--help` default (`--lang en` or `WORDSTAT_LANG=en`),
  registry manifest `server.json`, zero `unwrap()` / `panic!()` / `unsafe`, zero telemetry, and >=95% line coverage.

---

## Sample Terminal Output

<p align="center">
  <img src="docs/demo-terminal.png" alt="wordstat dynamics and diff terminal output" width="780" />
</p>

```sh
wordstat dynamics "кофемашина" --from -12m --format table
wordstat diff "кофемашина" --format table
```

---

## Comparison

| Capability | `twelve-months/yandex-wordstat-mcp` | `askads/mcp-yandex-wordstat` | `N1arko/yandex-wordstat-mcp` | `marketscore/marketscore-wordstat-mcp` | `baltic-tea/yandex-wordstat-mcp` | `cododel/yandex-wordstat-mcp` | `977ADAM/yandex-wordstat-mcp-golang` | `stufently/yandex-mcp` | `zai-one/yandex-mcp` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Language & runtime | **Rust (1 binary, install.sh / .ps1)** | TypeScript (Node >=20) | Python (FastMCP) | JS proxy (`mcp-remote`) | Python (FastMCP) | TypeScript (Bun) | Go | Node >=22 / Bun (from repo) | Python 3.12+ / `uv` (127 tools) |
| CLI + MCP combined | **Yes (`wordstat`, `mcp`, `--http`)** | No | No | No | No | No | No | No (MCP only) | No (MCP only) |
| All 4 v2 endpoints + `devices` | **Yes** | No `devices` in `regions` | No (`regions` missing) | Proxied via SaaS | Yes | Yes | No `devices` | Yes | Yes |
| `Api-Key` + `IAM` (`Bearer`) | **Both** | `Api-Key` only | Both | Third-party SaaS OAuth | Both | `Api-Key` only | `Api-Key` only | `Api-Key` only | Both |
| SQLite WAL cache + `diff` + `--dry-run` | **Yes** | Region tree RAM only | In-memory TTL | SaaS side | JSON under `.saved/` | Region tree RAM only | In-memory | Session RAM tree only | No Wordstat `diff` |
| Budget caps (1h / 24h) | **Yes (atomic ledger)** | No | No | 6-12 times SaaS markup | No | Basic SQLite | No | No | No Wordstat RUB limits |
| Safe retries (`retry_billed=false`) | **Yes** | Retries 5xx | Partial | SaaS side | Retries 5xx | Yes | Retries 5xx | Retries 5xx | No cost preflight |
| Terminal, SVG/HTML & calculator | **Yes (`rasciigraph`, `charts-rs`, HTML + calc, `xychart-beta`)** | No | No | No | No | No | No | No | No |
| `compare`, `diff`, `exact`, `withinRegion`, `export` | **Yes (`0 RUB`, BOM, `auto`, `-o`, `--from-json`, `--strict-order`, `--dedupe-order`)** | No | No | No | No | No | No | No | No |
| 13 MCP tools + plugins + context caps | **Yes (0 `$ref`, routing hints, `fetchedAt`, `.claude-plugin`, `skills/`)** | Basic | Basic | SaaS | Basic | Basic | Basic | Has `.claude-plugin` & 2 skills | ~22k default schema tokens, has plugin |
| Telemetry | **None** | Opt-out enabled | None | Third-party server | None | None | None | None | None |
| Cold MCP startup (M3 Max) | **8.0 ms** | 151.7 ms | Fails on `mcp 2.x` | SaaS proxy (`npx`) | 627.1 ms | 59.0 ms | 13.4 ms (HTTP) | Node/Bun runtime | Python FastMCP |
| Peak process memory (RSS) | **12.1 MB** | 82.1 MB | - | Node + proxy | 107.0 MB | 52.5 MB | 16.8 MB | Node runtime | Python runtime |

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

The installer downloads a single prebuilt binary. You do not need Rust, `mise`, Node.js, or Python.

**macOS / any Linux (static `musl`, zero dependencies, verifies `SHA256SUMS.txt`):**

```sh
curl -fsSL https://raw.githubusercontent.com/twelve-months/yandex-wordstat-mcp/main/install.sh | sh
```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/twelve-months/yandex-wordstat-mcp/main/install.ps1 | iex
```

**Alternative via `mise` or Cargo from source:**

```bash
mise use -g github:twelve-months/yandex-wordstat-mcp@latest
# or build from source:
cargo install --git https://github.com/twelve-months/yandex-wordstat-mcp.git --locked
```

Re-running the installer updates `wordstat` to the latest release. Prebuilt archives with `SHA256SUMS.txt`
also live on the [Releases page](https://github.com/twelve-months/yandex-wordstat-mcp/releases).

### 3. Setup via AI Agent (1 Prompt) or Manually

Paste this prompt to your AI agent (Claude, Grok Build, Antigravity `agy`, Codex, Qwen Code). It reads
[Section 0 of AGENTS.md](AGENTS.md#0-установка-подключение-mcp-клиентов-и-удаление)
to install `wordstat`, configure detected clients, or cleanly uninstall later:

```text
Read Section 0 of https://github.com/twelve-months/yandex-wordstat-mcp/blob/main/AGENTS.md:
install the wordstat binary (via install.sh / install.ps1, mise, or cargo), ask me for WORDSTAT_API_KEY,
WORDSTAT_FOLDER_ID (and optional budget caps), register wordstat mcp in my current client, ask whether
to add other detected clients, and verify with wordstat doctor.
If I ask to uninstall later, follow the uninstall checklist there.
```

Or connect manually (**Claude Desktop / Grok Build / Antigravity (`agy`) / Qwen Code**, `mcp_config.json`):

```json
{
  "mcpServers": {
    "yandex-wordstat": {
      "command": "wordstat",
      "args": ["mcp"],
      "env": {
        "WORDSTAT_API_KEY": "YOUR_API_KEY",
        "WORDSTAT_FOLDER_ID": "YOUR_FOLDER_ID"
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

Choose an output format via `--format` (`json`, `pretty`, `jsonl`, `csv`, `tsv`, `table`, `markdown`) and
write files with `-o` / `--output <PATH>`. Pass JSON batches via `--from-json <PATH>` (which preserves custom
`input` fields) or phrase lists via `--stdin` / `--file`. Control ANSI color with `--color auto|always|never`
or `NO_COLOR`, and set HTTP timeouts via `--timeout-ms <MS>`. Both `--region` and `--by-region` accept numeric
IDs or region names (for example, `--region "Москва"`).

```bash
wordstat --dry-run report "кофемашина" --exact-check --devices-split --format table
wordstat top "купить кофемашину" --region "Москва" --dedupe-order --format table
wordstat top --from-json queries.json -o auto
wordstat dynamics "кофемашина" --period monthly --from -24m --svg auto --format table
wordstat compare "Philips" "DeLonghi" "Jura" --with-dynamics --with-exact --format table
wordstat compare "кофемашина" --by-region "Москва" --by-region "Санкт-Петербург" --format table
wordstat regions "кофемашина" --mode cities --within-region "Московская область" --format table
wordstat diff "кофемашина" --format table
wordstat diff "кофемашина" --mode regions --refresh --format table
wordstat exact "купить кофемашину" --strict-order --format table
wordstat devices "купить кофемашину" --format table
wordstat report "кофемашина" --exact-check --devices-split --svg auto --html auto
wordstat export "кофемашина" --out direct.csv --minus-out minus.txt --format table
wordstat region find "Королёв" --format table
wordstat cluster --from-file top.json --max-clusters 12 --format table -o clusters.json
wordstat operator build "работа из дома" --exact --order --exclude бесплатно
wordstat cache stats
wordstat budget
wordstat mcp --http --port 8787
```

---

## MCP: 13 Tools, 5 Prompts & 2 Resources

All schemas are flat inline JSON (zero `$ref`) with unified `ok` and `schemaVersion: 1` response envelopes,
`billing.fetchedAt` UTC provenance, model routing hints (`Use when / Do not use for`), context-saving controls
(`returnLimit`, `includePoints`), registry manifest [`server.json`](server.json), and Claude Code plugin
[`.claude-plugin/plugin.json`](.claude-plugin/plugin.json).

| Tool | Cost | Purpose |
| :--- | :--- | :--- |
| `top_requests` | 0.02 RUB / cache miss | Top & associations, intents, `dedupeOrder`, minus words, and `returnLimit` |
| `dynamics` | 0.02 RUB / cache miss | Period series, `structuredVerdict`, `momChangePct`, `peakYoyChangePct` (`includePoints` `>36`) |
| `regions` | 0.05 RUB / cache miss | Regional/city breakdown, `devices`, offline `withinRegion` (`0 RUB`), `affinityIndex` |
| `compare_phrases` | from 0.04 RUB / miss | Compare 2..=20 phrases or one phrase across `compareRegions` (Share, `"!"`, YoY) |
| `demand_diff` | 0 RUB (or 0.02-0.05 RUB w/ `refresh`) | Diff latest 2 SQLite snapshots (`top` or `regions`): rising, falling, new phrases |
| `exact_demand` | 0.06-0.14 RUB / miss | Tiers (`broad`, `"quoted"`, `"!exact"`, opt. `includeStrictOrder`) + device split |
| `demand_report` | from 0.09 RUB / miss | Consulting Markdown report with Mermaid charts, `includeExact`, `includeDevices`, associations |
| `find_region` | 0 RUB | Offline region ID lookup with Russian `ё->е` folding |
| `region_tree` | 0 RUB | Wordstat region hierarchy inspection |
| `cluster_phrases` | 0 RUB via `items` | Local modifier-based clustering with `dominantIntent` & `suggestedPageType` |
| `validate_phrase` | 0 RUB | Offline operator validation & builder (`!`, `+`, `""`, `[]`, `()`, `\|`, `-`) |
| `raw_request` | 0-0.05 RUB | Raw `POST` against `/v2/wordstat/*` with SSRF allowlist |
| `service_status` | 0 RUB | Redacted config diagnostics, SQLite stats, and 1h/24h budget totals |

- **Prompts:** `consult_demand`, `semantic_core`, `seasonality_audit`, `competitor_compare`, `regional_expansion`.
- **Resources:** `wordstat://guide/operators`, `wordstat://guide/metrics`.
- **Modular Agent Skills (`skills/`) & Claude Plugin (`.claude-plugin/`):** `wordstat-research` (including
  operator reference and report template), `wordstat-clustering`, `wordstat-competitors`, and `wordstat-regional`
  install via `npx skills add twelve-months/yandex-wordstat-mcp` or Claude Code plugins. These skills require
  confirmation above 20 live API calls, account for metro-IP spillover in suburbs, and use `auto` report naming.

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
| `WORDSTAT_TIMEOUT_MS` | - | `30000` | HTTP request timeout in milliseconds (min `100`) |
| `WORDSTAT_MAX_RETRIES` | - | `3` | Retry count for `429` and transient network errors |
| `WORDSTAT_MAX_CONCURRENCY` | - | `4` | Max concurrent outbound API requests |
| `WORDSTAT_MAX_COST_RUB_PER_HOUR` | - | unset | Max 1h spend ceiling (RUB) |
| `WORDSTAT_MAX_COST_RUB_PER_DAY` | - | unset | Max 24h spend ceiling (RUB) |
| `WORDSTAT_RETRY_BILLED` | - | `false` | Retry billed `5xx`/timeouts automatically |
| `HTTPS_PROXY` / `HTTP_PROXY` / `NO_PROXY` | - | OS env | Standard HTTP(S) proxy and bypass settings for the network client |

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
