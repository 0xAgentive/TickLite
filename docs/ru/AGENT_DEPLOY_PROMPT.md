[🇬🇧 English](../AGENT_DEPLOY_PROMPT.md) | **🇷🇺 Русский** | [← README.ru.md](../../README.ru.md)

# Универсальный промпт-ТЗ для любого локального ИИ-агента (развёртывание TickLite)

Скопируйте блок ниже **целиком** и вставьте в любого локального coding-агента с доступом к терминалу (Claude Code, Codex, Antigravity, Cursor, Windsurf, Cline, Aider). Заполните только раздел `ПАРАМЕТРЫ ПОЛЬЗОВАТЕЛЯ` в начале.

---

```markdown
# ЗАДАНИЕ: Безопасное развёртывание контура TickLite (Desktop + Android + VPS Sync)

Ты — инженер по развёртыванию и безопасности. Разверни репозиторий **TickLite** (Rust + SQLite WAL/FTS5 + Tauri v2 + Svelte 5 + Android Kotlin + Axum Multi-Account Sync Server) на моём ПК, Android-телефоне и VPS строго по фазам ниже.

## ПАРАМЕТРЫ ПОЛЬЗОВАТЕЛЯ (заполнить перед отправкой)
- `REPO_DIR`: `./TickLite` (или путь, куда склонировать `https://github.com/0xAgentive/TickLite.git`)
- `DEPLOY_DESKTOP`: `true`        # Windows 10/11 x64
- `DEPLOY_ANDROID`: `true`        # true, если нужно собрать и установить APK по ADB
- `DEPLOY_VPS`: `true`            # false, если нужен только локальный Local-First режим
- `VPS_HOST`: `user@your-vps-ip`  # SSH-хост (только при DEPLOY_VPS=true)
- `VPS_SSH_KEY`: `~/.ssh/id_ed25519`
- `VPS_DOMAIN`: `sync.yourdomain.com`
- `TICKLITE_MAX_TENANTS`: `2`     # От 1 до 10 изолированных аккаунтов (пар ПК+телефон)
- `PREFERRED_PORT`: `3202`        # Локальный loopback-порт (если занят — выбрать свободный)
- `PROTECTED_SERVICES`: ``        # Опционально: имена критичных systemd-юнитов/контейнеров через запятую
- `AI_MODE`: `auto`               # `claude_code` | `agy_cli` | `openai_compat` | `ollama` | `off`

---

## ЖЁСТКИЕ ИНВАРИАНТЫ БЕЗОПАСНОСТИ (FAIL-CLOSED)
1. **Нулевой ущерб существующему VPS:** категорически запрещено перезапускать, перенастраивать, удалять или изменять любые существующие сервисы, Docker-контейнеры, базы данных, firewall-правила или чужие виртуальные хосты reverse-proxy.
2. **Секреты:** никогда не выводи пароли, Bearer-токены, содержимое `.jks`/`.env` или полные `ticklite://pair?...` URI в логи, отчёты или Git. Пароли передавай только через `stdin` (`--password-stdin`).
3. **Запрет на коммит артефактов:** не добавляй в Git `*.db`, `*.apk`, `*.jks`, `*.env`, `tenants.json`, локальные ключи и пути.
4. **Стоп-кран перед мутациями VPS:** перед любым изменением на VPS выполни **Фазу 0 (Read-Only Preflight)**, выведи таблицу проверки и **дождись моего подтверждения**, если обнаружен хотя бы один конфликт, нехватка RAM (< 80 МБ свободно) / диска (< 500 МБ) или нестандартный прокси.
5. **Откат:** перед правкой любого конфига прокси (Caddy / Nginx / Traefik) создавай timestamp-бэкап. При ошибке `caddy validate` / `nginx -t` / `/health` немедленно откатывай файл из бэкапа.

---

## ФАЗА 0 — Обязательный Read-Only Preflight (VPS + Локальная машина)

### 0.1 Проверка локальной машины (ничего не устанавливать без проверки)
Выполни и покажи в таблице версии / наличие:
- `git --version`, `rustc --version`, `cargo --version`, `node --version`, `npm --version`
- При `DEPLOY_ANDROID=true`: `java -version`, `echo $JAVA_HOME`, `echo $ANDROID_HOME`, `echo $NDK_HOME`, `rustup target list --installed | grep aarch64-linux-android`, `adb devices -l`
- Наличие CLI-агентов для AI Relay (опционально): `claude --version`, `agy --version`

