**🇬🇧 English** | [🇷🇺 Русский](ru/TECHNICAL_PASSPORT.md) | [← README.md](../README.md)

# TickLite — Technical System Passport

> **Document status:** accurate as of release `v0.8.0` (2026-12-28).  
> **Workspace / Tauri version:** `0.8.0` (`app.ticklite.client`).  
> **See also:** [QUICKSTART.md](QUICKSTART.md), [AGENT_DEPLOY_PROMPT.md](AGENT_DEPLOY_PROMPT.md), [MIGRATION_TICKTICK.md](MIGRATION_TICKTICK.md).

---

## 1. Overview & Tech Stack

**TickLite** is a local-first task, notes, habits, Pomodoro, and analytics manager built for minimal RAM/CPU usage, two-way delta sync via a self-hosted VPS (multi-account v5), and a safe Proposal-First AI agent (including remote execution of a local PC CLI agent from Android).

| Layer | Technologies | Path |
|---|---|---|
| Sync protocol | Rust 2021, HLC, `SyncOp`, serde | `crates/ticklite-sync-proto/` |
| Core (OS-agnostic) | Rust 2021, SQLite (`rusqlite` bundled, WAL + FTS5), `chrono`, `chrono-tz`, `flate2`, `reqwest` (rustls), `csv`, `sha2` | `crates/ticklite-core/` |
| VPS Sync Server | Axum `0.8`, `tower-http` (gzip, limit), SQLite WAL, LRU pool | `crates/ticklite-sync-server/` |
| CLI & MCP stdio | Rust binary (`ticklite-cli`), JSON-RPC 2.0 | `crates/ticklite-cli/` |
| Shell (Desktop + Android) | Tauri v2, `tauri-plugin-fs` (`2`), `global-shortcut`, `windows-sys` | `src-tauri/` |
| Frontend | Svelte 5 (runes), TypeScript, CodeMirror 6, Vite | `ui/src/` |
| Android native layer | Kotlin (14 hand-authored classes + `generated/*`), WorkManager, AlarmManager, AppWidgets | `src-tauri/gen/android/app/src/main/` |
| VPS deploy / proxy | `systemd` (`MemoryHigh=48M`, `MemoryMax=96M`), Caddy (`127.0.0.1:3202`), PowerShell provisioner | `deploy/vps/` |

### Build Profile (`Cargo.toml`)
- `profile.release`: `lto = "thin"`, `codegen-units = 1`, `opt-level = "s"`, `strip = true`, `panic = "abort"`.
- Desktop WebView2 launch args (`tauri.conf.json`): `--js-flags=--max-old-space-size=128 --disable-features=msWebOOUI,msPdfOOUI,Translate,BackForwardCache --disable-background-networking --disable-component-update`.

---

## 2. System Architecture

