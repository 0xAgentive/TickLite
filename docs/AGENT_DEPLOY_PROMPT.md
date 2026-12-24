**🇬🇧 English** | [🇷🇺 Русский](ru/AGENT_DEPLOY_PROMPT.md) | [← README.md](../README.md)

# Universal Prompt-Spec for Any Local AI Agent (TickLite Deployment)

Copy the entire block below and paste it into any local coding agent with terminal access (Claude Code, Codex, Antigravity, Cursor, Windsurf, Cline, Aider). Fill in only the `USER PARAMETERS` section at the top.

---

```markdown
# TASK: Safe Deployment of the TickLite Stack (Desktop + Android + VPS Sync)

You are a deployment and security engineer. Deploy the **TickLite** repository (Rust + SQLite WAL/FTS5 + Tauri v2 + Svelte 5 + Android Kotlin + Axum Multi-Account Sync Server) across my PC, Android phone, and VPS strictly following the phases below.

## USER PARAMETERS (fill in before sending)
- `REPO_DIR`: `./TickLite` (or where to clone `https://github.com/0xAgentive/TickLite.git`)
- `DEPLOY_DESKTOP`: `true`        # Windows 10/11 x64
- `DEPLOY_ANDROID`: `true`        # true to build/download & install APK via ADB
- `DEPLOY_VPS`: `true`            # false for pure Local-First offline mode
- `VPS_HOST`: `user@your-vps-ip`  # SSH host (only when DEPLOY_VPS=true)
- `VPS_SSH_KEY`: `~/.ssh/id_ed25519`
- `VPS_DOMAIN`: `sync.yourdomain.com`
- `TICKLITE_MAX_TENANTS`: `2`     # 1 to 10 isolated accounts (PC + phone pairs)
- `PREFERRED_PORT`: `3202`        # Loopback port (pick free port if occupied)
- `PROTECTED_SERVICES`: ``        # Optional comma-separated critical systemd units / containers
- `AI_MODE`: `auto`               # `claude_code` | `agy_cli` | `openai_compat` | `ollama` | `off`

---

## HARD SECURITY INVARIANTS (FAIL-CLOSED)
1. **Zero impact on existing VPS workloads:** NEVER restart, reconfigure, delete, or alter any existing services, Docker containers, databases, firewall rules, or unrelated reverse-proxy virtual hosts.
2. **Secrets:** NEVER print passwords, Bearer tokens, `.jks`/`.env` contents, or full `ticklite://pair?...` URIs into logs, reports, or Git. Pass passwords strictly via `stdin` (`--password-stdin`).
3. **Never commit artifacts:** keep `*.db`, `*.apk`, `*.jks`, `*.env`, `tenants.json`, keys, and machine-local paths out of Git.
4. **Stop gate before VPS mutations:** before changing anything on the VPS, run **Phase 0 (Read-Only Preflight)**, show the summary table, and **wait for my explicit confirmation** if any conflict, low RAM (< 80 MB free) / disk (< 500 MB), or non-standard proxy setup is detected.
5. **Rollback:** create a timestamped backup before editing any reverse-proxy config (Caddy / Nginx / Traefik). If `caddy validate` / `nginx -t` / `/health` fails, roll back immediately from the backup.

---

## PHASE 0 — Mandatory Read-Only Preflight (VPS + Local Machine)

### 0.1 Local Machine Check (do not install anything before reporting)
Run and display versions/presence in a table:
- `git --version`, `rustc --version`, `cargo --version`, `node --version`, `npm --version`
- When `DEPLOY_ANDROID=true`: `java -version`, `echo $JAVA_HOME`, `echo $ANDROID_HOME`, `echo $NDK_HOME`, `rustup target list --installed | grep aarch64-linux-android`, `adb devices -l`
- Optional CLI AI agents for PC Relay: `claude --version`, `agy --version`

### 0.2 VPS Read-Only Preflight (STRICTLY read-only when `DEPLOY_VPS=true`)
Connect via SSH and run read-only diagnostics only:
1. Resources: `uname -a`, `awk '/MemTotal|MemAvailable/ {print}' /proc/meminfo`, `df -Pm /var/lib /opt /etc`.
2. Listening ports: `ss -tulpn` — check if `PREFERRED_PORT` is free (if taken, select the first free loopback port in `3202..3299`).
3. Existing services & containers (**baseline snapshot for immunity check!**):
   - `systemctl list-units --type=service --state=running --no-pager`
   - If Docker is present: `docker ps --format '{{.Names}}|{{.Image}}|{{.Status}}|{{.Ports}}'`
   - Record `ActiveEnterTimestamp` for all critical units (proxy, VPN, websites, DBs, `PROTECTED_SERVICES`).
4. Identify the active reverse proxy (Caddy / Nginx / Traefik / Apache) and exact config path (host vs Docker container).
5. DNS check: verify `VPS_DOMAIN` resolves to this VPS IP (`getent ahosts <VPS_DOMAIN>` or `dig +short <VPS_DOMAIN>`).
6. Check for existing TickLite installation (`/opt/ticklite`, `/etc/ticklite`, `/var/lib/ticklite`, `ticklite-sync.service`).

**Present the Phase 0 report as a compact table:**
`Check | Value | Status (OK / WARN / BLOCK)` + chosen port, paths, and proxy edit plan.
**If any `WARN`/`BLOCK` appears or a production proxy will be edited — stop and ask for confirmation.**

---

