**🇬🇧 English** | [🇷🇺 Русский](ru/QUICKSTART.md) | [← README.md](../README.md)

# TickLite — Quick Start & System Requirements (Desktop + Android + VPS Sync)

Step-by-step guide for deploying **TickLite** from scratch (using prebuilt [latest GitHub Release](https://github.com/0xAgentive/TickLite/releases/latest) binaries or building from source).  
If you want a local AI coding agent (Claude Code, Codex, Antigravity, Cursor, Windsurf, Aider) to deploy everything for you safely, use the ready-to-paste prompt in [AGENT_DEPLOY_PROMPT.md](AGENT_DEPLOY_PROMPT.md).

---

## 1. System Requirements

| Component | Minimum | Recommended |
|---|---|---|
| **Desktop PC** | Windows 10/11 (x64), 2 GB free RAM (app background footprint: ~40 MB) | Windows 11 x64 + WebView2 Runtime |
| **Android** | Android 9.0 (API 28+), `arm64-v8a` | Android 12–15 (themed icons, exact alarms) |
| **VPS Sync (optional)** | Linux `x86_64`, 512 MB RAM, 1 GB disk (service capped at `48M/96M`), any TLS reverse proxy | Ubuntu 22.04/24.04 LTS + Caddy / Nginx |

### Build Toolchain (only needed when compiling from source)
- **Git**
- **Rust** (`rustup`, stable toolchain `>= 1.82`)
- **Node.js** (`>= 20 LTS`) and `npm`
- **Desktop (Windows):** Visual Studio Build Tools (C++ workload) + Microsoft Edge WebView2 (preinstalled on Windows 11)
- **Android APK:** JDK 17+, Android SDK (`build-tools;36.0.0`, `platforms;android-36`), Android NDK `27.x`, Rust target `rustup target add aarch64-linux-android`
- **VPS Sync Server:** target `x86_64-unknown-linux-musl` (or native build on the Linux VPS with Rust)

---

## 2. Step 1 — Desktop (Windows)

### Option A — Prebuilt Binary (Fastest)
Download `TickLite-0.5.0-windows-x64-setup.exe` (or `TickLite-0.5.0-windows-x64-portable.zip` containing `ticklite.exe` + `ticklite-cli.exe`) from [**Latest Release**](https://github.com/0xAgentive/TickLite/releases/latest) and verify its SHA-256 against `SHA256SUMS.txt`.

### Option B — Build from Source
```powershell
git clone https://github.com/0xAgentive/TickLite.git
cd TickLite

# 1. Build the Svelte 5 frontend
npm --prefix ui ci
npm --prefix ui run build

# 2. Build the Desktop app and CLI (MCP stdio + migration utilities)
cargo build --release -p ticklite -p ticklite-cli
```

Outputs:
- `target\release\ticklite.exe` — desktop application (~25 MB)
- `target\release\ticklite-cli.exe` — CLI utility and local MCP `stdio` server

> **Local database location:** `%LOCALAPPDATA%\app.ticklite.client\ticklite.db` (Windows), `~/.local/share/app.ticklite.client/ticklite.db` (Linux).

Launch `ticklite.exe` — on first run, the 5-step **Onboarding Wizard** guides you through language, theme, sync, TickTick migration, and AI setup.

---

## 3. Step 2 — Android APK (`arm64-v8a`)

### Option A — Prebuilt Signed APK
Download `TickLite-0.5.0-android-arm64.apk` from [**Latest Release**](https://github.com/0xAgentive/TickLite/releases/latest), verify its checksum in `SHA256SUMS.txt`, and install either directly on-device or via ADB:
```powershell
adb install -r TickLite-0.5.0-android-arm64.apk
```

### Option B — Build & Sign from Source
```powershell
# Add the Android Rust target
rustup target add aarch64-linux-android

# Ensure JAVA_HOME, ANDROID_HOME, and NDK_HOME are set
npm --prefix ui run build

# Generate local Tauri/Gradle glue and build arm64 APK
npx --prefix ui tauri android build --apk --target aarch64
```

> **Note:** generated local files (`src-tauri/gen/android/tauri.settings.gradle` and `jniLibs/`) are intentionally ignored in Git because they contain machine-specific paths. `tauri android build` regenerates them automatically.

If you receive an `*-unsigned.apk`:
```powershell
# 1. Create your own keystore once (keep it secret, never commit it!)
keytool -genkeypair -v -keystore ticklite-release.jks `
  -alias ticklite -keyalg RSA -keysize 2048 -validity 10000 `
  -dname "CN=TickLite,O=Personal,C=US"

# 2. Align and sign (v2 + v3 schemes)
$bt = "$env:ANDROID_HOME\build-tools\36.0.0"
& "$bt\zipalign.exe" -p -f 4 app-arm64-release-unsigned.apk ticklite-aligned.apk
& "$bt\apksigner.bat" sign --ks ticklite-release.jks --ks-key-alias ticklite `
  --out ticklite-arm64.apk ticklite-aligned.apk
& "$bt\apksigner.bat" verify --verbose ticklite-arm64.apk

# 3. Install over USB debugging
adb install -r ticklite-arm64.apk
```

---

## 4. Step 3 — Optional Self-Hosted VPS Sync Server (Multi-Account)

TickLite runs **100% offline (Local-First)**. A self-hosted VPS server is only needed for:
- real-time delta sync between PC and phone (and up to `1..10` isolated user pairs),
- triggering your local PC CLI AI agent from your phone (**PC Relay**),
- cloud statistics reports, attachments, and public Markdown share links.

### 4.1 Obtain or Build the Server Binary
Either extract `TickLite-0.5.0-linux-x86_64-vps-sync.tar.gz` from [**Latest Release**](https://github.com/0xAgentive/TickLite/releases/latest) or build directly on the Linux VPS:
```bash
cargo build --release -p ticklite-sync-server
```

### 4.2 Preflight Check (Free Port & Disk)
```bash
free -h && df -h /var/lib
ss -tulpn | grep -E ':3202\b' || echo "Port 3202 is free"
```

### 4.3 Install the `systemd` Service
```bash
sudo useradd --system --home /var/lib/ticklite --shell /usr/sbin/nologin ticklite || true
sudo mkdir -p /opt/ticklite/bin /var/lib/ticklite/tenants /etc/ticklite
sudo cp ticklite-sync-server /opt/ticklite/bin/ticklite-sync-server
sudo chmod 0755 /opt/ticklite/bin/ticklite-sync-server
sudo chown -R ticklite:ticklite /var/lib/ticklite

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

### 4.4 Enable HTTPS with Caddy
See [deploy/vps/Caddyfile.snippet](../deploy/vps/Caddyfile.snippet). Always validate (`caddy validate --config /etc/caddy/Caddyfile`) before reloading Caddy!

### 4.5 Create Your First Account (Supports 1–10 Pairs)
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

> **Windows PowerShell automation:** use `deploy/vps/provision_ticklite_vps.ps1` (`-Action preflight`, `deploy`, `add-account`, `list-accounts`) with `-VpsHost`, `-SshKey`, `-Endpoint`, and `-BinaryPath` (or env vars `TICKLITE_VPS_HOST`, `TICKLITE_VPS_SSH_KEY`, `TICKLITE_VPS_URL`).

---

## 5. Step 4 — First Sign-In & PC ↔ Phone Pairing

1. **Desktop:**
   - Choose your language (`English` / `Русский`) and theme (`Obsidian Neon` / `Plum`) in the Onboarding Wizard.
   - Sign in to your VPS account (`URL`, `username`, `password`) or skip for pure Local-First mode.
   - Optionally import your existing TickTick data — see [MIGRATION_TICKTICK.md](MIGRATION_TICKTICK.md).
   - On the **AI** step, pick a provider (`Claude Code CLI`, `agy CLI`, `Custom CLI`, `OpenAI-compat`, `Anthropic`, `Gemini`, `Ollama`) and keep **Remote AI relay for mobile** enabled.
2. **Android:**
   - Choose your language and theme.
   - Scan the **QR code** from Desktop (`Settings → Integrations & Import`) or paste the `ticklite://pair?...` URI (or sign in with username & password).
   - On the **Notifications & Comfort** step, grant notifications, Exact Alarms, Doze battery exemption, and optionally overlay permission for `QuickBall`.
3. **Done:** add a task on your phone — it syncs to your PC within seconds, and you can trigger your desktop CLI agent straight from your mobile AI panel!

---

## 6. Verification Checklist

- Desktop: open `Settings → About & Diagnostics` and verify `ticklite-errors.jsonl` has no errors.
- Sync Server: `curl -fsS https://sync.yourdomain.com/health` returns `200`, and unauthenticated `GET /v1/sync/pull` returns `401`.
- Android: tap **Test notification** in `Settings → Notifications` and verify action buttons (`Complete` / `Snooze`).