```mermaid
flowchart LR
    subgraph Desktop["Windows Desktop (Tauri v2 + Svelte 5)"]
        UI_D["UI (main / popout / dock / toast / pomo-mini)"]
        CORE_D["ticklite-core + runtime_engine"]
        DB_D[("SQLite WAL + FTS5\n(30 tables)")]
        AI_D["ai_runner (CLI / API)\n+ Remote AI Worker"]
        MCP_D["mcp_http\n127.0.0.1:38451/mcp"]
        WIN["Win32 tray / hotkeys / media / icons"]
        UI_D <--> CORE_D
        CORE_D <--> DB_D
        CORE_D <--> AI_D
        CORE_D <--> MCP_D
        CORE_D <--> WIN
    end

    subgraph Android["Android (Kotlin + Tauri v2)"]
        UI_A["UI (mobile layout, Svelte 5)"]
        CORE_A["ticklite-core (libticklite_lib.so)"]
        DB_A[("SQLite WAL\n+ native_pending_actions")]
        KT["Kotlin layer (14 classes)\nAlarms / Widgets / QuickBall / Shortcuts"]
        WK["BackgroundReminderWorker\n(bounded reminder delta pull)"]
        UI_A <--> CORE_A
        CORE_A <--> DB_A
        KT <--> DB_A
        WK --> DB_A
    end

    subgraph VPS["VPS Multi-Account v5 (internal :3202)"]
        CADDY["Caddy TLS\n(zstd/gzip reverse proxy)"]
        SRV["ticklite-sync-server\n(LRU SQLite pool, max_tenants 1..10)"]
        TDB[("tenants/*/sync.db\n(7 tables per tenant)")]
        BLOBS[("Blob storage\n(per-tenant & global quota)")]
        CADDY --> SRV
        SRV <--> TDB
        SRV <--> BLOBS
    end

    subgraph External["External Services & Local Tools"]
        CLI["ticklite-cli (20 commands, mcp-stdio)"]
        OBS["Obsidian Vault (auto-sync)"]
        TG["Telegram Bot notifications"]
        CAL["Google / Outlook / ICS"]
        LLM["agy / claude / custom CLI\nOpenAI / Anthropic / Gemini / Ollama"]
    end

    CORE_D <-->|"HTTPS delta + snapshot\n+ blobs + /v1/ai/*"| CADDY
    CORE_A <-->|"HTTPS delta + snapshot\n+ blobs + /v1/ai/*"| CADDY
    AI_D <--> LLM
    CLI <--> DB_D
    CORE_D <--> OBS
    CORE_D --> TG
    CORE_D <--> CAL
```

---

## 3. Feature Catalog (Desktop + Mobile)

### 3.1 Tasks, Notes & Organization
- **Entities:** `task` and `note` (`convert_item_kind`), lists (`lists`, kinds `task`/`note`), sections (`sections`), hierarchical tags (`tags`, pinning, drag-and-drop `reorder_tags`), arbitrary-depth subtasks (`list_subtasks_tree`, `link_parent_item`), checklists with per-item reminders (`checklist_items`), task templates (`task_templates`), custom filters (`custom_filters`), attachments (`attachments`, clipboard paste, Android `content://` via `tauri-plugin-fs`).
- **Smart views:** `Inbox`, `Today`, `Tomorrow`, `Next7Days`, `AllOpen`, `Completed`, `Cancelled`, `Trash`, `Notes`, `List`, `Tag`, `Filter`.
- **Smart input (`smart_date.rs`):** RU/EN parser for dates, times, `#tag`, `!high` priority, and recurrence (`preview_quick_add` / `quick_add_item`), plus customizable date presets (`get_date_presets` / `save_date_presets`).
- **Recurrence (`recurrence.rs`):** `RRULE` / `ERULE`, preserved when completing tasks from native Android notifications/widgets (`drain_native_pending_actions` -> `toggle_complete`).
- **Views & UX:** list + Kanban (`KanbanBoard.svelte`), sort/group/expand controls (`ViewSortMenu`, `ViewOptionsMenu`), context menu (`TaskContextMenu`), bulk edits (`bulk_update_items`), activity log (`item_activity`), search history (`search_history`), SQLite FTS5 search (`search_fts`, `search_advanced`).
- **Clickable text links (`linkParser.ts`):** URLs and Windows paths (including spaces and Unicode, e.g. `C:\Users\Alex\Drive\Projects\Q4 Report\Brief_01`); on Android, copies path to clipboard.

### 3.2 Calendar & External Events
- Range queries (`query_calendar_range`), `CalendarView.svelte` (day/week/month).
- External calendar sync (`external_calendar_events`): Google Calendar (read-only & two-way), Outlook Calendar, and custom ICS feeds.

### 3.3 Pomodoro, Focus & Media
- `Pomodoro` and `Stopwatch` modes, cycle counters, daily goal, manual session CRUD (`list_focus_log`, `add_manual_focus_record`, `delete_focus_record`), interval configuration (`FocusSettingsModal`), history import (`import_focus_history_file`).
- Built-in pink noise generator (`pinkNoise.svelte.ts`) with single-owner playback per window.
- Windows system media controls (`media_control.rs`, `MediaControlCard.svelte`: snapshot, play/pause/prev/next, auto-pause during focus).
- Floating Pomodoro mini-window (`PomoMiniWindow.svelte`), toast overlay (`ToastOverlayWindow.svelte`) with custom ringtones (`pick_custom_ringtone`, `read_custom_ringtone_data_url`) and single `play_sound` flag preventing double playback.