## PHASE 1 — Desktop Deployment (`DEPLOY_DESKTOP=true`)
1. Clone if missing: `git clone https://github.com/0xAgentive/TickLite.git <REPO_DIR>`.
2. Build UI: `npm --prefix <REPO_DIR>/ui ci && npm --prefix <REPO_DIR>/ui run build`.
3. Run core sanity tests: `cargo test --manifest-path <REPO_DIR>/Cargo.toml --workspace --no-fail-fast`.
4. Build release binaries (or download verified `v0.4.0` assets from GitHub Releases):
   `cargo build --manifest-path <REPO_DIR>/Cargo.toml --release -p ticklite -p ticklite-cli`
5. Verify `target/release/ticklite.exe` and `target/release/ticklite-cli.exe` size & SHA-256.
6. Launch `ticklite.exe` visibly (NOT headless) and confirm after 3–4 s that the process stays alive and `%LOCALAPPDATA%\app.ticklite.client\logs\ticklite-errors.jsonl` has no new errors.

---

## PHASE 2 — Android APK (`DEPLOY_ANDROID=true`)
1. Verify `ui/dist` is built and Rust target `aarch64-linux-android` is installed (or download signed `TickLite-0.4.0-android-arm64.apk` from Releases and verify `SHA256SUMS.txt`).
2. Build from source: `npx --prefix ui tauri android build --apk --target aarch64` (on Windows, if Gradle wrapper fails after generating a fresh `libticklite_lib.so`, run `gradlew.bat :app:assembleArm64Release -x :app:rustBuildArm64Release`).
3. If the APK is unsigned (`*-unsigned.apk`), create a keystore outside the repo (e.g. `~/.ticklite-android/ticklite-release.jks`), run `zipalign -p -f 4` and `apksigner sign` (v2 + v3), then `apksigner verify --verbose`.
4. If a device appears in `adb devices -l`:
   - `adb install -r <signed.apk>`
   - `adb shell am force-stop app.ticklite.client && adb logcat -c`
   - `adb shell am start -W -n app.ticklite.client/.MainActivity`
   - Check `pidof app.ticklite.client` and `adb logcat -d -s AndroidRuntime:E libc:F DEBUG:F` (`0` FATAL errors!).
5. Otherwise keep the signed APK, report path/size/SHA-256, and print the `adb install -r` command.

---

## PHASE 3 — Safe VPS Sync Server Deployment (`DEPLOY_VPS=true`)
1. Obtain `ticklite-sync-server` (from Releases `TickLite-0.4.0-linux-x86_64-vps-sync.tar.gz`, cross-compiled static `musl`, or built on VPS in `/tmp/ticklite-build` then deleted).
2. Create isolated system user `ticklite` (`--shell /usr/sbin/nologin`) and directories `/opt/ticklite/bin`, `/var/lib/ticklite/tenants`, `/etc/ticklite` (`0750`).
3. Install binary atomically (`.new` → `chmod 0755` → `mv`).
4. Write `/etc/ticklite/sync.env` (preserving any existing `TICKLITE_TOKEN_SHA256`!) with loopback bind `127.0.0.1:<PORT>`, `TICKLITE_MAX_TENANTS=<N>`, `TICKLITE_MAX_OPEN_DBS=2`, `TICKLITE_BLOB_QUOTA_MB=500`, `TICKLITE_GLOBAL_BLOB_QUOTA_MB=1000`.
5. Install `deploy/vps/ticklite-sync.service` (`MemoryHigh=48M`, `MemoryMax=96M`, `NoNewPrivileges=true`, `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`). Run `systemctl daemon-reload && systemctl enable --now ticklite-sync.service`.
6. Verify local health: `curl -fsS http://127.0.0.1:<PORT>/health`.
7. Create a **timestamped backup** of the reverse-proxy config, append **only a new block** for `VPS_DOMAIN` (see `deploy/vps/Caddyfile.snippet`; use the bridge gateway IP for Docker-based Caddy), validate (`caddy validate` / `nginx -t`), and run a **zero-downtime reload** (NOT restart!). Roll back on any error.
8. Initialize accounts (`accounts init` + `accounts add --password-stdin`). **Deliver generated passwords to the user once outside the repo and remind them to store them in a password manager.**
9. **MANDATORY NEIGHBOR-SERVICE IMMUNITY CHECK:**
   - Compare `ActiveEnterTimestamp` of all units from Phase 0.2 and Docker `StartedAt`/uptime — confirm ZERO unrelated services restarted or stopped.
   - Verify public HTTPS: `curl -fsS https://<VPS_DOMAIN>/health` -> `200`, `curl -s -o /dev/null -w '%{http_code}' https://<VPS_DOMAIN>/v1/sync/pull` -> strictly `401`.
   - Report actual `ticklite-sync.service` RAM usage (`MemoryCurrent`).

---

## PHASE 4 — Desktop ↔ Android ↔ AI Relay Pairing & Final Report
1. Guide the user through Desktop `OnboardingWizard`:
   - Sign in to the VPS account → optionally migrate TickTick data (`docs/MIGRATION_TICKTICK.md`) and click **Push Full Snapshot**.
   - Keep **Remote AI relay for mobile** enabled and verify the chosen CLI/API provider status.
   - Display the phone pairing QR code.
2. On Android: scan the QR code, verify `Pull Full Snapshot`, grant Notifications / Exact Alarms / Doze exemption, tap **Test notification**, and verify `PC Online` inside the AI Assistant panel.
3. Output a final verification table (`Component | Artifact / URL | Check | Status | Gap`), clearly listing manual owner steps (QR scan, CLI login, OAuth calendar consent).
```
