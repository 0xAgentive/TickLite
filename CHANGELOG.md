# Changelog

All notable changes to **TickLite** are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.7.1] - 2026-12-26

### Fixed
- **Atomic Native Action Drain & Post-Sync Reporting (`src-tauri/src/lib.rs`, `db.rs`, `App.svelte`):** wrapped each `native_pending_actions` claim+mutation in `BEGIN IMMEDIATE` to eliminate concurrent double-rollover races on recurring tasks, awaited `drainNativePendingActions()` before resume sync (with `console.warn` on error), treated unparseable `created_at` timestamps as stale (`unwrap_or(true)`), guarded deferred `cancel` to `status == 'open'`, logged follow-up sync errors via `diag::log_err`, merged follow-up `SyncRunReport` counters, and emitted `items:changed("native_actions")`.
- **Android Background Reminder Durability & Partial-Patch Safety (`BackgroundReminderWorker.kt`, `ReminderScheduler.kt`, `ReminderActionReceiver.kt`):** added synchronous `SharedPreferences.commit()` ordering (metadata committed BEFORE SQLite `reminder_queue`/`bg_reminder_last_seq`), full per-page `stagedMeta` cache preserving `reminders`/`title`/`list_uid`/`all_day` across partial `Patch` ops for unsynced PC items, `op_kind == "delete"` check before field filtering, structured diagnostic logs for non-2xx HTTP / corrupt JSON / list lookup failures, automatic `BG_META_PREFS` pruning & logout wipe, and SQL-level `LIMIT` orphan filtering so stale rows cannot starve active reminders.

## [0.7.0] - 2026-12-26

### Added
- **Full `.tlbackup` Archive & SQLite Backup API (`BL-163`):** added `TLBK0001` full backup export/restore archive bundling database + blob attachments with atomic safety, switched pre-update Desktop DB backup to SQLite Online Backup API, and updated Portable Vault v2 UI copy with importer field parity.
- **Global FTS Search UX Overhaul (`BL-155`):** upgraded `CommandPalette` with compact details toggle, persistent search session + `"← Back to search"` button in `DetailPane`, `searchSeq` race guard, and clear loading/error/empty states.

### Fixed
- **Offline 2-Replica Sync Convergence (`BL-157`, `BL-160`):** replaced single entity-level HLC overwrite with per-field `sync_item_field_hlc` LWW convergence for partial `Patch` ops; closed peer replay gaps for `reorder_item` `sort_order`, attachment deletion, and AI rollback tombstones.
- **Snapshot `base_seq` Boundary Skip (`BL-158`):** synced snapshot upload/download with explicit `x-base-seq` metadata on `ticklite-sync-server` and clients so newly paired devices never silently skip concurrent ops.
- **Android Notification Complete & Background Worker (`BL-159`):** routed `ACTION_COMPLETE_TASK` in `ReminderActionReceiver.kt` and `TodayWidgetProvider.kt` through `native_pending_actions` so recurrence (`RRULE`) and `op_log` sync are preserved; fixed `BackgroundReminderWorker.kt` to query `?since_seq=` with a `has_more` pagination loop using local-only `bg_reminder_last_seq` plus delete/clear/patch parity.
- **Non-Schedule Reminder Preservation (`BL-161`):** prevented non-schedule edits from re-triggering already-fired reminders or clearing active Android snooze states.
- **Draft Preservation & UID Guards (`BL-156`):** preserved Quick-Add and detached `DetailPane` drafts on save failure with idempotent retry tracking (`sentDrafts` snapshot capture) and guarded async `DetailPane` writes by active UID.
- **Pomodoro ↔ Stopwatch Mode-Switch Guard (`BL-162`):** gated `Pomodoro ↔ Stopwatch` transitions behind the `Save / Discard / Cancel` confirmation modal with responsive width (`min(490px, calc(100vw - 24px))`).
- **Kanban Mobile Open & >200-Item Pagination (`BL-164`):** wired `onOpenCompactDetail` for mobile/compact Kanban cards, lifted `.load-err-banner` and `.load-more-wrap` in `TaskList`, and wrapped `.compact-header` on narrow viewports.
- **MCP `update_item` Time-Block Preservation (`BL-165`):** preserved `start_at..due_at` intervals during non-schedule MCP `update_item` edits.
- **Mobile Header Title & Bulk Bar (`BL-153`, `BL-154`):** added `ResizeObserver` `hideMobileTitle` guard so `"Сегодня"` is never crushed to a single letter on `360px` screens, and redesigned mobile multi-select `.bulk-bar` with larger touch targets and zero nav/FAB collisions.

## [0.6.0] - 2026-12-24

