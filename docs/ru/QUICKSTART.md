[🇬🇧 English](../QUICKSTART.md) | **🇷🇺 Русский** | [← README.ru.md](../../README.ru.md)

# TickLite — Быстрый старт и требования (Desktop + Android + VPS Sync)

Пошаговая инструкция для самостоятельного развёртывания **TickLite** с нуля.  
Если хотите поручить всю установку локальному ИИ-агенту (Claude Code, Codex, Antigravity, Cursor, Windsurf, Aider), используйте готовый документ-промпт [AGENT_DEPLOY_PROMPT.md](AGENT_DEPLOY_PROMPT.md).

---

## 1. Системные требования

| Компонент | Минимум | Рекомендуемо |
|---|---|---|
| **Desktop ПК** | Windows 10/11 (x64), 2 ГБ свободной RAM (само приложение: ~40 МБ) | Windows 11 x64 + WebView2 Runtime |
| **Android** | Android 9.0 (API 28+), arm64-v8a | Android 12–15 (поддержка тематических иконок, точных будильников) |
| **VPS Sync (опционально)** | Linux x86_64, 512 МБ RAM, 1 ГБ диска (сервер ограничен `48M/96M`), любой обратный прокси с TLS | Ubuntu 22.04/24.04 LTS + Caddy / Nginx |

### Инструменты для сборки из исходников
- **Git**
- **Rust** (`rustup`, stable toolchain `>= 1.82`)
- **Node.js** (`>= 20 LTS`) и `npm`
- **Для Desktop (Windows):** Visual Studio Build Tools (C++ workload) + Microsoft Edge WebView2 (встроен в Windows 11)
- **Для Android APK:** JDK 17+, Android SDK (`build-tools;36.0.0`, `platforms;android-36`), Android NDK `27.x`, цель Rust `rustup target add aarch64-linux-android`
- **Для VPS Sync Server:** цель `x86_64-unknown-linux-musl` (или сборка прямо на Linux VPS с Rust)

---

## 2. Шаг 1 — Клонирование и сборка Desktop (Windows)

```powershell
git clone https://github.com/0xAgentive/TickLite.git
cd TickLite

# 1. Сборка интерфейса Svelte 5
npm --prefix ui ci
npm --prefix ui run build

# 2. Сборка Desktop-приложения и CLI (для MCP stdio и миграции)
cargo build --release -p ticklite -p ticklite-cli
```

Готовые бинарники:
- `target\release\ticklite.exe` — настольное приложение (~25 МБ)
- `target\release\ticklite-cli.exe` — CLI-утилита и локальный MCP `stdio`-сервер

> **Где хранится локальная БД:** `%LOCALAPPDATA%\app.ticklite.client\ticklite.db` (Windows), `~/.local/share/app.ticklite.client/ticklite.db` (Linux).

Запустите `target\release\ticklite.exe` — при первом запуске откроется 5-шаговый **Мастер настройки (`OnboardingWizard`)**.

---

## 3. Шаг 2 — Сборка, подпись и установка Android APK

```powershell
# Добавить цель Android для Rust
rustup target add aarch64-linux-android

# Проверить, что заданы JAVA_HOME, ANDROID_HOME и NDK_HOME
# Собрать интерфейс (если ещё не собран)
npm --prefix ui run build

# Сгенерировать локальные Tauri/Gradle файлы и собрать arm64 APK
npx --prefix ui tauri android build --apk --target aarch64
```

> **Примечание:** сгенерированные локальные файлы `src-tauri/gen/android/tauri.settings.gradle` и `jniLibs/` намеренно не хранятся в Git, так как содержат пути вашей машины — они создаются автоматически командой `tauri android build`.

### Подпись release APK (если получен `*-unsigned.apk`)

```powershell
# 1. Однократно создать собственный keystore (храните его в секрете, НЕ коммитьте!)
keytool -genkeypair -v -keystore ticklite-release.jks `
  -alias ticklite -keyalg RSA -keysize 2048 -validity 10000 `
  -dname "CN=TickLite,O=Personal,C=US"

# 2. Выровнять и подписать APK (схемы v2 + v3)
$bt = "$env:ANDROID_HOME\build-tools\36.0.0"
& "$bt\zipalign.exe" -p -f 4 app-arm64-release-unsigned.apk ticklite-aligned.apk
& "$bt\apksigner.bat" sign --ks ticklite-release.jks --ks-key-alias ticklite `
  --out ticklite-arm64.apk ticklite-aligned.apk
& "$bt\apksigner.bat" verify --verbose ticklite-arm64.apk

