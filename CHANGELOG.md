# Changelog

All notable changes to **TickLite** are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.1] - 2026-12-21

### Added
- **Native Android Camera QR Scanner (`BL-077`):** integrated ZXing (`zxing-android-embedded:4.3.0`) with optional `CAMERA` permission and JS bridge `scanQrCode()` → `window.__tickliteOnQrScanned`, plus camera scan button in Mobile `OnboardingWizard` Step 1 and `Settings → Integrations`, and mobile "Show QR for another device" when already paired.
- **Persistent AI Proposal History & Configurable Limit (`BL-078`):** `agent_runs` now stores `proposed` runs (`scope`, `scope_id`, `changeset_json`, `diff_json`, `est_input_tokens`) and emits `ai:proposal_ready` across both remote relay and local execution. History tab splits into **Pending** (`Open & Apply`, `Delete`) and **Processed** (`Reuse`, `Rollback`, `Delete`) with configurable retention (`history_limit`, `5..200`, default `20`).
- **Reasoning Toggle & Expanded Prompt Editor (`BL-079`):** added `show_reasoning` preference (Settings AI tab + inline AI panel toggle), live elapsed timer during generation, and doubled prompt editor height (`rows="5"`, `min-height: 120px`, Expand to `220px`, `Clear`).

### Fixed
- **Settings Gear Blocked Behind Mobile AI Panel (`BL-079`):** raised `SettingsSyncModal` backdrop `z-index` from `70` to `95` (above mobile `AiAgentPanel` `80`, below `OnboardingWizard` `110`).
- **AI Relay Latency & Readable Progress (`BL-078`):** tightened desktop relay claim poll (`3s → 1.5s`) and mobile poll (`1.2s → 0.7s`), stopped empty `450ms` progress POST spam (cancel-check every ~2s + `abort()` on completion), removed the `< 60` progress-line cap, improved `agy` `stream-json` `step_update` parsing, and deduplicated consecutive generic event spam.
- **Windows Release Packaging & Live Data Note:** added `-SkipCli` and stderr redirection safety to release packaging; verified updated `ticklite.exe` v0.2.1 with non-destructive data-dir migration to `app.ticklite.client`.

## [0.2.0] - 2026-12-21

### Added
- **In-app Image Lightbox & Attachment Saving (`BL-063`):** fullscreen preview with zoom, desktop external open (`ShellExecuteW`), cross-platform Save/Download (`save_attachment_copy`), and live upload spinner + toast feedback on `Ctrl+V` / file drop.
- **Exact Windows Explorer Folder Tracking (`BL-074`):** Window Groups extract and persist the exact folder path (`explorer_path`) via Windows Shell COM (`IShellWindows`), match Explorer strictly by folder path (no blind `CabinetWClass` fallback), display folder paths in `WindowGroupEditor`, and auto-launch closed folders on group restore.
- **Group-Context Quick Add (`BL-072`):** every task group header includes a `+` button pre-binding quick-add to that exact group across all 5 group modes (`list`, `date`, `priority`, `tag`, `section`, including `section_uid` backend support).
- **Sidebar Collapse/Expand All (`BL-071` / `V1`):** unified toggle in both Desktop Sidebar header and Mobile Drawer collapsing/expanding all sections, list folders, and nested tag trees in one click.
- **Rich Completion Audio Controls (`BL-070`):** added pleasant WebAudio presets (`soft-bell`, `marimba`, `waterdrop`, `chime`, `crystal`, `pop`, `none`), explicit `completion_sound_enabled` toggle, custom audio file picker (`pick_custom_ringtone`), and sound playback on tasks, subtasks, checklist items, and habits.
- **Global Formatting Toolbar & Activity Log Visibility (`BL-067`):** `show_activity_log` toggle in Appearance settings and globally synced `editor_toolbar_open` preference across main window and popouts, plus collapse button directly on `EditorToolbar`.
- **Two-Mode Group Hiding & DWM Auto-Save (`BL-065`):** compact icon-only popout header with edge-clamped hover tooltips, separate Minimize (`hide`) vs Close Group (`close`, preserving members & coordinates), DWM frame-compensated geometry capture/restore, and debounced auto-save on popout move/resize.
- **Vertical Transparent Floating Mini-Dock (`BL-066`):** default vertical column layout (with `vertical`/`horizontal` setting), true transparent rounded corners (`.transparent(true)` + `.is-dock-route`), and pure theme-token styling.