### 3.4 Habits
- Habit sections (`habit_sections`), binary and quantitative targets, streaks (`current_streak`), monthly calendar (`get_habit_month_detail`), daily notes (`habit_journal`), archiving, and Markdown export (`export_habit_markdown`).

### 3.5 Statistics & Reports
- Multi-period analytics (`stats.rs`: `day | week | month | year | all` + custom range), completion overview, lead time (`median_lead_hours`, `longest_overdue`), hourly focus profile, habit dynamics.
- Markdown export (`export_statistics_markdown`), saved & cloud-synced reports (`stats_reports`, `/v1/stats/reports`).

### 3.6 Appearance, Themes, Typography & i18n
- **2 base themes + custom accent generator (`theme.ts`):** `obsidian-neon` and `plum` with cohesive muted CTAs, neutral non-overdue dates (`--due-color`), and dimmed completed items.
- **Typography scale (`app.css`):** unified CSS variables (`--fs-xs`, `--fs-sm`, `--fs-base`, `--fs-md`, `--fs-modal-title`, `--fs-title`, `--fs-title-mobile`) and `:root[data-font-scale="large"]`.
- **RU/EN localization (`i18n.svelte.ts`):** full switch across Desktop, Mobile, Onboarding, and native Android strings (`res/values/strings.xml` and `res/values-en/strings.xml`).
- **Modular settings & onboarding:** tabs split under `ui/src/lib/components/settings/*.svelte`; `OnboardingWizard.svelte` v3 (dedicated 5-step Desktop and Mobile flows, language selector on entry).
- **App Lock PIN:** `set_app_lock_pin`, `has_app_lock_pin`, `verify_app_lock_pin`, global hotkey `Ctrl+Alt+L`.

---

## 4. Local SQLite Database (30 Tables)

Default path: `%LOCALAPPDATA%\app.ticklite.client\ticklite.db` (Windows) / `~/.local/share/app.ticklite.client/ticklite.db` (Linux) / internal app storage (Android). Mode: WAL + FTS5. Defined in `crates/ticklite-core/src/db.rs`:

| # | Table | Purpose |
|---|---|---|
| 1 | `lists` | Task and note lists (color, `view_mode`, archive, `ai_protected`) |
| 2 | `sections` | Sections within lists |
| 3 | `tags` | Hierarchical tags (parent, color, sort order, pin, `ai_protected`) |
| 4 | `items` | Primary tasks & notes table (`uid`, `parent_uid`, dates, `repeat_rrule`, `status`, `ai_protected`) |
| 5 | `search_history` | Search query history |
| 6 | `checklist_items` | Checklist items (status, order, reminder) |
| 7 | `item_tags` | M:N join between `items` and `tags` |
| 8 | `attachments` | Attachment metadata (`sha256`, size, path, MIME) |
| 9 | `habit_sections` | Habit groupings |
| 10 | `habits` | Habit definitions (goal, step, unit, `repeat_rrule`, reminders) |
| 11 | `habit_journal` | Daily notes/emoji per habit |
| 12 | `stats_reports` | Saved and synced statistics reports |
| 13 | `habit_checkins` | Daily habit completion marks |
| 14 | `focus_stats_baseline` | Historical Pomodoro baseline counters (migration) |
| 15 | `focus_sessions_log` | Focus session log |
| 16 | `reminder_queue` | Precomputed reminder queue (rebuilt on mutations) |
| 17 | `task_templates` | Task creation templates |
| 18 | `custom_filters` | User-defined smart filters |
| 19 | `item_activity` | Task edit / activity log |
| 20 | `integration_connections` | Google/Outlook/ICS connection definitions |
| 21 | `external_calendar_events` | Cached external calendar events |
| 22 | `window_stickies` | Pinned popout task/note windows |
| 23 | `window_groups` | Windows app window groups and global hotkeys |
| 24 | `app_settings` | JSON application settings key-value store |
| 25 | `agent_runs` | AI agent run history (`run_id`, provider, status, diff) |
| 26 | `agent_run_snapshots` | Pre-mutation snapshots for `ai_rollback_run` |
| 27 | `sync_hlc_state` | HLC clock state and sync cursors |
| 28 | `op_log` | Outgoing/incoming delta `SyncOp` log |
| 29 | `items_fts` *(FTS5 virtual)* | Full-text search index over tasks and notes |
| 30 | `native_pending_actions` *(on-demand)* | Queue of actions from native Android notifications/widgets |