### Added
- **Unified App-Level Back/Forward Navigation (`BL-148`):** elevated navigation history to `NavHistoryEntry` stack in `store.svelte.ts` capturing views, lists, tags, and tasks; added crisp pill button groups (`arrow-left` / `arrow-right` registered in `Icon.svelte`) in both `DetailPane` and `TaskList` headers, plus `Alt+Left/Right`, mouse `XButton1/2`, and Android Back support.
- **Recent Custom Reminder Offsets (`BL-149`):** persists the last 3 user-defined reminder offsets (LRU, deduped, forgettable via `×`) via `recent_custom_reminders` across Rust, TypeScript, and VPS sync; widened `.rem-pop` to `204px` with balanced padding.
- **Sync Interval Selector in Settings (`BL-151`):** exposed `sync_interval_mode` (`on_change`, `1m`, `5m`, `15m`, `30m`, `manual_only`) in `Settings → Integrations` on both Desktop and Mobile (gating periodic mobile sync to `visibilityState === "visible"`).

### Fixed
- **Windows Explorer Path Quoting (`BL-144`):** fixed `open_local_path` via `normalize_windows_explorer_path` + `CommandExt::raw_arg` (`/select,"<norm>"` for files, `"<norm>"` for folders) so paths with spaces, Cyrillic, and `\\?\` prefixes no longer fall back to Documents.
- **Global Reload Shortcut Guard (`BL-145`):** disabled `browserAcceleratorKeys` in `tauri.conf.json` and all `WebviewWindowBuilder` sites plus a capture-phase `keydown` guard in `App.svelte` blocking `F5`, `Ctrl/Meta+R`, `Ctrl/Meta+Shift+R`, and Russian `Ctrl+К` across every window so Pink Noise and timers are never interrupted.
- **Pomodoro `auto_break` Reliability (`BL-146`):** clamped timer durations `>= 1`, honored `auto_break`/`auto_pomo` in `restore_runtime_state`, hydrated `FocusSettingsModal` draft with `untrack` only on open transition, recomputed `snap_opt` after `db.record_focus_session`, reloaded `focus_config` after sync pulls (`focus -> db` lock order), and wired `pomo_break_done` action to `start_focus`.
- **Stale Pomodoro Toast Replay & Reminder/Telegram Delivery Audit (`BL-152`):** added 90s TTL and `pomo*` superseding in both `desktop.rs` (`TOAST_OVERLAY_READY`, `prune_toast_queue`, clear on hide, reset on destroy) and `ToastOverlayWindow.svelte` (`isFreshToast`, `collapsePomoToasts`); added 10-min Telegram proxy route cache (`PREFER_PROXY_UNTIL`, 4s direct timeout), sequential batch delivery (`PomoEnd` before `BreakStart`), 60s reminder dedup, localized durations, and secret-free trace logging; normalized `+00:00`→`Z` and auto-expired >48h pending reminders in `poll_due_reminders`; anchored `all_day` + `PT0S`/negative offsets to `09:00` local in `recurrence.rs` and `BackgroundReminderWorker.kt`; added `INSERT OR IGNORE INTO items` and an explicit ISO-8601 duration parser on Android.
- **Mobile Popover Overflow Audit & Scrims (`BL-147`):** added `viewportClamp` Svelte action, mobile `.mob-pop-scrim`/`.mob-menu-scrim` (incl. `ViewSortMenu` and `ViewOptionsMenu`), and `min(..., calc(100vw - 16/20px))` bounds across pickers, menus, and modals (`0` overflow at `411×915`).
- **Settings UX/UI Overhaul (`BL-150`):** fixed clipped Theme Palette (`flex-shrink: 0` on `.st-scroll > *` and `.ag-theme-panel`), removed noisy hex subtitle copy, injected dynamic runtime version (`__APP_VERSION__` + `getVersion()`), and unified every checkbox across all 10 tabs to `p5-switch` with `flex-wrap: nowrap`.
- **Zero-Jump Mobile Auto-Sync (`BL-151`):** restricted `.pull-sync-bar` strictly to manual pull gestures (`pullDistance > 8`) and added a spinning `.sync-hdr-btn` in the `TaskList` header.

## [0.5.0] - 2026-12-24

### Added
- **Unified Full Drag-and-Drop (`BL-138`):** real `sort_order` persistence via `reorder_item` command (with cycle guard, `op_log` sync, and recursive `list_uid` inheritance), Desktop HTML5 drag-and-drop reordering and cross-group/subtask nesting (`before` / `after` / `inside`), plus Mobile long-press drag reorder/group-drag with haptic pickup and tap-to-context-menu preserved.
- **Any-File Drag-and-Drop Attachments (`BL-139`):** drop `PDF`, `DOCX`, `ZIP`, `JSON`, `TXT`, `MD`, or image files directly from the OS onto `DetailPane` with a flicker-free `dragDepth` overlay banner and 10 MB pre-encode guard.
- **Inline Copy Buttons Beside Links & Paths (`BL-136`):** compact copy-to-clipboard button beside every parsed URL and local path in Notes Read mode, subtask rows, and metadata link chips.
- **Clickable Metadata Navigation (`BL-140`):** split List and Tag pills in `DetailPane` so primary click navigates directly to the List or Tag view (including popout → main routing via `nav:open_view`), while `▾` / `×` preserve move/remove actions.
- **Redesigned Public Share Page & Scoped Attachments (`BL-143`):** Obsidian Neon `/s/{token}` public shares with inline Markdown rendering (`**bold**`, `` `code` ``, `[label](url)`, bare URLs), metadata pills, human dates, XSS escaping, schema migration (`attachments_json`), and token-scoped previewable/downloadable attachments (`GET /s/{token}/attachments/{att_id}`).

### Fixed
- **Subtask Tree Anchoring (`BL-132`):** ancestor-aware tree fallback walks past hidden/completed intermediate parents so nested subtasks never appear detached standalone, adding a subtle `↳ parent` context badge.
- **Checkmark Clipping & AI Checkbox Consistency (`BL-133`):** fixed `.chk-mini` padding clipping, centered bold `.tl-chk-svg` checkmarks across lists, subtasks, checklists, and replaced native AI checkboxes with styled `.ai-chk-box` (`>= 44px` hit target on mobile).
- **Attachment Image Previews & Long Filenames (`BL-134`):** auto-fetches image previews in `DetailPane` with magic-byte MIME sniffing on VPS fallback, enlarges thumbnails (`80×56`), and truncates long filenames cleanly with zero overflow.
- **False Closed Group Highlighting in `WindowDock` (`BL-135`):** tightened `compute_window_groups_status` so closed/partial single-window groups no longer falsely light up as `"hidden"`, replacing loud amber styling with muted neutral chrome and `open/total` tooltips.
- **Clean Focus & Menu Shadows (`BL-137`):** removed rectangular browser focus outlines on `div[tabindex="-1"]`, `.ctx-menu`, `.dock-menu`, and `.hairline-panel`, and softened `--specular-shadow`.
- **Smooth AI Thinking & Inline Actionable Plan (`BL-141`, `BL-142`):** replaced flickering 2-char token bursts with localized stage label + 140ms buffered collapsible reasoning; localized RU/EN diff action labels, filtered no-op diffs, and placed interactive `.ai-chk-box` action chips immediately beneath matching `advisory_markdown` items with `"Other actions (N)"` below.

## [0.4.0] - 2026-12-24

### Added
- **Seamless In-App Auto-Updates (`BL-131`):** GitHub Releases update checker, dismissible update banner, `Settings → About` updater UI with changelog preview, progress bar, SHA-256 verification against `SHA256SUMS.txt`, SQLite WAL checkpoint & pre-update DB backup (`keep last 2`), silent NSIS `/S` or Portable ZIP swap on Windows, and native `FileProvider` + `REQUEST_INSTALL_PACKAGES` APK install on Android.
- **1-Click Isolated Demo Mode (`BL-109`):** dedicated `ticklite-demo.db` portfolio showcase database with synthetic tasks/notes/habits/focus logs/analytics; VPS sync and Remote AI Relay are hard-disabled while active, with 1-click Exit & Reset Demo Data.
- **Custom Theme-Styled `DateTimePicker` (`BL-124`) & 7 Pinned Quick Date Presets (`BL-123`):** unified calendar + time + manual `DD.MM.YYYY HH:MM` input replacing intermediate popovers and native OS `datetime-local` popups across ContextMenu, DetailPane, and QuickAdd; all 7 date presets (`Today`, `Evening`, `Tomorrow`, `+7d`, `Time/Date`, `Calendar`, `Clear`) can be pinned to row quick actions.
- **10s Multi-Task Undo Snackbar (`BL-122`):** non-blocking bottom-center Undo stack with visual countdown progress bar, hover-pause on Desktop, and batch `Undo all` when completing tasks (including cascaded subtasks).
- **Cascade Parent Changes (`BL-125`):** synced `cascade_parent_changes` toggle (ON by default) propagating parent due date edits/clears and completion to open child/descendant subtasks with `op_log` sync & batch Undo.
- **Recursive Subtask List Inheritance (`BL-112`):** subtasks automatically inherit parent `list_uid` on creation, reparenting, and parent list moves.
- **Back/Forward Task History (`BL-111`) & Link Copy Buttons (`BL-110`):** browser-style `[← | →]` header history (`Alt+←`/`Alt+→`, mouse `XButton1`/`XButton2`) and compact copy-to-clipboard button beside parsed URLs & local paths.
- **UI Font Selector & Unified Dark Theme Preset Dropdown (`BL-115`):** `Default (Segoe UI) / System UI / Inter / Google Sans` picker and combined built-in + custom profiles `<optgroup>` dropdown in `Settings → Appearance`.
- **Native Android Haptics (`BL-126`):** `VibrationEffect` / `CONFIRM` bridge triggered on completion, swipe threshold, and drag pickup, with `haptic_enabled` & `haptic_intensity` (`Off / Light / Medium / Strong`) + live preview tap in Settings.
- **Analytics Overhaul (`BL-118`):** Y-axis scale & value badges on Day hourly chart (omitting flat zero-task lines), collapsible `All-day / Planned` strip, and tailored `Week` (plan/fact + 7-day habit grid), `Month` (W1–W5 rollups), and `Year` (12-month trend & milestones) views.
- **AI Shield Confirmation Modal, Multi-Select `follow_ups` Refine & Post-Apply Summary Card (`BL-101`, `BL-104`):** secondary confirmation to disable AI Shield, checkbox multi-select follow-ups preserving selected ops, and `"Applied: N op(s)"` card with `Show changes` + row pulse highlight + `Rollback`.

### Fixed
- **Android Relative Reminders & Background Pull (`BL-120`):** canonical UTC `Z` formatting across writers (`reminders_utc_z_v3` migration), SQLite `REPLACE('+00:00','Z')` + `LIMIT 25` in `ReminderScheduler.kt`, `09:00` anchor for negative all-day offsets, `#[cfg(desktop)]` gating of Rust `poll_due_reminders`, and bounded background `pullPendingRemindersLight` in `BackgroundReminderWorker.kt`.
- **Phantom `"Microsoft Edge: TickLite"` SMTC Media Session (`BL-108`):** pure Web Audio API playback in `pinkNoise.svelte.ts` and `sound.ts` (zero `HTMLAudioElement`) plus title/app-id self-filtering in `media_control.rs`.
- **Stopwatch Reset Lockout (`BL-107`) & Idle Pomodoro Badge (`BL-121`):** dedicated `set_mode` transition on Pomodoro tab switch; hidden rail/bottom-nav badge when stopped at `0`.
- **Pomodoro Stop Confirmation & Mid-Tick Task Switch Auto-Save (`BL-119`):** `"Save activity?"` modal (`Continue / Discard / Save & Stop`) and automatic segment logging when switching tasks mid-tick.
- **Window Group Duplicate Rects & Mini-Dock UX (`BL-116`, `BL-117`, `BL-128`):** prevented duplicate HWND claiming and auto-cascaded colliding rects in `desktop.rs`; single-line collapsed Mini-Dock pill, bulk actions, full-button active/hidden fill, and RMB auto-dismiss on `blur`/`onFocusChanged(false)`.
- **Compact `DetailPane`, Collapsible Sections, Attachments & Checkmarks (`BL-102`, `BL-103`, `BL-105`, `BL-113`, `BL-114`, `BL-127`, `BL-129`):** persisted collapse toggles for Subtasks & Checklist, compact priority/pin/meta subtasks, mobile tap-to-edit + long-press drag checklist reorder (removed tiny `↑ ↓ ✎`), `show_title_links` (OFF by default), 4 MB image previews & color-coded file-type cards, unified high-contrast `.tl-chk-svg` checkmarks, merged header Pomo pill (`N · Nm`), single-row metadata + schedule, and tooltip attachment hint.
- **AI Geo-Error Hint & Optional CLI Proxy (`BL-100`) & Mobile AI Dismiss Handle (`BL-106`):** actionable RU/EN hint on `User location is not supported`, optional `cli_proxy_url` in `Settings → AI & MCP`, and large centered top chevron-down swipe handle on Mobile.
- **Performance & Stability Hygiene (`BL-130`):** added `idx_checklist_item_sort` & `idx_focus_sessions_started` indexes, `checkpoint_wal()`, and Android `onPause()` WebView callback.

