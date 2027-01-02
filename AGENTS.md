# Инструкция для ИИ-агентов

## 0. Установка, подключение MCP-клиентов и удаление

### 0.1 Установка и подключение MCP-клиентов

1. **Определение среды (read-only):** проверьте, в каком клиенте запущен агент, и найдите
   остальные установленные клиенты на машине, не меняя чужие записи:
   - **Antigravity (`agy`)**: `~/.gemini/config/mcp_config.json`
     (устаревший `~/.gemini/antigravity/mcp_config.json` не дублировать);
   - **Claude Code**: `claude mcp add yandex-wordstat ... -- wordstat mcp` или `~/.claude.json`;
   - **Claude Desktop**: `~/Library/Application Support/Claude/claude_desktop_config.json` (macOS),
     `~/.config/Claude/claude_desktop_config.json` (Linux) или
     `%APPDATA%\Claude\claude_desktop_config.json` (Windows; для остальных клиентов `~` = `%USERPROFILE%`);
   - **Codex CLI**: `~/.codex/config.toml` (секция `[mcp_servers.yandex_wordstat]`);
   - **Grok Build**: глобальный или проектный `mcp.json`;
   - **Qwen Code**: `~/.qwen/settings.json` (объект `mcpServers`).
2. **Короткий опрос пользователя (одним списком до правок):**
   - `WORDSTAT_API_KEY` (или `WORDSTAT_IAM_TOKEN`) и `WORDSTAT_FOLDER_ID`;
   - опциональные лимиты бюджета в рублях (`WORDSTAT_MAX_COST_RUB_PER_HOUR` и `WORDSTAT_MAX_COST_RUB_PER_DAY` —
     по умолчанию выключены; если включаете, задайте оба и соблюдайте `DAY >= HOUR`);
   - подключать только текущий клиент или добавить также остальные найденные (перечислите их).
3. **Установка бинарника `wordstat`:** выберите доступный способ в порядке приоритета:
   1) официальный установщик без зависимостей —
      macOS / Linux:
      `curl -fsSL https://raw.githubusercontent.com/twelve-months/yandex-wordstat-mcp/main/install.sh | sh`,
      Windows (PowerShell):
      `irm https://raw.githubusercontent.com/twelve-months/yandex-wordstat-mcp/main/install.ps1 | iex`;
   2) `mise use -g github:twelve-months/yandex-wordstat-mcp@latest` (если установлен `mise`);
   3) `cargo install --git https://github.com/twelve-months/yandex-wordstat-mcp.git --locked`
      (если установлен Rust/Cargo) или готовый архив из Releases с проверкой `SHA256SUMS.txt`.
4. **Настройка и проверка:** аккуратно вмержите только запись `yandex-wordstat`
   (`command = "wordstat"`, `args = ["mcp"]`) в конфиги выбранных клиентов без затирания других MCP-серверов.
   Если `wordstat` установлен в `~/.local/bin` или `%LOCALAPPDATA%\wordstat\bin` и GUI-клиент
   не видит этот каталог в `PATH`, укажите в `command` абсолютный путь к бинарнику (или добавьте каталог в `PATH`).
   После настройки проверьте окружение командой `wordstat doctor` (`0 ₽`). Значения ключей в чат и логи не выводите.

### 0.2 Удаление (self-uninstall)

1. Спросите пользователя: отключить `yandex-wordstat` только у отдельных клиентов или удалить полностью.
2. Удалите только запись `yandex-wordstat` из выбранных (или всех найденных) конфигов
   и проверьте валидность JSON/TOML.
3. При полном удалении уберите бинарник `wordstat` (`command -v wordstat` или `where wordstat` на Windows)
   и отдельно спросите подтверждение перед удалением локальной БД кэша и бюджета
   (`~/Library/Caches/yandex-wordstat-mcp/state.sqlite*` на macOS,
   `~/.cache/yandex-wordstat-mcp/state.sqlite*` на Linux,
   `%LOCALAPPDATA%\yandex-wordstat-mcp\state.sqlite*` на Windows) и клонированной папки репозитория.

## Архитектура репозитория

- [src/config.rs](src/config.rs) — загрузка переменных окружения, алиасы, проверка байтов ключа и degraded-режим.
- [src/client.rs](src/client.rs) — асинхронный клиент Search API v2, батчинг, SSRF-защита и безопасные ретраи.
- [src/store.rs](src/store.rs) — SQLite WAL кэш ответов, история снимков (`diff`) и атомарный целочисленный ledger бюджета.
- [src/rate_limit.rs](src/rate_limit.rs) — асинхронный rate limiter (`10 RPS / 100 RPH`) с подменяемыми часами.
- [src/operators.rs](src/operators.rs), [src/dates.rs](src/dates.rs), [src/regions.rs](src/regions.rs) —
  проверка операторов Вордстата, выравнивание дат и индекс регионов (`ё→е`).
- [src/analytics.rs](src/analytics.rs), [src/report.rs](src/report.rs) — локальная аналитика
  (`structuredVerdict`, `momChangePct`, `dominantIntent`, `suggestedPageType`, `--dedupe-order`, `--strict-order`),
  `diff` снимков, отчёты (`--html` со словарём метрик, `--svg`) и сравнения.
- [src/format.rs](src/format.rs) — форматтеры вывода, спарклайны, `rasciigraph` и pure-Rust `charts-rs` `SVG`.
- [src/mcp/](src/mcp/mod.rs), [src/cli.rs](src/cli.rs), [server.json](server.json) — 13 инструментов MCP
  (`stdio` и HTTP `--http`, routing-подсказки, `ok` + `schemaVersion: 1`, `fetchedAt`), манифест реестра и CLI
  (`-o`/`--output`, `--from-json`, `--svg`, `--html`).
- [skills/](skills/wordstat-research/SKILL.md), [SKILL.md](SKILL.md), [.claude-plugin/](.claude-plugin/plugin.json),
  [install.sh](install.sh) / [install.ps1](install.ps1), [site/](site/index.html) и [CHANGELOG.md](CHANGELOG.md) —
  модульные навыки ИИ-агентов, плагин Claude Code, установщики без зависимостей, сайт и история версий.

## Жёсткие правила разработки

1. Никаких `unwrap()`, `expect()`, `panic!()` и `unsafe` в рабочем коде (`src/`, вне `#[cfg(test)]`).
2. Никакой телеметрии; в `wordstat mcp` весь служебный вывод пишется строго в `stderr`.
3. Новые или изменённые MCP-инструменты обязаны иметь плоскую inline-схему без `$ref` и все 4 аннотации.
4. Перед любым коммитом обязательно запускайте `mise run check` (покрытие строк должно оставаться `>=95%`).
5. Никогда не добавляйте в код, тесты и документацию личные пути, токены или реальные `folderId`.
6. Любые пользовательские и маркетинговые тексты, README, `CHANGELOG.md` и документацию вычитывайте
   через локальные скиллы в `.agents/skills/` согласно правилу `.agents/rules/writing-humanizer.md`.