---

## 5. VPS Sync Server (`ticklite-sync-server`, Multi-Account v5)

- **Architecture:** isolated Axum service bound to loopback `127.0.0.1:3202`, multi-account (`1..10`, default `max_tenants=2`).
- **Memory management:** LRU pool of open SQLite connections (`max_open_dbs`, `1..4`, default `2`), idle eviction after 5 minutes (`IDLE_DB_EVICT_MS = 300_000`), per-tenant blob quota (`TICKLITE_BLOB_QUOTA_MB`, default `500`), global quota (`TICKLITE_GLOBAL_BLOB_QUOTA_MB`, default `1000`).
- **`systemd` (`deploy/vps/ticklite-sync.service`):** `MemoryHigh=48M`, `MemoryMax=96M`, `NoNewPrivileges=true`, `ProtectSystem=strict`, `ProtectHome=true`, `PrivateTmp=true`, `ReadWritePaths=/var/lib/ticklite`.
- **Provisioner (`deploy/vps/provision_ticklite_vps.ps1`):** zero hardcoded personal IPs/domains/keys — reads `TICKLITE_VPS_HOST`, `TICKLITE_VPS_SSH_KEY`, `TICKLITE_VPS_URL` or explicit flags; validates usernames via strict regex and Base64-encodes values; backs up root `sync.db` plus all `tenants/*/sync.db`.

### Environment Variables
`TICKLITE_BIND`, `TICKLITE_DB_PATH`, `TICKLITE_BLOB_DIR`, `TICKLITE_TOKEN_SHA256`, `TICKLITE_TENANTS_ROOT`, `TICKLITE_TENANTS_FILE`, `TICKLITE_MAX_TENANTS` (1..10), `TICKLITE_MAX_OPEN_DBS` (1..4), `TICKLITE_BLOB_QUOTA_MB`, `TICKLITE_GLOBAL_BLOB_QUOTA_MB`.

### Server Database Tables (7 per tenant)
1. `server_ops` — HLC delta operations log.
2. `server_meta` — server metadata and cursors.
3. `server_stats_reports` — cloud statistics reports.
4. `server_shared_items` — publicly shared Markdown tasks/notes.
5. `server_ai_workers` — registered local PC AI workers (heartbeat).
6. `server_ai_jobs` — remote AI job queue for CLI workers.
7. `server_auth_tokens` — multi-account session tokens.

### HTTP Routes (20 `.route()`, 25 bindings)
| Group | Route | Methods |
|---|---|---|
| Health | `/health` | `GET` |
| Auth | `/v1/auth/login` | `POST` |
| Auth | `/v1/auth/me` | `GET` |
| Auth | `/v1/auth/logout` | `POST` |
| Sync | `/v1/sync/push` | `POST` |
| Sync | `/v1/sync/pull` | `GET` |
| Sync | `/v1/sync/snapshot` | `PUT`, `GET` |
| Stats | `/v1/stats/reports` | `PUT`, `GET` |
| Blobs | `/v1/blobs/quota` | `GET` |
| Blobs | `/v1/blobs/{sha256}` | `PUT`, `GET`, `DELETE` |
| Share | `/v1/share/items` | `POST`, `GET` |
| Share | `/v1/share/items/{token}` | `DELETE` |
| Public Share | `/s/{token_or_md}` | `GET` |
| Remote AI | `/v1/ai/worker/heartbeat` | `POST` |
| Remote AI | `/v1/ai/worker/status` | `GET` |
| Remote AI | `/v1/ai/jobs` | `POST` |
| Remote AI | `/v1/ai/jobs/claim` | `GET` |
| Remote AI | `/v1/ai/jobs/{id}` | `GET` |
| Remote AI | `/v1/ai/jobs/{id}/progress` | `POST` |
| Remote AI | `/v1/ai/jobs/{id}/complete` | `POST` |
| Remote AI | `/v1/ai/jobs/{id}/cancel` | `POST` |

