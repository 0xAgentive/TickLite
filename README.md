<div align="center">

<img src="src-tauri/icons/128x128.png" alt="TickLite Logo" width="96" height="96" />

# TickLite

### *Local-first task, notes, Pomodoro, habits & analytics manager with a safe Proposal-First AI agent, phone-to-PC CLI relay, multi-account VPS sync, and native Android app.*

[![Release](https://img.shields.io/badge/release-v0.2.1-7c3aed.svg?style=flat-square)](https://github.com/0xAgentive/TickLite/releases/latest)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Android%20%7C%20Linux%20VPS-0ea5e9.svg?style=flat-square)](#-download-ready-to-use-apps-v010)
[![Stack](https://img.shields.io/badge/stack-Rust%20%7C%20Tauri%20v2%20%7C%20Svelte%205%20%7C%20Kotlin-f97316.svg?style=flat-square)](#-repository-structure)
[![AI Safety](https://img.shields.io/badge/AI%20safety-Proposal--First%20%7C%20Core%20Delete%20Ban-10b981.svg?style=flat-square)](#1-safe-built-in-ai-agent-proposal-first-diff--1-click-undo)
[![CI](https://img.shields.io/github/actions/workflow/status/0xAgentive/TickLite/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/0xAgentive/TickLite/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](LICENSE)

<p align="center">
  <b><a href="README.md">🇬🇧 English</a></b> •
  <b><a href="README.ru.md">🇷🇺 Русский</a></b> •
  <b><a href="https://github.com/0xAgentive/TickLite/releases/latest">⬇️ Releases v0.2.1</a></b> •
  <b><a href="docs/AGENT_DEPLOY_PROMPT.md">🤖 1-Prompt Agent Deploy</a></b> •
  <b><a href="docs/QUICKSTART.md">🛠️ Quickstart</a></b> •
  <b><a href="docs/MIGRATION_TICKTICK.md">📦 TickTick Migration</a></b> •
  <b><a href="docs/TECHNICAL_PASSPORT.md">📐 Technical Passport</a></b>
</p>

---

</div>

## ⬇️ Download Ready-to-Use Apps (`v0.2.1`)

Prebuilt binaries are published on the [**GitHub Releases**](https://github.com/0xAgentive/TickLite/releases/latest) page (verify integrity with `SHA256SUMS.txt`):

| Platform | Artifact | Contents & Notes |
|---|---|---|
| **Windows x64 (Installer)** | `TickLite-0.2.1-windows-x64-setup.exe` | NSIS desktop installer (WebView2, tray, global hotkeys, Window Groups) |
| **Windows x64 (Portable)** | `TickLite-0.2.1-windows-x64-portable.zip` | `ticklite.exe` + `ticklite-cli.exe` (MCP `stdio` & migration CLI) + `LICENSE` |
| **Android (ARM64)** | `TickLite-0.2.1-android-arm64.apk` | Signed v2+v3 APK (`app.ticklite.client`, Android 9+, native widgets & alarms) |
| **Linux x86_64 (VPS Sync)** | `TickLite-0.2.1-linux-x86_64-vps-sync.tar.gz` | Static `musl` `ticklite-sync-server` + `systemd` unit + `Caddyfile.snippet` + provisioner |
| **Checksums** | `SHA256SUMS.txt` | SHA-256 verification hashes for every release asset |

> **100% Local-First:** the Desktop and Android apps work completely offline out of the box. The VPS Sync Server is optional and only needed for multi-device sync, isolated multi-account pairs (`1..10`), and phone-to-PC AI CLI relay.

---

## 🗺️ System Architecture

```mermaid
flowchart TD
    subgraph Desktop["Windows Desktop (Tauri v2 + Svelte 5)"]
        UI_D["UI (main / popout / dock / toast / pomo-mini)"]
        CORE_D["ticklite-core + runtime_engine"]
        DB_D[("SQLite WAL + FTS5\n(30 tables)")]
        AI_D["ai_runner (CLI / API)\n+ Remote AI Worker"]
        MCP_D["MCP HTTP Server\n127.0.0.1:38451/mcp"]
        UI_D <--> CORE_D
        CORE_D <--> DB_D
        CORE_D <--> AI_D
        CORE_D <--> MCP_D
    end

    subgraph VPS["VPS Sync Server (Multi-Account v5)"]
        CADDY["Caddy / Nginx TLS"]
        SRV["ticklite-sync-server\nAxum • 48M / 96M RAM"]
        TDB[("Isolated Tenant DBs\nLRU pool • 1..10 pairs")]
        CADDY --> SRV
        SRV <--> TDB
    end

    subgraph Android["Android (Kotlin Native + Tauri v2)"]
        UI_A["Mobile UI (Svelte 5)"]
        CORE_A["ticklite-core (.so)"]
        KT["14 Kotlin Classes\nAlarms • Widgets • QuickBall"]
        UI_A <--> CORE_A
        KT <--> CORE_A
    end

    subgraph Tools["External Tools & Providers"]
        CLI["ticklite-cli (20 cmds • mcp-stdio)"]
        LLM["Claude Code / agy / Custom CLI\nOpenAI / Anthropic / Gemini / Ollama"]
        EXT["Obsidian • Google/Outlook/ICS • Telegram"]
    end

    CORE_D <-->|"HTTPS Delta + Snapshot\n+ Blobs + /v1/ai/*"| CADDY
    CORE_A <-->|"HTTPS Delta + Snapshot\n+ Blobs + /v1/ai/*"| CADDY
    AI_D <--> LLM
    CLI <--> DB_D
    CORE_D <--> EXT
```

---

## 🖼️ Interface Preview (Anonymized Demo Data)

### Desktop (Windows · `Obsidian Neon` & `Plum`)

| Tasks, Checklists, Subtasks & Markdown | Built-in AI Agent (Proposal-First Diff + AI Shield) |
| :---: | :---: |
| ![Desktop Tasks and Detail Pane](docs/screenshots/desktop-tasks-detail.png) | ![Desktop AI Agent Proposal Diff](docs/screenshots/desktop-ai-agent.png) |

| Focus / Pomodoro + Pink Noise + SMTC Media | Statistics, Trends & Activity Heatmap |
| :---: | :---: |
| ![Desktop Pomodoro and Media Control](docs/screenshots/desktop-pomodoro.png) | ![Desktop Statistics Dashboard](docs/screenshots/desktop-statistics.png) |

| Onboarding Wizard v3 (Desktop, 5 Steps + QR Pairing) |
| :---: |
| ![Desktop Onboarding Wizard](docs/screenshots/desktop-onboarding.png) |

### Android (Kotlin Native + Tauri v2)

| Today (OLED) | Quick-Add (Date + Repeat) | AI PC Relay | Pomodoro | Settings Overview |
| :---: | :---: | :---: | :---: | :---: |
| ![Mobile Today](docs/screenshots/mobile-today.png) | ![Mobile Quick Add](docs/screenshots/mobile-quick-add.png) | ![Mobile AI Relay](docs/screenshots/mobile-ai-relay.png) | ![Mobile Pomodoro](docs/screenshots/mobile-pomodoro.png) | ![Mobile Settings Overview](docs/screenshots/mobile-settings.png) |

---

## ✨ Key Capabilities

### 1. Safe Built-in AI Agent (Proposal-First Diff + 1-Click Undo)
- **7 providers:** `agy CLI`, `Claude Code CLI`, `Custom CLI`, `OpenAI / OpenAI-compatible HTTP API` (incl. DeepSeek), `Anthropic Messages API`, `Google Gemini API`, and local/remote `Ollama`.
- **25 allow-listed operations (`AiChangeSet`):** create/update tasks and subtasks, move, priorities, scheduling, batch reschedule, checklists, tags, lists, sections, habits & check-ins, focus settings, filters, and templates.
- **Fail-safe data protection:**
  - **Core Delete Ban:** hard-blocks 11 destructive operations (`delete`, `trash`, `purge`, `wipe`, `bulk_delete`, `delete_list/tag/section/habit`, etc.).
  - **`ai_protected` Shield:** protected lists, tags, and tasks are excluded from model context and cannot be mutated.
  - **Atomic Undo (`Undo Agent Run`):** captures pre-change snapshots in `agent_run_snapshots`; roll back any run in one click without clobbering newer manual edits.
- **Screen-aware context:** automatically tailors context for `task`, `overdue`, `list`, `tag`, `calendar`, `pomodoro`, `habits`, and `statistics`.
- **Live control:** client `runId`, progress streaming, and process cancellation (`ai_cancel_run`).

### 2. Remote PC CLI Relay (Android → Desktop via Your VPS)
- Trigger your desktop's local CLI subscriptions (`Claude Code`, `agy`, `Custom CLI`) **directly from your phone**.
- Your phone queues a job on `/v1/ai/jobs` on your VPS; your running Desktop client claims it (`/v1/ai/jobs/claim`), executes it locally, and returns a structured `Proposal-First Diff` with live progress.
- When the PC is offline, seamlessly fall back to any HTTP API provider (24/7).

### 3. Multi-Account VPS Sync Server (`Multi-Account v5`)
- **Up to 10 isolated accounts (PC + phone pairs)** on a single low-cost VPS (`TICKLITE_MAX_TENANTS=1..10`, default `2`).
- Strict per-tenant isolation for SQLite databases, `blobs/`, snapshots, statistics reports, public share links, and AI Relay queues (`401`/`404` across tenants).
- **Tiny memory footprint:** LRU SQLite pool (`max_open_dbs=2`, 5-minute idle eviction) inside hard `systemd` limits **`MemoryHigh=48M` / `MemoryMax=96M`**.
- **HLC delta sync + Full Snapshot gzip + blob quotas** (per-tenant and global).

### 4. Native MCP Server (`stdio` + `Streamable HTTP`)
- Connect external AI tools (**Antigravity**, **Claude Desktop**, **Cursor**) directly to your local SQLite WAL database while TickLite is running.
- **17 tools** (11 read-only + 6 write when explicitly enabled via `--allow-write`) and **7 resources** (`ticklite://overview`, `today`, `inbox`, `lists`, `tags`, `habits`, `focus`).
- Local HTTP transport at `http://127.0.0.1:38451/mcp` with optional Bearer authentication.

### 5. Desktop Power Features (Windows)
- **Low RAM footprint:** ~40 MB in background; closing the window destroys WebView2 while reminders, Pomodoro, Obsidian auto-sync, and Remote AI Worker keep running in the tray.
- **Window Groups + floating Mini-Dock:** group TickLite and third-party windows under global hotkeys with an expandable right-click menu.
- **Global hotkeys:** `Ctrl+Alt+O` (open), `Ctrl+Alt+A` (quick add), `Ctrl+Alt+P` (Pomodoro start/pause), `Ctrl+Alt+L` (App Lock PIN), `F12` (Popout).
- **System media (SMTC) & Pink Noise:** built-in pink noise generator + Windows media player controls with auto-pause during focus.
- **Integrations:** two-way **Obsidian Vault** sync, **Google Calendar** (read-only & two-way), **Outlook Calendar**, **ICS feeds**, **Telegram bot** notifications, clickable Windows paths with spaces and Unicode.

### 6. Native Android Layer (14 Kotlin Classes)
- **Non-blocking main thread:** `NativeDbExecutor.kt` offloads SQLite access to a dedicated background executor (`mmap_size=0`, `query_only=ON`, transactional writes).
- **Doze-resilient reminders:** `AlarmManager` + `ReminderScheduler.kt` + `BackgroundReminderWorker.kt` (strictly local worker, no redundant HTTP polling) + notification shade actions preserving `RRULE`/`ERULE`.
- **Android ecosystem:** home-screen widgets (`TodayWidgetProvider` with hidden-list filtering & `FocusWidgetProvider` using native `<Chronometer>`), floating `QuickBallService`, `QuickAddTileService`, `ProcessTextActivity` (highlight text → task), `Share-to-Task`, dynamic launcher shortcuts, and full RU/EN strings (`values` + `values-en`).

---

## 🚀 Quick Start

### Option A — Deploy with Your Own AI Agent (Recommended)
Open [docs/AGENT_DEPLOY_PROMPT.md](docs/AGENT_DEPLOY_PROMPT.md), fill in 5–7 parameters at the top, and paste the prompt into Claude Code / Codex / Antigravity / Cursor. The agent runs a **Read-Only VPS Preflight**, checks ports/RAM/neighbor services, deploys Desktop/Android/VPS Sync safely, and verifies neighbor-service immunity.

### Option B — Build from Source
```powershell
git clone https://github.com/0xAgentive/TickLite.git
cd TickLite

# UI + Desktop + CLI
npm --prefix ui ci && npm --prefix ui run build
cargo build --release -p ticklite -p ticklite-cli
```
See [docs/QUICKSTART.md](docs/QUICKSTART.md) for full instructions covering Android APK signing, VPS Sync Server (`systemd` + Caddy), and first-run onboarding.

---

## 📁 Repository Structure

```text
TickLite/
├── .github/
│   ├── workflows/ci.yml        # Rust core tests + Svelte check/build CI
│   ├── ISSUE_TEMPLATE/         # Bug report & feature request templates
│   └── PULL_REQUEST_TEMPLATE.md
├── crates/
│   ├── ticklite-sync-proto/    # HLC, SyncOp, HTTP sync & AI Relay contracts
│   ├── ticklite-core/          # SQLite WAL+FTS5, AI, MCP, Recurrence, SmartDate, Vault, Stats, Obsidian, Telegram
│   ├── ticklite-sync-server/   # Axum + SQLite multi-account VPS sync server
│   └── ticklite-cli/           # CLI (20 commands) + MCP stdio server
├── src-tauri/                  # Tauri v2 shell (Windows desktop + Rust mobile bridge)
│   └── gen/android/            # Native Android layer (14 Kotlin classes, widgets, Manifest, ProGuard, RU/EN)
├── ui/                         # Svelte 5 (runes) + TypeScript + CodeMirror 6 + Vite
├── deploy/vps/                 # systemd unit, Caddyfile.snippet, provision_ticklite_vps.ps1
├── tests/differential/         # Differential reference vectors for RRULE/ERULE
├── docs/
│   ├── QUICKSTART.md           # Setup guide & system requirements (EN)
│   ├── AGENT_DEPLOY_PROMPT.md  # Universal 1-prompt AI deployment spec (EN)
│   ├── MIGRATION_TICKTICK.md   # Complete TickTick migration guide (EN)
│   ├── TECHNICAL_PASSPORT.md   # Full technical specification (EN)
│   ├── ru/                     # Full Russian documentation mirror
│   └── screenshots/            # Anonymized Desktop & Android screenshots
├── README.md                   # English landing page (default)
├── README.ru.md                # Russian landing page
├── CHANGELOG.md                # Release history
├── CONTRIBUTING.md             # Contributor guide
├── SECURITY.md                 # Security model & vulnerability reporting
├── CODE_OF_CONDUCT.md          # Contributor Covenant v2.1
└── LICENSE                     # MIT License
```

---

## 🤝 Contributing, Security & License

- **Contributing:** see [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- **Security:** see [SECURITY.md](SECURITY.md) for the local-first threat model and private vulnerability reporting.
- **Changelog:** see [CHANGELOG.md](CHANGELOG.md).
- **License:** released under the [MIT License](LICENSE).