## [0.3.0] - 2026-12-22

### Added
- **Interactive Day Productivity Dashboard (`BL-093`):** dedicated `Statistics → Overview → Day` dashboard with day stepper (`◀ / date / Today / ▶`), 4 KPI cards with progress bars & deltas vs yesterday/7d avg, 24h combined focus+tasks SVG chart with peak hour highlight & tooltips, clickable activity timeline (`All / Focus / Done / Planned`), list/priority breakdowns, habits status strip, clickable 7-day context sparkline, and action-oriented empty state (Desktop & Mobile, RU/EN).
- **Desktop 24h Time-Blocking Calendar (`BL-099`):** full `Week` and `Day` 24-hour time grid with collapsible All-Day strip, auto-scroll to current/working hour, live red time line, overlap side-by-side lanes, LMB vertical drag zoom on the left time axis (`28–120 px/h`, plus `Ctrl+Wheel`, persisted to `calendar_hour_height`), 15-minute snap drag/cross-day/resize with ghost preview, All-Day ↔ timed drag conversion, and click/drag slot quick-add (while preserving the clean Mobile week/agenda view).
- **Multi-Profile Custom Themes (`BL-098`):** added `custom_theme_profiles` and `active_custom_profile_id` in `AppPrefsDto` with full CRUD in `Settings → Appearance` (save, 1-click apply, update/overwrite, delete) and synced accent-token consistency across UI components (`--accent-text`).
- **Interactive Checklists (`BL-089`):** inline title editing (`Enter`/blur/`Esc`), drag-and-drop reorder on Desktop + ↑/↓ buttons on Mobile backed by `update_checklist_item_title` and `reorder_checklist_items` sync ops, and clickable inline links/Windows paths without duplicating into top title link chips.
- **Expanded Note Focus Mode & Footer Activity Toggle (`BL-097`):** auto-height notes editor (`min-height: 64px`, `max-height: min(42vh, 380px)`, double-click handle reset), in-window expanded reading/editing mode (`max-width: 72ch`, `Esc`), and 1-click footer clock toggle for `show_activity_log`.
- **Bulk Window Group Controls (`BL-092`) & Continuous Popout Attach (`BL-091`):** added `minimize_all_window_groups` and `close_all_windows_except_main` in `WINDOW GROUPS` header; moved `+` button first in popout headers, removed misleading `.wg-hdr-cnt` badge, added multi-group tooltip, and auto-launched continuous click-to-attach pick loop on new group creation.
- **Android Quick Ball Trash Target & Opacity Slider (`BL-087`):** dragging Quick Ball reveals a bottom-center translucent trash dismiss target with highlight & haptic feedback (persisting `mobile_quick_ball = false` to SQLite + WebView callback); added live `20%–100%` opacity slider in Mobile `Settings → More`.
- **Synced AI History (`BL-081`) & Cost-Ordered Models (`BL-082`):** replicated `agent_runs` across devices via `sync_entity_hlc` with `source_device` badge (preserving local snapshots); ordered all AI provider & fallback models cheapest/low-tier first using token-boundary matching.