*(Exactly 20 `.route(...)` registrations in `crates/ticklite-sync-server/src/lib.rs`, with multi-method `snapshot`, `reports`, `blobs/{sha256}`, and `share/items` totaling 25 HTTP handlers.)*

---

## 6. Tauri IPC Command Registry (172 Commands)

Registered in `generate_handler![]` in `src-tauri/src/lib.rs`:

- **Tasks, lists, tags & smart views (25):** `get_sidebar_counts`, `query_smart_view`, `get_item_detail`, `preview_quick_add`, `quick_add_item`, `upsert_item`, `toggle_complete`, `move_to_trash`, `set_item_status`, `set_item_due`, `toggle_item_pin`, `move_item_to_list`, `set_item_tags`, `convert_item_kind`, `list_subtasks_tree`, `create_subtask`, `link_parent_item`, `duplicate_item`, `bulk_update_items`, `create_list`, `save_list_full`, `delete_list`, `create_tag`, `reorder_tags`, `toggle_tag_pin`.
- **Checklists, activity, templates, filters (14):** `toggle_checklist_item`, `add_checklist_item`, `delete_checklist_item`, `set_checklist_reminder`, `list_item_activity`, `list_task_templates`, `save_task_template`, `create_template_from_item`, `delete_task_template`, `instantiate_template`, `list_custom_filters`, `save_custom_filter`, `delete_custom_filter`, `snooze_reminder`.
- **Attachments & search (10):** `attach_file_to_item`, `attach_clipboard_image`, `delete_attachment`, `get_attachment_preview`, `open_attachment`, `get_search_history`, `add_search_history`, `clear_search_history`, `search_fts`, `search_advanced`.
- **Views, dates & system links (6):** `get_view_prefs`, `set_view_prefs`, `get_date_presets`, `save_date_presets`, `open_external_url`, `open_local_path`.
- **Export, Obsidian & cloud share (8):** `export_item_markdown`, `export_view_markdown`, `export_item_to_obsidian`, `sync_obsidian_vault_now`, `get_vps_blob_quota`, `share_item_markdown_cloud`, `list_cloud_shares`, `revoke_cloud_share`.
- **Notifications, sound & system media (9):** `test_notification`, `take_pending_toasts`, `hide_toast_overlay`, `pick_custom_ringtone`, `read_custom_ringtone_data_url`, `get_system_media_snapshot`, `control_system_media`, `pause_external_media`, `resume_external_media`.
- **Focus / Pomodoro & calendar (8):** `list_focus_log`, `add_manual_focus_record`, `delete_focus_record`, `update_focus_config`, `get_focus_snapshot`, `focus_action`, `query_calendar_range`, `import_focus_history_file`.
- **Habits (10):** `list_habits`, `toggle_habit_today`, `toggle_habit_date`, `set_habit_checkin_value`, `save_habit_full`, `archive_habit`, `delete_habit`, `get_habit_month_detail`, `upsert_habit_journal`, `export_habit_markdown`.
- **Statistics (4):** `get_statistics_bundle`, `export_statistics_markdown`, `save_and_sync_statistics_report`, `list_statistics_reports`.
- **Settings, diagnostics, icon & App Lock (15):** `get_app_prefs`, `save_app_prefs`, `set_app_icon`, `log_client_event`, `get_diag_log`, `get_diag_errors`, `get_diag_log_path`, `clear_diag_log`, `export_settings_bundle`, `preview_settings_bundle`, `import_settings_bundle`, `get_runtime_paths`, `set_app_lock_pin`, `has_app_lock_pin`, `verify_app_lock_pin`.
- **Integrations & migration (12):** `list_integrations`, `save_integration_connection`, `delete_integration_connection`, `list_external_calendar_events`, `start_integration_oauth`, `sync_integration_now`, `import_portable_vault`, `export_portable_ndjson`, `export_markdown_vault`, `detect_ticktick_desktop_db`, `import_ticktick_desktop_db`, `import_ticktick_csv`.
- **Sync & accounts (10):** `push_full_snapshot`, `pull_full_snapshot`, `get_sync_config`, `get_sync_pairing_uri`, `save_sync_config`, `login_sync_account`, `get_sync_account_me`, `logout_sync_account`, `drain_native_pending_actions`, `trigger_sync_now`.
- **Telegram (4):** `get_telegram_prefs`, `save_telegram_prefs`, `test_telegram_notification`, `detect_local_telegram_config`.
- **Windows, Window Groups & Mini-Dock (25):** `open_popout_window`, `update_popout_target`, `window_control_action`, `is_window_maximized`, `get_platform_capabilities`, `toggle_window_pin`, `toggle_window_pin_smart`, `pin_window_group`, `show_and_recenter_window_dock`, `list_desktop_windows`, `list_window_groups`, `get_window_groups_status`, `save_window_group`, `reorder_window_groups`, `delete_window_group`, `capture_window_group`, `toggle_window_group`, `update_window_group_layout`, `pick_window_for_group`, `open_window_group_editor`, `resize_window_dock`, `save_window_dock_pos`, `set_window_dock_visible`, `toggle_window_in_group`, `quick_create_group_for_window`.
- **MCP & AI agent (12):** `get_mcp_status`, `set_entity_ai_protected`, `ai_remote_worker_status`, `ai_list_models`, `ai_register_mcp`, `ai_register_claude_mcp`, `ai_propose_changes` *(supports `run_id`)*, `ai_apply_proposal`, `ai_rollback_run`, `ai_list_runs`, `ai_cancel_run`, `ai_launch_tui`.