### 0.2 Read-Only Preflight на VPS (СТРОГО только чтение, если `DEPLOY_VPS=true`)
Подключись по SSH и выполни только read-only диагностику:
1. Ресурсы: `uname -a`, `awk '/MemTotal|MemAvailable/ {print}' /proc/meminfo`, `df -Pm /var/lib /opt /etc`.
2. Сетевые порты: `ss -tulpn` — проверь, свободен ли `PREFERRED_PORT` (если занят, подбери первый свободный loopback-порт в диапазоне `3202..3299`).
3. Существующие сервисы и контейнеры (**снимок baseline для проверки иммунитета!**):
   - `systemctl list-units --type=service --state=running --no-pager`
   - Если есть Docker: `docker ps --format '{{.Names}}|{{.Image}}|{{.Status}}|{{.Ports}}'`
   - Зафиксируй `ActiveEnterTimestamp` всех критичных юнитов (прокси, VPN, сайты, БД, `PROTECTED_SERVICES`).
4. Определение активного reverse-proxy (Caddy / Nginx / Traefik / Apache) и точного пути к его конфигу (host vs Docker container).
5. Проверка DNS: указывает ли `VPS_DOMAIN` на IP этого VPS (`getent ahosts <VPS_DOMAIN>` или `dig +short <VPS_DOMAIN>`).
6. Проверка, не установлен ли уже TickLite (`/opt/ticklite`, `/etc/ticklite`, `/var/lib/ticklite`, `ticklite-sync.service`).

**Выведи отчёт Фазы 0 в виде компактной таблицы:**
`Параметр | Значение | Статус (OK / WARN / BLOCK)` + план выбранного порта, каталогов и правки прокси.
**Если есть хоть один `WARN`/`BLOCK` или правка боевого прокси — остановись и спроси подтверждение пользователя.**

---

## ФАЗА 1 — Развёртывание Desktop (если `DEPLOY_DESKTOP=true`)
1. Если `REPO_DIR` ещё не существует: `git clone https://github.com/0xAgentive/TickLite.git <REPO_DIR>`.
2. Собери UI: `npm --prefix <REPO_DIR>/ui ci && npm --prefix <REPO_DIR>/ui run build`.
3. Запусти тесты ядра (быстрая sanity-проверка): `cargo test --manifest-path <REPO_DIR>/Cargo.toml --workspace --no-fail-fast`.
4. Собери release-бинарники: `cargo build --manifest-path <REPO_DIR>/Cargo.toml --release -p ticklite -p ticklite-cli`.
5. Проверь пути `target/release/ticklite.exe` и `target/release/ticklite-cli.exe`, выведи их размер и SHA-256.
6. Запусти `ticklite.exe` в видимом окне (НЕ headless) и проверь через 3–4 с, что процесс жив и в `%LOCALAPPDATA%\app.ticklite.client\logs\ticklite-errors.jsonl` нет новых ошибок.

---

## ФАЗА 2 — Сборка, подпись и установка Android APK (если `DEPLOY_ANDROID=true`)
1. Убедись, что `ui/dist` собран и подключён `aarch64-linux-android` target.
2. Собери APK: `npx --prefix ui tauri android build --apk --target aarch64` (в Windows при сбое Gradle-обёртки после свежего `libticklite_lib.so` выполни `gradlew.bat :app:assembleArm64Release -x :app:rustBuildArm64Release`).
3. Если выходной APK не подписан (`*-unsigned.apk`), создай keystore вне репозитория (например `~/.ticklite-android/ticklite-release.jks`), выполни `zipalign -p -f 4` и `apksigner sign` (v2 + v3), затем `apksigner verify --verbose`.
4. Если по `adb devices -l` подключён телефон:
   - `adb install -r <signed.apk>`
   - `adb shell am force-stop app.ticklite.client && adb logcat -c`
   - `adb shell am start -W -n app.ticklite.client/.MainActivity`
   - Проверь `pidof app.ticklite.client` и `adb logcat -d -s AndroidRuntime:E libc:F DEBUG:F` (`0` FATAL!).