### Fixed
- **Windows `agy` CLI Hang on User MCP (`BL-080`):** isolated `agy --no-server` under an empty `%TEMP%\ticklite_agy_home` `USERPROFILE` (with auth fallback to default profile), added background `stderr` drain thread, extended `stream-json` step mapping, and reinforced tool-ban system rule.
- **Due-Date Pill & Bidirectional Edit/Read (`BL-083`):** clickable `.due-pill` reschedule popover, `showPicker?.()` date trigger, start/due clamping (`due >= start`), and bidirectional double-click Read ↔ Edit toggle.
- **Bulk Selection & Collapsed Groups (`BL-084`, `BL-095`):** fixed `selectedUids` pruning against all loaded items (`mergedItems` + `subtaskTreeMap`) so collapsed group checkboxes work; added `Ctrl+A`/`Cmd+A` guard, `All` button in `.bulk-bar`, mobile bulk bar positioning, and View Options `Select all tasks`.
- **Subtask Quick-Add Chip & Context Menu Parity (`BL-085`, `BL-090`):** routed "Add subtask" to Quick-Add with removable `↳ parent` chip, auto-expanded parent on create, deduplicated list/view chips, fixed subtask context-menu refresh target (`refreshUid`), and lazy-loaded parent candidates even in popout windows.
- **Pomodoro Controls & Focus Transitions (`BL-086`, `BL-088`, `BL-094`):** centered mode toggle, container-query compact ring sizing, unified `--accent-text` controls; `start_focus` now forces `FocusPhase::Focus` from `ShortBreak`/`LongBreak`, and `skip_break` immediately starts focus (`running = true`) regardless of `auto_pomo`.
- **Today `200+` Completed Archive Overflow (`BL-096`):** scoped `SmartView::Today` with `include_completed = true` strictly to items due or completed today so historical archives never drown the Today view or diverge from sidebar counts.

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