---

## 7. CLI (`ticklite-cli`, 20 Commands)

Source: `crates/ticklite-cli/src/main.rs`. Defaults to the local `ticklite.db` when `--db` is omitted.

1. `mcp-stdio` (`--read-write | --allow-write`)
2. `overview` (`--format json|md`)
3. `view <kind>` (`--uid`, `--limit`, `--format json|md`)
4. `lists` (`--format json|md`)
5. `tags` (`--format json|md`)
6. `item <uid>` (`--format json|md`)
7. `calendar` (`--from`, `--to`)
8. `habits`
9. `focus`
10. `import <entities.ndjson>`
11. `import-desktop-db <TickTick.db>`
12. `export <out.ndjson>`
13. `export-vault <out_dir>`
14. `search <query>` (`--all`)
15. `eval-recurrence` (stdin JSON)
16. `eval-smart-date` (stdin text)
17. `export-snapshot-gz <out.json.gz>` *(implemented, not yet listed in `print_help()`)*
18. `import-snapshot-gz <in.json.gz>` *(implemented, not yet listed in `print_help()`)*
19. `import-focus-json <focus_history.json>` *(implemented, not yet listed in `print_help()`)*
20. `stats` (`--period`, `--from`, `--to`, `--format json|md`)

---

## 8. MCP Server (`mcp-stdio` + `mcp_http`)

- **Local HTTP endpoint (`src-tauri/src/mcp_http.rs`):** `http://127.0.0.1:<port>/mcp` (default `38451`), `GET /health`, optional Bearer auth, thread-safe `spawn_blocking` over shared `Arc<Mutex<Database>>`, emits `items:changed` on mutations.
- **17 tools (`crates/ticklite-core/src/mcp.rs`):**
  - *Read (11):* `get_overview`, `query_view`, `list_lists_and_sections`, `list_tags`, `list_filters`, `get_item_detail`, `query_calendar`, `list_habits`, `get_focus_stats`, `search_items`, `list_window_groups`.
  - *Write (6, only when `allow_write = true`):* `create_item`, `update_item`, `complete_item`, `manage_checklist`, `create_subtask`, `set_item_tags`.
