# Changelog

All notable changes to **TickLite** are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-20

### Added
- **Desktop app (Windows x64, Tauri v2 + Svelte 5):** tasks, notes, checklists, arbitrary-depth subtasks, Kanban board, calendar, Pomodoro/Stopwatch with Pink Noise and SMTC media controls, habits & journal, multi-period statistics, Obsidian two-way auto-sync, Google/Outlook/ICS integrations, Telegram notifications, global hotkeys, App Lock PIN, Window Groups + floating Mini-Dock, and tray lifecycle (~40 MB background RAM).
- **Native Android layer (`app.ticklite.client`, 14 Kotlin classes):** dedicated off-main-thread SQLite executor, Doze-resilient exact alarms & notification shade actions preserving `RRULE`/`ERULE`, `TodayWidgetProvider`, `FocusWidgetProvider` (`<Chronometer>`), `QuickBallService`, `QuickAddTileService`, `ProcessTextActivity`, `Share-to-Task`, dynamic launcher shortcuts, and RU/EN resources.
- **Built-in Safe AI Agent:** 7 providers (`agy CLI`, `Claude Code CLI`, `Custom CLI`, `OpenAI-compat`, `Anthropic`, `Gemini`, `Ollama`), Proposal-First Diff across 25 allow-listed operations, hard **Core Delete Ban** (11 destructive ops), `ai_protected` Shield, atomic 1-click Undo (`agent_run_snapshots`), screen-aware context, cancellation (`ai_cancel_run`), and **Mobile → PC CLI Relay**.
- **Multi-Account VPS Sync Server (`ticklite-sync-server`, v5):** Axum + SQLite WAL service supporting `1..10` isolated PC+phone account pairs, LRU SQLite pool (`MemoryHigh=48M` / `MemoryMax=96M`), HLC delta sync, gzip full snapshots, per-tenant & global blob quotas, public Markdown shares, and hardened `systemd` / Caddy templates.
- **CLI & Native MCP Server (`ticklite-cli` + `mcp_http`):** 20 CLI commands, 17 MCP tools (11 read-only + 6 opt-in write), 7 resources, `stdio` and local HTTP (`127.0.0.1:38451/mcp`) transports.
- **Migration & Onboarding:** 5-step Desktop and Mobile Onboarding Wizard with QR pairing, direct `TickTick.db` (17 tables) / CSV / Focus JSON import, and Portable Vault v2 (NDJSON + Markdown).
- **Bilingual Documentation:** English default (`README.md`, `docs/*.md`) and complete Russian mirror (`README.ru.md`, `docs/ru/*.md`), anonymized screenshots, and CI workflow.

### Fixed
- Fixed pairing QR code container sizing in `OnboardingWizard.svelte` (`.wiz-qr-box`) so QR SVGs render crisply on Desktop.
- Sanitized package identifier (`app.ticklite.client`), removed hardcoded local proxy/VPS defaults, and verified zero PII/secrets before public release.
