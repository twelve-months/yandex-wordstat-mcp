# Правила разработки и релизов

## 1. Ветки и коммиты

- Работайте в отдельных ветках от `main`:
  - `feat/<slug>` — новая функциональность;
  - `fix/<slug>` — исправление ошибок;
  - `docs/<slug>` — документация и правила.
- Прямые коммиты в `main` без прохождения проверок не допускаются.
- При работе под аккаунтом `twelve-months` настраивайте параметры Git строго локально в `.git/config`,
  не изменяя глобальный `~/.gitconfig` (см. также [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) и
  [SECURITY.md](SECURITY.md)):

```bash
git config --local user.name "twelve-months"
git config --local user.email "twelve-months@users.noreply.github.com"
git config --local core.sshCommand "ssh -i ~/.ssh/id_ed25519_twelve_months -o IdentitiesOnly=yes"
mise run hooks
```

## 2. Политика конфиденциальности (Zero Secrets)

**Запрещено** коммитить или включать в примеры, тесты и документацию:

- реальные `WORDSTAT_API_KEY`, `WORDSTAT_IAM_TOKEN`, `WORDSTAT_FOLDER_ID` и любые токены;
- личные системные пути, имена пользователей, email-адреса и реальные серверные логи.

## 3. Обязательные проверки перед коммитом и релизом

```bash
mise run check   # fmt, clippy -D warnings, cargo-deny, cargo-machete, taplo, yamllint, shellcheck,
                 # rumdl, typos, vale, lychee, gitleaks, cargo-llvm-cov (>=95%), cargo test --doc
```

Порядок выпуска релиза `vX.Y.Z`:

1. Обновите `version` в `Cargo.toml`, `server.json`, `.claude-plugin/plugin.json` и
   `.claude-plugin/marketplace.json`, синхронизируйте сайт командой `python3 scripts/build_site.py --sync`,
   добавьте секцию в [`CHANGELOG.md`](CHANGELOG.md) и убедитесь, что `mise run check` проходит без ошибок.
2. Зафиксируйте изменения, создайте аннотированный тег `git tag -a vX.Y.Z -m "vX.Y.Z"` и отправьте в `origin`.
3. Дождитесь зелёных workflow `CI` и `Release` на GitHub: `Release` собирает статические архивы
   Linux `musl` (`x86_64`, `aarch64`), бинарники Windows (`x86_64`) и macOS (`arm64`, `x86_64`)
   и общий `SHA256SUMS.txt`.