- **7 resources:** `ticklite://overview`, `ticklite://view/today`, `ticklite://view/inbox`, `ticklite://lists`, `ticklite://tags`, `ticklite://habits`, `ticklite://focus`.

---

## 9. Built-in AI Agent & Safety Model

### Providers (`src-tauri/src/ai_runner.rs` — 7)
1. `agy_cli` — Antigravity CLI.
2. `claude_code` — Claude Code CLI (`detect_claude_binary`).
3. `custom_cli` — custom CLI binary (tracks PID in `ACTIVE_AI_PIDS` for cancellation via `ai_cancel_run`).
4. `openai_compat` — OpenAI and compatible endpoints (incl. DeepSeek).
5. `anthropic` — Anthropic Messages API.
6. `gemini` — Google Gemini API.
7. `ollama` — local Ollama.

### `AiChangeSet` Safety Protocol (`crates/ticklite-core/src/ai.rs`)
- **25 allow-listed ops:** `create_task`, `create_subtask`, `update_task`, `move_task`, `set_priority`, `pin_task`, `set_schedule`, `batch_reschedule`, `add_tag`, `remove_tag`, `split_checklist`, `set_checklist`, `complete_task`, `reopen_task`, `cancel_task`, `create_list`, `create_section`, `create_tag`, `pin_tag`, `create_habit`, `update_habit`, `checkin_habit`, `update_focus_config`, `create_filter`, `create_template`.
- **Core Delete Ban (11 blocked ops):** `delete`, `delete_task`, `trash`, `purge`, `remove_task`, `bulk_delete`, `wipe`, `delete_list`, `delete_tag`, `delete_section`, `delete_habit`.
- **`ai_protected` Shield:** enforced on task, parent, source/target lists, and tags.
- **Undo & run control:** preview diff (`preview_changeset`), pre-change snapshots in `agent_run_snapshots`, full rollback `ai_rollback_run`, client `run_id` for progress and cancellation (`ai_cancel_run`).
- **Screen-aware context:** tailored payload for `task`, `overdue`, `list`, `tag`, `calendar`, `pomodoro`, `habits`, `statistics`.
- **Remote CLI Worker (Android → PC):** phone posts job to VPS (`/v1/ai/jobs`); Desktop claims (`/v1/ai/jobs/claim`), executes via local CLI, and streams progress back.

---

## 10. Desktop (Windows) & Android (Kotlin) Details

### Windows Desktop (`src-tauri/src/desktop.rs`, `runtime_engine.rs`)
- **Tray lifecycle:** closing the window destroys WebView2 while reminders, Pomodoro, Obsidian auto-sync, and Remote AI Worker remain active.
- **Global hotkeys:** `Ctrl+Alt+O` (open), `Ctrl+Alt+A` (quick add), `Ctrl+Alt+P` (Pomodoro start/pause), `Ctrl+Alt+L` (App Lock PIN), dynamic Window Group hotkeys, `F12` (Popout).
- **Icons:** `icon.ico` with 8 frames (`16..256 px`), crisp `128px` / `32px` Win32 `HICON` handles with cleanup, matching Android's round launcher icon.
- **Per-monitor DPI & focus:** `clamp_bounds_to_monitors` handles `scale_hint` and physical `min_w`/`min_h`; `window_control_action("focus")` brings windows to front; `resize_window_dock` supports up to `360.0` height for `.dock-menu`.
- **Single sound source:** `dispatch_platform_notification` returns `bool` (`native_played`), events emit `play_sound` to prevent duplicate chimes.
- **Autostart:** `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` with `--autostart`.

