**🇬🇧 English** | [🇷🇺 Русский](ru/MIGRATION_TICKTICK.md) | [← README.md](../README.md)

# Migrating from TickTick to TickLite (Full Data Transfer)

TickLite supports **three migration methods**. **Method 1** (direct import of the Desktop client's local `TickTick.db`) is strongly recommended because it preserves the **complete metadata graph**, including attachments, habits, habit journals, Pomodoro history, custom filters, task templates, and search history.

---

## Comparison of Migration Methods

| Data Layer | Method 1: `TickTick.db` (Recommended) | Method 2: Web CSV | Method 3: Focus JSON |
|---|:---:|:---:|:---:|
| Lists & project folders (`ProjectGroup` / `Project`) | Yes | Partial | No |
| Sections / Kanban columns (`Column`) | Yes | No | No |
| Tasks, notes, subtasks, priorities, tags | Yes | Yes | No |
| Checklists & item statuses / reminders | Yes | Partial | No |
| Recurrence rules (`RRULE` / `ERULE`) & exact timestamps | Yes | Partial | No |
| Attachments (`Attachment`) | Yes (metadata + paths) | No | No |
| Habits, sections, check-ins & journals | Yes | No | No |
| Pomodoro summaries & focus logs (`PomodoroSummary` / `Pomodoro`) | Yes | No | Yes (full export) |
| Task templates, custom filters & search history | Yes | No | No |

---

## Method 1 (Recommended): Direct `TickTick.db` Import

### 1. Locate and Copy `TickTick.db`
On Windows, the TickTick Desktop client typically stores its SQLite database at:
```text
%APPDATA%\TickTick\TickTick.db
```
*(or inside an account subfolder under `%LOCALAPPDATA%\TickTick\` / `%APPDATA%\TickTick\`).*

> **Important:** **fully close TickTick** (including the system tray icon) and **copy** `TickTick.db` to a temporary folder before importing. Work on the copy to keep the original untouched (TickLite also reads the source safely without mutating it).

### 2. Import (UI or CLI)

**Option A — One-Click UI:**
1. Open the **Onboarding Wizard (Step 3)** or **Settings → Integrations & Import**.
2. Click **Auto-detect TickTick.db** (`detect_ticktick_desktop_db`) or browse to your copied file.
3. Click **Import**. TickLite refreshes lists, counts, habits, focus statistics, and rebuilds `reminder_queue` automatically.

**Option B — Via `ticklite-cli`:**
```powershell
.\target\release\ticklite-cli.exe import-desktop-db "C:\path\to\copy\TickTick.db"
```
*(when `--db` is omitted, data imports into `%LOCALAPPDATA%\app.ticklite.client\ticklite.db`)*

### Imported Tables (17 Source Tables in `TickTick.db`)
Handled in `crates/ticklite-core/src/vault.rs`:
1. `ProjectGroupModel` — project folders
2. `ProjectModel` — task and note lists (colors, `viewMode`, order, `Isinbox`, `Ishide`, archived)
3. `ColumnModel` — sections / Kanban columns
4. `TagModel` — hierarchical tags (parent, color, sort order)
5. `TaskModel` — tasks and notes (title, `desc`, `content`, dates, `isAllDay`, `timeZone`, `repeatFlag`, priority, status, pin, `childrenString`, `parentId`)
6. `TaskDetailItemModel` — checklist items, completion times, snooze
7. `TaskReminderModel` — reminders
8. `AttachmentModel` — attachment metadata and local paths
9. `PomodoroSummaryModel` — cumulative Pomodoro summaries per task
10. `PomodoroModel` — individual focus sessions (accounting for pauses)
11. `PomoTask` — links between focus sessions and tasks
12. `TaskTemplateModel` — task templates
13. `FilterModel` — custom filters
14. `SearchHistoryModel` — search history
15. `HabitSectionModel` — habit sections
16. `HabitModel` — habit definitions (goal, step, unit, `RepeatRule`, reminders, color, icon)
17. `HabitCheckInModel` & `HabitRecordModel` — full check-in history and habit journal

*(Also supports older simplified `TickTick.db` schemas and resilient `NULL` handling.)*

---

## Method 2: Official CSV Backup (Web / No Desktop Client)

1. In TickTick Web, open **Settings → Import & Backup → Generate Backup (CSV)**.
2. In TickLite, open **Settings → Integrations & Import → Import TickTick CSV** (`import_ticktick_csv`).
3. Select the downloaded `.csv`. Existing tasks are preserved (safe merge mode).

> **Limitation:** TickTick's CSV format excludes habits, attachments, Pomodoro logs, templates, and custom filters. For a lossless transfer, install TickTick Desktop briefly, let it sync, and use Method 1.

---

## Method 3: Focus / Pomodoro History Import (JSON)

If you have a JSON export of Pomodoro sessions:
- **UI:** `Settings → Integrations & Import` → **Import focus history (JSON)** (`import_focus_history_file`).
- **CLI:**
  ```powershell
  .\target\release\ticklite-cli.exe import-focus-json "C:\path\to\focus_history.json"
  ```
Correctly handles `pauseDuration`, skips duplicates idempotently, and recalculates `focus_stats_baseline` without double-counting.

---

## Transferring Your Migrated Database to Android

### Option A — Via Your VPS Sync Server (Recommended)
1. On **Desktop** (after importing), open **Settings → Integrations & Import → VPS Sync** and click **Push Full Snapshot**.
2. On **Android**, sign in to the same account (or scan the Desktop QR code) — cold sign-in automatically downloads the snapshot (`Pull Full Snapshot`).

### Option B — Fully Offline (No VPS)
```powershell
# Export compressed full snapshot on Desktop
.\target\release\ticklite-cli.exe export-snapshot-gz ".\ticklite_backup.json.gz"

# Import snapshot on another device / installation
.\target\release\ticklite-cli.exe import-snapshot-gz ".\ticklite_backup.json.gz"
```

---

## Post-Migration Verification Checklist
- [ ] Task counts match in **Today**, **Inbox**, and key lists.
- [ ] Subtasks and checklists render properly.
- [ ] Recurring tasks preserved `RRULE` / `ERULE` rules.
- [ ] **Habits** tab shows all active habits, streaks, and past check-ins.
- [ ] **Statistics** tab reflects historical Pomodoro sessions and focus minutes.
- [ ] After `Push Full Snapshot` + `Pull`, Desktop and Android match.
- [ ] You saved an offline backup via `export-snapshot-gz` or `export-vault` (Markdown).
