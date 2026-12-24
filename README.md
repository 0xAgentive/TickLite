<div align="center">

<img src="src-tauri/icons/128x128.png" alt="TickLite Logo" width="96" height="96" />

# TickLite

### *Open-source, local-first TickTick alternative for Windows & Android with SQLite, Pomodoro, habits, safe Proposal-First AI/MCP, and optional multi-account VPS sync.*

[![Release](https://img.shields.io/github/v/release/0xAgentive/TickLite?style=flat-square&color=7c3aed)](https://github.com/0xAgentive/TickLite/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/0xAgentive/TickLite/total?style=flat-square&color=0ea5e9)](https://github.com/0xAgentive/TickLite/releases)
[![Stars](https://img.shields.io/github/stars/0xAgentive/TickLite?style=flat-square&color=eab308)](https://github.com/0xAgentive/TickLite/stargazers)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Android%20%7C%20Linux%20VPS-0ea5e9.svg?style=flat-square)](#-download-ready-to-use-apps)
[![AI Safety](https://img.shields.io/badge/AI%20safety-Proposal--First%20%7C%20Delete%20Ban-10b981.svg?style=flat-square)](#1-safe-built-in-ai-agent-proposal-first-diff--1-click-undo)
[![CI](https://img.shields.io/github/actions/workflow/status/0xAgentive/TickLite/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/0xAgentive/TickLite/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-green.svg?style=flat-square)](LICENSE)

<p align="center">
  <b><a href="README.md">🇬🇧 English</a></b> •
  <b><a href="README.ru.md">🇷🇺 Русский</a></b> •
  <b><a href="https://github.com/0xAgentive/TickLite/releases/latest">⬇️ Latest Release</a></b> •
  <b><a href="docs/AGENT_DEPLOY_PROMPT.md">🤖 1-Prompt Agent Deploy</a></b> •
  <b><a href="docs/QUICKSTART.md">🛠️ Quickstart</a></b> •
  <b><a href="docs/MIGRATION_TICKTICK.md">📦 TickTick Migration</a></b> •
  <b><a href="docs/TECHNICAL_PASSPORT.md">📐 Technical Passport</a></b>
</p>

<p align="center">
  <img src="docs/screenshots/desktop-tasks-detail.png" alt="TickLite Windows desktop workspace in Obsidian Neon theme showing Today task list, Q3 roadmap subtasks, checklist progress, and Markdown detail pane" width="900" />
</p>
<sub><i>Anonymized synthetic demo dataset ("Prepare Q3 product roadmap") — Windows Desktop, Obsidian Neon theme.</i></sub>

---

</div>

**TickLite** is an open-source (**MIT**), local-first task, notes, Pomodoro, habits, and analytics manager designed as a privacy-respecting **TickTick alternative** for **Windows** (Tauri v2 + Rust + Svelte 5) and **Android** (Kotlin + Tauri v2). Every client stores data locally in **SQLite WAL + FTS5** and runs 100% offline at **~40 MB RAM in background tray (WebView2 closed)**. It ships a **Proposal-First AI agent** with a hard-coded **Core Delete Ban** (11 blocked destructive operations), a native **MCP server** (`stdio` + Streamable HTTP for Claude Desktop, Cursor, and Antigravity), and an optional self-hosted **multi-account VPS sync server** (up to **10 isolated PC + phone pairs** within `MemoryMax=96M`).

---

## ⬇️ Download Ready-to-Use Apps

Prebuilt binaries are published on [**GitHub Releases**](https://github.com/0xAgentive/TickLite/releases/latest) (verify integrity with `SHA256SUMS.txt`). Both Windows and Android include **seamless in-app auto-updates** (`Settings → About` checks GitHub Releases, verifies SHA-256, and upgrades in-place while preserving your database and settings).

| Platform | Artifact | Contents & Notes |
|---|---|---|
| **Windows x64 (Installer)** | `TickLite-0.6.0-windows-x64-setup.exe` | NSIS desktop installer (WebView2, tray, global hotkeys, Window Groups) |
| **Windows x64 (Portable)** | `TickLite-0.6.0-windows-x64-portable.zip` | `ticklite.exe` + `ticklite-cli.exe` (MCP `stdio` & migration CLI) + `LICENSE` |
| **Android (ARM64)** | `TickLite-0.6.0-android-arm64.apk` | Signed v2+v3 APK (`app.ticklite.client`, Android 9+, native widgets, QR pairing & alarms) |
| **Linux x86_64 (VPS Sync)** | `TickLite-0.6.0-linux-x86_64-vps-sync.tar.gz` | Static `musl` `ticklite-sync-server` + `systemd` unit + `Caddyfile.snippet` + provisioner |
| **Checksums** | `SHA256SUMS.txt` | SHA-256 verification hashes for every release asset |

> **100% Local-First:** Desktop and Android work completely offline out of the box. The VPS Sync Server is optional and only needed for multi-device sync, isolated multi-account pairs (`1..10`), and phone-to-PC AI CLI relay.

---

## ⚖️ Why TickLite vs Incumbents

Fact-based comparison of architectural trade-offs (`Unknown` indicates metrics not independently benchmarked here; `N/A` indicates not applicable):

| Dimension | **TickLite** | **TickTick** | **Todoist** | **Obsidian Tasks** |
|---|---|---|---|---|
| **License & Pricing** | MIT (free, open-source) | Proprietary (freemium + paid tier) | Proprietary (freemium + paid tier) | Free plugin (Obsidian app license terms apply) |
| **Storage & Offline** | Local SQLite WAL + FTS5; 100% offline | Cloud-first with local cache | Cloud-first with local cache | Local Markdown files; 100% offline |
| **Self-Hosted Multi-Account Sync** | Optional VPS (`1..10` isolated pairs, `MemoryMax=96M`) | No (vendor cloud only) | No (vendor cloud only) | Optional third-party / Obsidian Sync (N/A built-in) |
| **Background Footprint** | ~40 MB RAM in tray (WebView2 closed) | Unknown | Unknown | Unknown (varies by vault & plugins) |
| **Safe AI + MCP Server** | 7 providers, Proposal-First Diff, 11 blocked delete ops, 1-click undo, 17 MCP tools | Unknown / no native local MCP | Unknown | Community plugins only (N/A built-in) |
| **Native Android Widgets & Alarms** | Yes (14 Kotlin classes, `AlarmManager`, `QuickBall`, QR pairing) | Yes | Yes | Depends on mobile app (no native task widgets) |
| **TickTick Migration** | Direct `TickTick.db` (17 tables), CSV & Focus JSON | Source app | N/A | N/A (no built-in `TickTick.db` importer) |

---

## ✨ Key Capabilities

### 1. Safe Built-in AI Agent (Proposal-First Diff + 1-Click Undo)
- **7 providers:** `agy CLI`, `Claude Code CLI`, `Custom CLI`, `OpenAI / OpenAI-compatible HTTP API` (incl. DeepSeek), `Anthropic Messages API`, `Google Gemini API`, and local/remote `Ollama`.
- **25 allow-listed operations (`AiChangeSet`):** create/update tasks and subtasks, move, priorities, scheduling, batch reschedule, checklists, tags, lists, sections, habits & check-ins, focus settings, filters, and templates.
- **Fail-safe data protection:**
  - **Core Delete Ban:** hard-blocks 11 destructive operations (`delete`, `delete_task`, `trash`, `purge`, `remove_task`, `bulk_delete`, `wipe`, `delete_list`, `delete_tag`, `delete_section`, `delete_habit`).
  - **`ai_protected` Shield:** protected lists, tags, and tasks are excluded from model context and cannot be mutated.
  - **Atomic Undo (`Undo Agent Run`):** captures pre-change snapshots in `agent_run_snapshots`; roll back any run in one click without overwriting newer manual edits.
- **Screen-aware context:** automatically tailors context for `task`, `overdue`, `list`, `tag`, `calendar`, `pomodoro`, `habits`, and `statistics`.
- **Live control:** client `runId`, progress streaming, and process cancellation (`ai_cancel_run`).

### 2. Remote PC CLI Relay (Android → Desktop via Your VPS)
- Trigger your desktop's local CLI subscriptions (`Claude Code`, `agy`, `Custom CLI`) **directly from your phone**.
- Your phone queues a job on `/v1/ai/jobs` on your VPS; your running Desktop client claims it (`/v1/ai/jobs/claim`), executes it locally, and returns a structured `Proposal-First Diff` with live progress.
- When the PC is offline, seamlessly fall back to any HTTP API provider (24/7).

### 3. Multi-Account VPS Sync Server (`Multi-Account v5`)
- **Up to 10 isolated accounts (PC + phone pairs)** on a single low-cost VPS (`TICKLITE_MAX_TENANTS=1..10`, default `2`).
- Strict per-tenant isolation for SQLite databases, `blobs/`, snapshots, statistics reports, public share links, and AI Relay queues (`401`/`404` across tenants).
- **Bounded memory footprint:** LRU SQLite pool (`max_open_dbs=2`, 5-minute idle eviction) inside hard `systemd` limits **`MemoryHigh=48M` / `MemoryMax=96M`**.
- **HLC delta sync + Full Snapshot gzip + blob quotas** (per-tenant and global).

### 4. Native MCP Server (`stdio` + `Streamable HTTP`)
- Connect external AI tools (**Antigravity**, **Claude Desktop**, **Cursor**) directly to your local SQLite WAL database while TickLite is running.
- **17 tools** (11 read-only + 6 write when explicitly enabled via `--allow-write`) and **7 resources** (`ticklite://overview`, `today`, `inbox`, `lists`, `tags`, `habits`, `focus`).
- Local HTTP transport at `http://127.0.0.1:38451/mcp` with optional Bearer authentication.

### 5. Desktop Power Features & Seamless Updates (Windows)
- **Low tray RAM:** ~40 MB RAM in background tray (WebView2 closed); reminders, Pomodoro, Obsidian auto-sync, and Remote AI Worker keep running.
- **Time-blocking & Analytics:** 24-hour time-blocking calendar, DateTimePicker, revamped daily/period Analytics dashboard, and **1-click isolated Demo Mode** to explore features safely without touching your real tasks.
- **Seamless in-app auto-updates:** checks GitHub Releases, verifies `SHA256SUMS.txt`, and upgrades in-place on both Windows & Android preserving local DB and settings.
- **Window Groups + floating Mini-Dock:** group TickLite and third-party windows under global hotkeys (`Ctrl+Alt+O`, `Ctrl+Alt+A`, `Ctrl+Alt+P`, `Ctrl+Alt+L`, `F12`).
- **System media (SMTC) & Pink Noise:** built-in pink noise generator + Windows media player controls with auto-pause during focus.
- **Integrations:** two-way **Obsidian Vault** sync, **Google Calendar** (read-only & two-way), **Outlook Calendar**, **ICS feeds**, **Telegram bot** notifications, and clickable Windows paths with spaces and Unicode.

### 6. Native Android Layer (14 Kotlin Classes)
- **Non-blocking main thread:** `NativeDbExecutor.kt` offloads SQLite access to a dedicated background executor (`mmap_size=0`, `query_only=ON`, transactional writes).
- **Doze-resilient reminders:** `AlarmManager` + `ReminderScheduler.kt` + `BackgroundReminderWorker.kt` (bounded lightweight reminder delta pull, `limit=50`, without advancing `sync_last_seq`, so PC-created reminders arrive while backgrounded) + notification shade actions preserving `RRULE`/`ERULE`.
- **Android ecosystem:** home-screen widgets (`TodayWidgetProvider` with hidden-list filtering & `FocusWidgetProvider` with native `<Chronometer>`), floating `QuickBallService`, `QuickAddTileService`, `ProcessTextActivity` (selected text → task), `Share-to-Task`, QR pairing scanner, haptic feedback presets, in-app APK updater, dynamic launcher shortcuts, and full RU/EN strings (`values` + `values-en`).

---

## 🖼️ Interface Preview (Anonymized Synthetic Demo Data)

Every screenshot below follows the same synthetic demo thread (`"Prepare Q3 product roadmap"`, `demo_user`, `https://sync.example.org`) — zero real personal data.

### Desktop (Windows · `Obsidian Neon` & `Plum`)

| Proposal-First AI Diff & Delete Ban Shield | Focus / Pomodoro + Pink Noise + SMTC Media |
| :---: | :---: |
| ![Desktop AI Agent drawer displaying a Proposal-First diff for the Q3 roadmap task with allowed subtask creation and a blocked delete operation under Core Delete Ban and AI Shield](docs/screenshots/desktop-ai-agent.png) | ![Desktop Pomodoro timer running on the Q3 roadmap task alongside built-in Pink Noise slider and Spotify system media controls](docs/screenshots/desktop-pomodoro.png) |
| *Right drawer previews allowed ops alongside a red blocked `delete_task` guard.* | *Timer, session logs, Pink Noise generator, and SMTC playback in one view.* |

| Analytics Overview & Productivity Trend | Onboarding Wizard v3 (QR Pairing Flow) |
| :---: | :---: |
| ![Desktop Statistics Overview showing monthly tasks completed, 86.4% completion rate, focus hours, achievement score, and productivity trend chart](docs/screenshots/desktop-statistics.png) | ![Desktop 5-step Onboarding Wizard displaying the Phone QR pairing tab with scannable pairing code](docs/screenshots/desktop-onboarding.png) |
| *Monthly tasks completed, focus hours, achievement score, and tasks-vs-focus trend line.* | *Step-by-step setup wizard generates a pairing QR code for instant Android linking.* |

### Android (Kotlin Native + Tauri v2)

| Today (OLED) | Quick-Add (Date + Repeat) | AI PC Relay | Pomodoro | Settings Overview |
| :---: | :---: | :---: | :---: | :---: |
| ![Android Today screen in OLED dark theme listing synthetic Q3 roadmap and personal tasks](docs/screenshots/mobile-today.png) | ![Android Quick-Add sheet with Repeat picker expanded above the task input bar](docs/screenshots/mobile-quick-add.png) | ![Android AI Assistant panel showing PC Online relay status and prompt input](docs/screenshots/mobile-ai-relay.png) | ![Android Pomodoro timer view with circular progress ring and bottom navigation](docs/screenshots/mobile-pomodoro.png) | ![Android Settings Overview listing grouped configuration cards without horizontal overflow](docs/screenshots/mobile-settings.png) |
| *OLED dark task list.* | *Built-in `RRULE` picker.* | *Live PC CLI relay badge.* | *Touch-friendly timer.* | *Responsive settings hub.* |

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

## ❓ FAQ

<details>
<summary><b>Does TickLite work 100% offline without a VPS or account?</b></summary>
<br />
Yes. Both Windows Desktop and Android store everything locally in SQLite WAL + FTS5 and require no account, telemetry, or internet connection. The self-hosted VPS Sync Server is strictly optional for multi-device sync, isolated accounts (`1..10`), and phone-to-PC AI CLI relay.
</details>

<details>
<summary><b>How do I migrate my tasks, habits, Pomodoro history, and checklists from TickTick?</b></summary>
<br />
The recommended path is direct read-only import of the TickTick Desktop SQLite database (`TickTick.db`), which imports 17 source tables including lists, Kanban columns, subtasks, checklists, recurrence rules, attachments, habits, journals, Pomodoro summaries/logs, templates, filters, and search history. Web CSV and Focus JSON imports are also supported. See <a href="docs/MIGRATION_TICKTICK.md">docs/MIGRATION_TICKTICK.md</a>.
</details>

<details>
<summary><b>Can the built-in AI agent or MCP server delete or corrupt my tasks?</b></summary>
<br />
The built-in AI agent never writes silently: it always renders a <b>Proposal-First Diff</b> against an allow-list of 25 operations. Eleven destructive operations (`delete`, `trash`, `purge`, `wipe`, `bulk_delete`, `delete_list/tag/section/habit`, etc.) are hard-blocked by the Core Delete Ban. Entities marked `ai_protected` are excluded from context and mutation, and every applied run stores pre-change snapshots for 1-click atomic rollback (`Undo Agent Run`). The MCP server defaults to read-only (11 tools) and requires explicit opt-in (`--allow-write`) for 6 write tools.
</details>

<details>
<summary><b>How much RAM and disk does the optional multi-account VPS sync server use?</b></summary>
<br />
The static `musl` Axum server runs under hard `systemd` limits of <b>`MemoryHigh=48M` / `MemoryMax=96M`</b> with an LRU SQLite pool (`max_open_dbs=2`, 5-minute idle eviction), supporting <b>1 to 10 isolated PC + phone pairs</b> (default `2`). Blob storage is capped by configurable per-tenant (`TICKLITE_BLOB_QUOTA_MB`, default `500` MB) and global (`TICKLITE_GLOBAL_BLOB_QUOTA_MB`, default `1000` MB) quotas.
</details>

<details>
<summary><b>How do updates work on Windows and Android without losing local data?</b></summary>
<br />
In `Settings → About`, both apps check GitHub Releases for newer versions, display release notes, verify the downloaded package against `SHA256SUMS.txt`, and run an in-place upgrade (NSIS installer on Windows, `FileProvider` APK installer on Android) while preserving your SQLite database and settings.
</details>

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
│   ├── screenshots/            # Anonymized Desktop & Android screenshots
│   └── social-preview.png      # Custom 1280x640 repository social preview card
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
- **Discussions:** ask questions, share workflows, or propose ideas in [GitHub Discussions](https://github.com/0xAgentive/TickLite/discussions).
- **License:** released under the [MIT License](LICENSE).

<p align="center">
  If TickLite saves you time or helps you keep your tasks local-first, a ⭐ helps others discover the project!
</p>