# 3. Установить на телефон по USB (отладка по USB должна быть включена)
adb install -r ticklite-arm64.apk
```

---

## 4. Шаг 3 — Опциональный собственный VPS Sync Server (Multi-Account)

TickLite полностью работает **100% офлайн (Local-First)**. Собственный сервер нужен только для:
- синхронизации между ПК и телефоном (и нескольких изолированных пар пользователей `1..10`),
- удалённого запуска локального PC CLI AI-агента с телефона (**PC Relay**),
- облачных отчётов статистики, вложений и публичных share-ссылок.

### 4.1 Сборка бинарника сервера
На самом Linux VPS (или кросс-компиляцией под `x86_64-unknown-linux-musl`):
```bash
cargo build --release -p ticklite-sync-server
```

### 4.2 Проверка свободного порта и ресурсов (Preflight)
```bash
free -h && df -h /var/lib
ss -tulpn | grep -E ':3202\b' || echo "Port 3202 is free"
```

### 4.3 Установка сервиса systemd
```bash
sudo useradd --system --home /var/lib/ticklite --shell /usr/sbin/nologin ticklite || true
sudo mkdir -p /opt/ticklite/bin /var/lib/ticklite/tenants /etc/ticklite
sudo cp target/release/ticklite-sync-server /opt/ticklite/bin/ticklite-sync-server
sudo chmod 0755 /opt/ticklite/bin/ticklite-sync-server
sudo chown -R ticklite:ticklite /var/lib/ticklite

# Создать /etc/ticklite/sync.env (подберите свои значения)
sudo tee /etc/ticklite/sync.env >/dev/null <<'EOF'
TICKLITE_BIND=127.0.0.1:3202
TICKLITE_DB_PATH=/var/lib/ticklite/sync.db
TICKLITE_BLOB_DIR=/var/lib/ticklite/blobs
TICKLITE_TENANTS_ROOT=/var/lib/ticklite/tenants
TICKLITE_TENANTS_FILE=/etc/ticklite/tenants.json
TICKLITE_MAX_TENANTS=2
TICKLITE_MAX_OPEN_DBS=2
TICKLITE_BLOB_QUOTA_MB=500
TICKLITE_GLOBAL_BLOB_QUOTA_MB=1000
EOF

sudo cp deploy/vps/ticklite-sync.service /etc/systemd/system/ticklite-sync.service
sudo systemctl daemon-reload
sudo systemctl enable --now ticklite-sync.service
curl -fsS http://127.0.0.1:3202/health
```

### 4.4 Подключение HTTPS через Caddy
См. шаблон [deploy/vps/Caddyfile.snippet](../../deploy/vps/Caddyfile.snippet). После добавления блока обязательно выполните валидацию (`caddy validate --config /etc/caddy/Caddyfile`) перед reload!

### 4.5 Создание первого аккаунта (или 2–10 аккаунтов)
```bash
sudo /opt/ticklite/bin/ticklite-sync-server accounts init \
  --config /etc/ticklite/tenants.json --max-tenants 2 --global-quota-mb 1000

sudo /opt/ticklite/bin/ticklite-sync-server accounts add \
  --config /etc/ticklite/tenants.json --id owner --username owner --label "My PC + Phone" \
  --quota-mb 500 --max-tenants 2 --global-quota-mb 1000 --password-stdin

sudo chown root:ticklite /etc/ticklite/tenants.json
sudo chmod 0640 /etc/ticklite/tenants.json
sudo systemctl restart ticklite-sync.service
```

> **Windows PowerShell автоматизация:** можно использовать готовый безопасный скрипт `deploy/vps/provision_ticklite_vps.ps1` (`-Action preflight`, `deploy`, `add-account`, `list-accounts`), передав `-VpsHost`, `-SshKey`, `-Endpoint` и `-BinaryPath` (или переменные окружения `TICKLITE_VPS_HOST`, `TICKLITE_VPS_SSH_KEY`, `TICKLITE_VPS_URL`).

---

## 5. Шаг 4 — Первый вход и связка ПК ↔ Телефон

1. **На Desktop:**
   - В Мастере настройки выберите язык (`Русский` / `English`) и тему (`Obsidian Neon` / `Plum`).
   - Войдите в свой VPS-аккаунт (`URL`, `username`, `password`) или пропустите шаг для чистого Local-First режима.
   - При необходимости импортируйте данные из TickTick — подробности в [MIGRATION_TICKTICK.md](MIGRATION_TICKTICK.md).
   - На шаге **AI** выберите провайдер (`Claude Code CLI`, `agy CLI`, `Custom CLI`, `OpenAI-compat`, `Anthropic`, `Gemini`, `Ollama`) и оставьте включённым **Удалённый AI-релей для мобильного**.
2. **На Android:**
   - Выберите язык и тему.
   - На шаге подключения отсканируйте **QR-код** из Desktop (`Настройки → Интеграции и импорт`) или вставьте `ticklite://pair?...` URI (либо войдите по логину и паролю).
   - На шаге **Уведомления и комфорт** выдайте разрешения: уведомления, точные будильники (`Exact Alarms`), исключение из оптимизации батареи (Doze whitelist) и, при желании, наложение поверх окон для плавающего шара `QuickBall`.
3. **Готово:** создайте задачу на телефоне — она появится на ПК за секунду, а из панели ИИ на телефоне можно запускать CLI-агента прямо на вашем ПК!

---

## 6. Проверка работоспособности

- Desktop: проверьте `Настройки → О приложении и диагностика` (`ticklite-errors.jsonl` пуст).
- Sync Server: `curl -fsS https://sync.yourdomain.com/health` возвращает `200`, а `GET /v1/sync/pull` без токена возвращает `401`.
- Android: кнопка **Тест уведомления** в `Настройки → Уведомления` показывает уведомление с действиями «Выполнить» / «Отложить».