5. Если телефон не подключён — оставь подписанный APK, выведи его путь, размер, SHA-256 и команду `adb install -r`.

---

## ФАЗА 3 — Безопасное развёртывание VPS Sync Server (если `DEPLOY_VPS=true`)
1. Собери `ticklite-sync-server` под Linux x86_64 (статический `musl` через zig/cross либо напрямую на VPS в `/tmp/ticklite-build`, затем удали `/tmp/ticklite-build` чтобы не засорять диск).
2. Создай изолированного системного пользователя `ticklite` (`--shell /usr/sbin/nologin`) и каталоги `/opt/ticklite/bin`, `/var/lib/ticklite/tenants`, `/etc/ticklite` (`0750`).
3. Загрузи бинарник атомарно (`.new` → `chmod 0755` → `mv`).
4. Создай `/etc/ticklite/sync.env` (без перезаписи существующего `TICKLITE_TOKEN_SHA256`, если он уже есть!) с выбранным свободным портом `127.0.0.1:<PORT>`, `TICKLITE_MAX_TENANTS=<N>`, `TICKLITE_MAX_OPEN_DBS=2`, `TICKLITE_BLOB_QUOTA_MB=500`, `TICKLITE_GLOBAL_BLOB_QUOTA_MB=1000`.
5. Установи `deploy/vps/ticklite-sync.service` (жёсткие лимиты памяти `MemoryHigh=48M`, `MemoryMax=96M`, `NoNewPrivileges=true`, `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`). Выполни `systemctl daemon-reload && systemctl enable --now ticklite-sync.service`.
6. Проверь локальный health: `curl -fsS http://127.0.0.1:<PORT>/health`.
7. Сделай **timestamp-бэкап** конфига reverse-proxy, добавь **только новый** блок для `VPS_DOMAIN` (образец в `deploy/vps/Caddyfile.snippet`; для Docker-Caddy используй bridge gateway), провалидируй конфиг (`caddy validate` / `nginx -t`) и выполни **zero-downtime reload** (НЕ restart!). При любой ошибке валидации откати бэкап.
8. Инициализируй мультиаккаунты (`accounts init` + `accounts add --password-stdin`). **Сгенерированные пароли передай пользователю напрямую один раз вне файлов репозитория и напомни сохранить их в менеджер паролей.**
9. **ОБЯЗАТЕЛЬНАЯ ПРОВЕРКА ИММУНИТЕТА СОСЕДНИХ СЕРВИСОВ:**
   - Сравни `ActiveEnterTimestamp` всех юнитов из снимка Фазы 0.2 и `docker ps` (`StartedAt`/uptime) — убедись, что НИ ОДИН соседний сервис не перезапустился и не упал.
   - Проверь публичный HTTPS: `curl -fsS https://<VPS_DOMAIN>/health` -> `200`, `curl -s -o /dev/null -w '%{http_code}' https://<VPS_DOMAIN>/v1/sync/pull` -> строго `401`.
   - Проверь фактическое потребление RAM `ticklite-sync.service` (`MemoryCurrent`).

---

## ФАЗА 4 — Связка Desktop ↔ Android ↔ AI Relay и итоговый отчёт
1. Подскажи пользователю открыть Мастер настройки (`OnboardingWizard`) на Desktop:
   - Войти в VPS-аккаунт → при желании мигрировать данные из TickTick (`docs/MIGRATION_TICKTICK.md`) и нажать **Push Full Snapshot**.
   - Включить **Удалённый AI-релей для мобильного** и проверить статус выбранного CLI/API-провайдера.
   - Показать QR-код для привязки телефона.
2. На Android: отсканировать QR-код, проверить `Pull Full Snapshot`, включить разрешения уведомлений / Exact Alarms / Doze whitelist, нажать **Тест уведомления** и проверить индикатор `PC Online` в AI-ассистенте.
3. Выдай итоговую таблицу верификации (`Компонент | Артефакт / URL | Проверка | Статус | Gap`), явно перечислив всё, что требует ручного действия владельца (сканирование QR, авторизация в CLI, вход в OAuth календаря).
```