### Fixed
- **`agy mcp add` Flag Contract (`BL-060`):** switched to `--type http` and placed all flags (`--type`, `--header`) strictly before positional `<name> <url>` for both `agy` and `claude` CLIs (covered by unit tests and live `agy mcp list`).
- **Live Content Sync Across Clock Skew (`BL-061`):** replaced wall-clock `updated_at` LWW check on `item` ops in `apply_remote_ops` with per-entity `sync_entity_hlc` ordering, flushed pending `DetailPane` drafts before manual sync / backgrounding, and updated Read mode & CodeMirror live when remote edits arrive.
- **WindowGroupEditor Responsive Overflow (`BL-062`):** fixed flex/grid overflow and `min-height` constraints so all fields, badges, pin toggles, and Save/Cancel/Delete buttons remain visible down to `440×420`.
- **Windows Attachment Launch (`BL-063`):** replaced raw `explorer <path>` spawn (which opened Documents on forward-slash paths) with normalized backslash path + Win32 `ShellExecuteW`.
- **Pomodoro Responsive Scaling & Panel Toggle (`BL-064`):** container-query scaling keeps timer, pink noise, and media controls visible without scroll clipping on `866×683`; moved collapse button into Overview header with right-edge expand tab and `Ctrl+\` hotkey.
- **Popout Subtask Rename Hijack (`BL-073`):** prevented `loadView` / `selectItem(batch[0])` inside `#popout/item/*` windows and eliminated hash no-op navigation trap in `PopoutWindow.svelte`.
- **DetailPane Parent Breadcrumb (`BL-068`):** removed duplicate top-header `Parent` button (kept `Alt+←`) and removed `240px` max-width cap on `.pb-crumb`.
- **Today Habits Collapse Sync (`BL-069`):** `Groups` collapse-all toggle on Today now also collapses/expands the Today's Habits block.
- **Notifications & Reminders Reliability (`BL-075`):** anchored duration-block task reminders to `start_at` (falling back to `due_at`), normalized all queue timestamps (`trigger_at` / `snoozed_until`) to canonical UTC `...Z` with one-time `reminders_start_anchor_v2` migration, enriched desktop `ToastOverlay` with description/checklist/subtasks/list/priority/due context & configured `quick_actions`/`snooze_presets` plus `reminder_fired` diagnostic trace, switched Android `ReminderScheduler` to `setAlarmClock` (Doze-resilient, respecting `mode`/`show_details`, marking `status = 'fired'` in SQLite), prevented Android Rust↔Kotlin reminder duplicates, and triggered `refreshNativeState` after pairing/sync.
- **Mobile UX/UI Video Audit (`BL-076`, incl. `V1`–`V16`):** fixed mobile `Focus & Pomodoro` row wrap, standardized `<select>` row alignment, auto-centered active settings tab pill with edge fade, removed Android cyan tap highlight, hid desktop-only `Window Groups`, `(RMB)`, `127.0.0.1 loopback`, and `left navigation bar` copy on mobile, aligned all 4 sound rows without vertical gaps, stacked file-import buttons, kept preset hour inputs and `:00` inline, shortened raw `device_id`, removed raw `exclude_protected` and `FTS5`/`31 800+` copy, added explicit Quick Ball overlay permission button (`openOverlayPermissionSettings`), highlighted Today + 1-tap check-in in `HabitsView`, ellipsized long AI model names, updated About version to `v0.2.0` & fixed `.diag-line` wrapping, and polished mobile Pomodoro `.noise-capsule`.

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
