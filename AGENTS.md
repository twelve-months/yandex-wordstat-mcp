# Инструкция для ИИ-агентов

## Архитектура репозитория

- [src/config.rs](src/config.rs) — загрузка переменных окружения, алиасы, проверка байтов ключа и degraded-режим.
- [src/client.rs](src/client.rs) — асинхронный клиент Search API v2, батчинг, SSRF-защита и безопасные ретраи.
- [src/store.rs](src/store.rs) — SQLite WAL кэш ответов и атомарный ledger бюджета в копейках.
- [src/rate_limit.rs](src/rate_limit.rs) — асинхронный rate limiter (`10 RPS / 100 RPH`) с подменяемыми часами.
- [src/operators.rs](src/operators.rs), [src/dates.rs](src/dates.rs), [src/regions.rs](src/regions.rs) —
  проверка операторов Вордстата, выравнивание дат и индекс регионов (`ё→е`).
- [src/analytics.rs](src/analytics.rs), [src/report.rs](src/report.rs) — локальная аналитика и отчёты.
- [src/mcp/](src/mcp/mod.rs), [src/cli.rs](src/cli.rs) — единый слой MCP (`stdio` JSON-RPC 2.0) и CLI.

## Жёсткие правила разработки

1. Никаких `unwrap()`, `expect()`, `panic!()` и `unsafe` в рабочем коде (`src/`, вне `#[cfg(test)]`).
2. Никакой телеметрии; в `wordstat mcp` весь служебный вывод направляется строго в `stderr`.
3. Новые или изменённые MCP-инструменты обязаны иметь плоскую inline-схему без `$ref` и все 4 аннотации.
4. Перед любым коммитом обязательно запускайте `mise run check` (покрытие строк должно оставаться `>=95%`).
5. Никогда не добавляйте в код, тесты и документацию личные пути, токены или реальные `folderId`.