### Android (`src-tauri/gen/android/app/src/main/java/app/ticklite/client/`)
- **14 hand-authored Kotlin classes:**
  1. `MainActivity.kt` — `TickLiteAndroid` JS bridge, off-main-thread SQLite read/init, intent/shortcut handling, permissions & notification channels, Share text export.
  2. `NativeDbExecutor.kt` — dedicated single-threaded SQLite executor.
  3. `ReminderScheduler.kt` — `AlarmManager` scheduling, notification channels, RU/EN strings.
  4. `ReminderAlarmReceiver.kt` — exact alarm receiver.
  5. `ReminderActionReceiver.kt` — notification shade actions (`goAsync()` + transactional insert into `native_pending_actions`).
  6. `BackgroundReminderWorker.kt` — lightweight bounded delta pull (`limit=50`) without mutating `sync_last_seq`, checks local reminders, and updates widgets during Doze; full HLC sync runs in the Rust engine while the app is open.
  7. `BootReceiver.kt` — restores alarms after reboot.
  8. `TodayWidgetProvider.kt` — Today widget filtering hidden lists.
  9. `FocusWidgetProvider.kt` — Pomodoro widget (native `<Chronometer>`).
  10. `QuickBallService.kt` — floating quick-capture ball (FGS, rotation handling).
  11. `QuickAddTileService.kt` — Quick Settings tile.
  12. `ProcessTextActivity.kt` — turn selected text in any app into a task.
  13. `ShortcutDispatchActivity.kt` — launcher shortcut & widget tap dispatcher.
  14. `ShortcutManagerHelper.kt` — dynamic app-icon long-press shortcuts.
- **Localization resources:** `res/values/strings.xml` (RU) and `res/values-en/strings.xml` (EN).
- **`content://` URI access:** `tauri-plugin-fs` (`2`) in `src-tauri/src/lib.rs` (`read_path_or_uri_bytes` / `write_path_or_uri_bytes`) with magic-byte extension detection for custom ringtones.

---

## 11. Integrations, Import & Export
- **TickTick migration:** direct SQLite DB import (`detect_ticktick_desktop_db`, `import_ticktick_desktop_db` — 17 tables) + CSV import (`import_ticktick_csv`).
- **Sync & Backup resilience (`v0.7.0`):** per-field `sync_item_field_hlc` LWW convergence for partial `Patch` ops, snapshot `x-base-seq` header boundary protection, full `.tlbackup` (`TLBK0001`) backup archive with blobs, and SQLite Online Backup API before auto-updates.
- **Portable Vault v2:** NDJSON (`import_portable_vault`, `export_portable_ndjson`), Markdown tree (`export_markdown_vault`), gzip snapshots (`export-snapshot-gz` / `import-snapshot-gz`).
- **Obsidian:** manual export (`export_item_to_obsidian`) & background two-way sync (`poll_obsidian_sync_tick`).
- **Telegram:** bot notifications (`telegram.rs`, `detect_local_telegram_config`).
- **Calendars:** Google Calendar (read-only / two-way), Outlook Calendar, ICS (`integrations.rs`).

---

## 12. Diagnostics & Known Limitations
- **Diagnostics & updates (`src-tauri/src/diag.rs`, `src-tauri/src/updater.rs`):** `ticklite-diag.jsonl` and `ticklite-errors.jsonl` (exposed via `get_diag_log`, `get_diag_errors`, `get_diag_log_path`, `clear_diag_log`), plus in-app GitHub Releases auto-updater (`check_app_update`, `download_and_install_update` with `SHA256SUMS.txt` verification) and isolated Demo Mode (`get_demo_mode_status`, `toggle_demo_mode`, `reset_demo_mode`).
- **Known limitations:**
  - `BackgroundReminderWorker.kt` performs only a lightweight bounded reminder pull (`limit=50`) without advancing `sync_last_seq` during Doze; full HLC sync runs in the Rust engine when the app opens.
  - System media controls (`media_control.rs`) and floating `WindowDock` are Windows Desktop only.
  - Completing recurring tasks from a native Android notification queues into `native_pending_actions` and recalculates `repeat_rrule` on the next `drain_native_pending_actions` call in Rust.
  - CLI subcommands `export-snapshot-gz`, `import-snapshot-gz`, and `import-focus-json` work in `main.rs` but are not yet listed in `print_help()`.
  - Mobile-to-PC CLI Relay requires the Desktop client running with VPS access and an installed CLI or API key.
