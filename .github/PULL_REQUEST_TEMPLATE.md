## Описание · Summary

<!-- Кратко опишите, что изменено и зачем · Briefly describe what changed and why. -->

Связанный Issue (если есть): #

## Тип изменения · Type of Change

- [ ] `feat:` новая возможность · new feature
- [ ] `fix:` исправление ошибки · bug fix
- [ ] `docs:` документация, README или `site/` · documentation / website
- [ ] `refactor:` рефакторинг без изменения поведения · refactor

## Обязательный чек-лист · Checklist

- [ ] Запущен `mise run check` (`fmt`, `clippy`, `deny`, `machete`, `lint:prose`, `lint:license`, `gitleaks`, покрытие тестами ≥95%)
- [ ] Нет `unwrap()`, `expect()`, `panic!()`, `unsafe` в `src/` (вне `#[cfg(test)]`), нет телеметрии и вывода вне `stderr` в `wordstat mcp`
- [ ] При добавлении или изменении MCP-инструментов сохранена плоская inline-схема без `$ref` и все 4 аннотации
- [ ] Нет личных путей, реальных токенов или `folderId` в коде, тестах, документации и `site/`
