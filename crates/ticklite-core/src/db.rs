use anyhow::{Context, Result};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, Utc};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;
use ticklite_sync_proto::{HlcTimestamp, OpKind, SyncOp};
use uuid::Uuid;

use crate::focus::FocusConfig;
use crate::models::*;
use crate::recurrence::{from_civil_in_tz, next_occurrence, parse_tz};

pub fn parse_rfc3339_ms(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|dt| dt.timestamp_millis())
}

pub const LOCAL_ONLY_SETTINGS_KEYS: &[&str] = &[
    "device_id",
    "sync_endpoint",
    "sync_token",
    "sync_last_seq",
    "bg_reminder_last_seq",
    "vault_attachments_root",
    "telegram_prefs",
    "window_dock_pos",
    "app_lock_hash",
    "synced_blob_shas",
    "synced_stats_report_ids",
    "focus_runtime_state",
    "focus_runtime_remote_v1",
];

fn is_local_only_setting_key(key: &str) -> bool {
    LOCAL_ONLY_SETTINGS_KEYS.contains(&key)
}

fn is_cli_ai_provider(kind: &str) -> bool {
    matches!(kind, "agy_cli" | "claude_code" | "custom_cli")
}

fn is_cli_only_model(model_id: &str) -> bool {
    let m = model_id.trim();
    m.starts_with("gemini-4-")
        || m.starts_with("claude-sonnet-5-")
        || m.starts_with("claude-opus-5-")
}

pub fn normalize_theme_id(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("ticktick-plum") {
        "plum".into()
    } else if raw.trim().is_empty() {
        "obsidian-neon".into()
    } else {
        raw.trim().to_string()
    }
}

pub fn normalize_ai_prefs_for_mobile(prefs: &mut AppPrefsDto) {
    if is_cli_ai_provider(&prefs.ai.provider_kind) {
        prefs.ai.provider_kind = "desktop_relay".into();
    }
    if prefs.ai.provider_kind == "openai_compat"
        && (is_cli_only_model(&prefs.ai.model_id) || prefs.ai.model_id.trim().is_empty())
    {
        prefs.ai.model_id = "gpt-4o-mini".into();
    }
}

pub fn merge_incoming_app_prefs_for_platform(
    local: &AppPrefsDto,
    incoming: &mut AppPrefsDto,
    is_mobile: bool,
) {
    incoming.theme = normalize_theme_id(&incoming.theme);
    if incoming.mcp.bearer_token.trim().is_empty() && !local.mcp.bearer_token.trim().is_empty() {
        incoming.mcp.bearer_token = local.mcp.bearer_token.clone();
    }
    if incoming.ai.api_key.trim().is_empty() && !local.ai.api_key.trim().is_empty() {
        incoming.ai.api_key = local.ai.api_key.clone();
    }
    if incoming.obsidian.vault_dir.trim().is_empty() && !local.obsidian.vault_dir.trim().is_empty() {
        incoming.obsidian.vault_dir = local.obsidian.vault_dir.clone();
    }
    if incoming.obsidian.default_md_export_dir.trim().is_empty()
        && !local.obsidian.default_md_export_dir.trim().is_empty()
    {
        incoming.obsidian.default_md_export_dir = local.obsidian.default_md_export_dir.clone();
    }
    if is_mobile {
        if is_cli_ai_provider(&incoming.ai.provider_kind) {
            if !is_cli_ai_provider(&local.ai.provider_kind)
                && !local.ai.provider_kind.trim().is_empty()
            {
                incoming.ai.provider_kind = local.ai.provider_kind.clone();
                if !local.ai.api_base_url.trim().is_empty() {
                    incoming.ai.api_base_url = local.ai.api_base_url.clone();
                }
                if local.ai.provider_kind == "desktop_relay" {
                    if !local.ai.model_id.trim().is_empty() {
                        incoming.ai.model_id = local.ai.model_id.clone();
                    }
                } else {
                    incoming.ai.model_id = if !local.ai.model_id.trim().is_empty()
                        && !is_cli_only_model(&local.ai.model_id)
                    {
                        local.ai.model_id.clone()
                    } else {
                        "gpt-4o-mini".into()
                    };
                }
            } else {
                incoming.ai.provider_kind = "desktop_relay".into();
            }
        }
        // Preserve mobile-local onboarding flag if already completed locally
        if local.onboarding_completed {
            incoming.onboarding_completed = true;
        }
    } else if is_cli_ai_provider(&local.ai.provider_kind)
        && !is_cli_ai_provider(&incoming.ai.provider_kind)
    {
        incoming.ai.provider_kind = local.ai.provider_kind.clone();
        incoming.ai.model_id = local.ai.model_id.clone();
        incoming.ai.custom_cli_path = local.ai.custom_cli_path.clone();
        incoming.ai.custom_cli_args = local.ai.custom_cli_args.clone();
    }
}

pub fn merge_incoming_app_prefs_preserving_secrets(local: &AppPrefsDto, incoming: &mut AppPrefsDto) {
    merge_incoming_app_prefs_for_platform(local, incoming, cfg!(target_os = "android"));
}

pub fn habit_date_stamp(date: NaiveDate) -> i64 {
    date.format("%Y%m%d").to_string().parse().unwrap_or(0)
}

const ITEM_SUMMARY_SELECT: &str = "
    SELECT i.uid, i.kind, i.status, i.title, i.list_uid,
           COALESCE(i.list_name, (SELECT l2.name FROM lists l2 WHERE l2.uid = i.list_uid)),
           i.section_uid,
           COALESCE(i.section_name, (SELECT s2.name FROM sections s2 WHERE s2.uid = i.section_uid)),
           i.parent_uid, i.priority, i.pinned, i.tags_json,
           i.start_at, i.due_at, i.all_day, i.timezone, i.repeat_rrule,
           (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid) AS chk_total,
           (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid AND c.completed = 1) AS chk_done,
           (SELECT COUNT(*) FROM items sub WHERE sub.parent_uid = i.uid AND sub.status != 'trashed') AS sub_total,
           (SELECT COUNT(*) FROM items sub WHERE sub.parent_uid = i.uid AND sub.status = 'completed') AS sub_done,
           (SELECT COUNT(*) FROM items sub WHERE sub.parent_uid = i.uid AND sub.status = 'open' AND sub.kind != 'note') AS sub_active,
           (SELECT COUNT(*) FROM attachments a WHERE a.item_uid = i.uid) AS att_cnt,
           i.focus_sessions, i.sort_order, i.created_at, i.completed_at,
           COALESCE(i.ai_protected, 0) AS ai_protected,
           i.jedi_box, COALESCE(i.is_green, 0), COALESCE(i.is_project, 0),
           i.defer_until, i.last_rephrased_at, COALESCE(i.repeat_mode, 'calendar'),
           i.folder_uid
    FROM items i
";

fn map_item_summary_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ItemSummaryDto> {
    let prio_i: i32 = r.get(9)?;
    let tags_raw: String = r.get(11)?;
    let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
    let so: Option<i64> = r.get(24)?;
    Ok(ItemSummaryDto {
        uid: r.get(0)?,
        kind: r.get(1)?,
        status: r.get(2)?,
        title: r.get(3)?,
        list_uid: r.get(4)?,
        list_name: r.get(5)?,
        section_uid: r.get(6)?,
        section_name: r.get(7)?,
        parent_uid: r.get(8)?,
        priority: int_to_priority(prio_i).to_string(),
        pinned: r.get::<_, i64>(10)? != 0,
        tags,
        start_at: r.get(12)?,
        due_at: r.get(13)?,
        all_day: r.get::<_, i64>(14)? != 0,
        timezone: r.get(15)?,
        repeat_rrule: r.get(16)?,
        checklist_total: r.get(17)?,
        checklist_done: r.get(18)?,
        subtask_total: r.get(19)?,
        subtask_done: r.get(20)?,
        subtask_active: r.get(21)?,
        attachment_count: r.get(22)?,
        focus_sessions: r.get(23)?,
        sort_order: so.map(|v| v.to_string()),
        created_at: r.get(25)?,
        completed_at: r.get(26)?,
        ai_protected: r.get::<_, i64>(27).unwrap_or(0) != 0,
        jedi_box: r.get(28).unwrap_or(None),
        is_green: r.get::<_, i64>(29).unwrap_or(0) != 0,
        is_project: r.get::<_, i64>(30).unwrap_or(0) != 0,
        defer_until: r.get(31).unwrap_or(None),
        last_rephrased_at: r.get(32).unwrap_or(None),
        repeat_mode: r.get::<_, String>(33).unwrap_or_else(|_| "calendar".into()),
        folder_uid: r.get(34).unwrap_or(None),
    })
}

pub struct Database {
    pub(crate) conn: Connection,
    db_path: PathBuf,
    device_id: String,
    hlc: HlcTimestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpsertItemInput {
    pub uid: Option<String>,
    pub kind: Option<String>,
    pub title: String,
    pub desc: Option<String>,
    pub content: Option<String>,
    pub list_uid: String,
    pub section_uid: Option<String>,
    pub parent_uid: Option<String>,
    pub priority: Option<String>,
    pub pinned: Option<bool>,
    pub tags: Vec<String>,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub all_day: Option<bool>,
    pub timezone: Option<String>,
    pub repeat_rrule: Option<String>,
    pub reminders: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HabitViewDto {
    pub uid: String,
    pub name: String,
    pub section_uid: Option<String>,
    #[serde(default)]
    pub section_name: Option<String>,
    pub goal: f64,
    pub unit: Option<String>,
    pub repeat_rrule: Option<String>,
    pub total_checkins: i64,
    pub status: String,
    pub checked_today: bool,
    pub today_value: f64,
    #[serde(default)]
    pub current_streak: i64,
    #[serde(default)]
    pub last_7_days: Vec<HabitDayDto>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub target_days: Option<i64>,
    #[serde(default)]
    pub auto_journal: bool,
    #[serde(default)]
    pub reminders: Vec<String>,
    #[serde(default)]
    pub encouragement: Option<String>,
    #[serde(default = "default_habit_jedi_kind")]
    pub jedi_kind: String,
    #[serde(default = "default_habit_input_mode")]
    pub input_mode: String,
}

fn default_habit_jedi_kind() -> String {
    "practice".to_string()
}

fn default_habit_input_mode() -> String {
    "boolean".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HabitMonthDetailDto {
    pub habit: HabitViewDto,
    pub year: i32,
    pub month: u32,
    pub monthly_checkins: i64,
    pub monthly_rate_pct: f64,
    pub best_streak: i64,
    pub monthly_volume: f64,
    pub total_volume: f64,
    pub days: Vec<HabitMonthDayDto>,
    pub journal: Vec<HabitJournalEntryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DueReminderDto {
    pub id: i64,
    pub item_uid: String,
    pub title: String,
    pub trigger_at: String,
    #[serde(default)]
    pub desc_preview: Option<String>,
    #[serde(default)]
    pub list_name: Option<String>,
    #[serde(default)]
    pub priority: String,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub is_work_scope: bool,
    #[serde(default)]
    pub checklist: Vec<ChecklistItem>,
    #[serde(default)]
    pub subtasks: Vec<ItemSummaryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncConfigDto {
    pub endpoint_url: String,
    pub device_id: String,
    pub has_token: bool,
    pub last_pulled_seq: i64,
    pub pending_ops: i64,
    #[serde(default)]
    pub account_username: Option<String>,
    #[serde(default)]
    pub account_label: Option<String>,
    #[serde(default)]
    pub tenant_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveIntegrationInput {
    pub id: Option<String>,
    pub provider: String,
    pub account_label: String,
    pub mode: String,
    pub ics_url: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub sync_list_uid: Option<String>,
    #[serde(default)]
    pub default_tags: Vec<String>,
    pub gmail_label: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub struct IntegrationSecretRow {
    pub id: String,
    pub provider: String,
    pub account_label: String,
    pub mode: String,
    pub ics_url: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_at_epoch: Option<i64>,
    pub sync_list_uid: Option<String>,
    pub default_tags: Vec<String>,
    pub gmail_label: Option<String>,
    pub enabled: bool,
}

impl Database {
    pub fn open(path: impl AsRef<Path>, device_id: impl Into<String>) -> Result<Self> {
        let db_path = path.as_ref().to_path_buf();
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(&db_path)?;
        #[cfg(target_os = "android")]
        conn.execute_batch(
            "PRAGMA journal_mode = DELETE;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA cache_size = -4000;
             PRAGMA temp_store = MEMORY;
             PRAGMA mmap_size = 0;
             PRAGMA busy_timeout = 5000;",
        )?;
        #[cfg(not(target_os = "android"))]
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA cache_size = -4000;
             PRAGMA temp_store = MEMORY;
             PRAGMA journal_size_limit = 8388608;
             PRAGMA busy_timeout = 5000;",
        )?;

        let dev = device_id.into();
        let mut db = Self {
            conn,
            db_path: db_path.clone(),
            device_id: dev.clone(),
            hlc: HlcTimestamp::new(Utc::now().timestamp_millis(), 0, dev),
        };
        db.migrate()?;
        #[cfg(not(target_os = "android"))]
        if let Some(wal_meta) = db_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| db_path.with_file_name(format!("{n}-wal")))
            .and_then(|p| std::fs::metadata(p).ok())
        {
            if wal_meta.len() > 4 * 1024 * 1024 {
                let _ = db.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            }
        }
        let has_stat1: bool = db
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'sqlite_stat1')",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            != 0;
        if !has_stat1 {
            let _ = db.conn.execute_batch("ANALYZE;");
        } else {
            let _ = db.conn.execute_batch("PRAGMA optimize;");
        }
        if db.device_id.trim().is_empty() || db.device_id == "auto" {
            let resolved = match db.get_setting("device_id")? {
                Some(existing) if !existing.trim().is_empty() => existing,
                _ => {
                    let generated = format!("dev-{}", Uuid::new_v4().simple());
                    db.set_setting("device_id", &generated)?;
                    generated
                }
            };
            db.device_id = resolved.clone();
            db.hlc.device_id = resolved;
        }
        db.load_or_init_hlc()?;
        if db.get_setting("notif_mode_migrated_v2")?.is_none() {
            let mut prefs = db.get_app_prefs()?;
            if prefs.notifications.mode == "both" {
                prefs.notifications.mode = "smart".into();
                db.save_app_prefs(&prefs)?;
            }
            db.set_setting("notif_mode_migrated_v2", "1")?;
        }
        if db.get_setting("onboarding_migrated_v1")?.is_none() {
            let item_cnt: i64 = db
                .conn
                .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
                .unwrap_or(0);
            let has_sync = db
                .get_setting("sync_endpoint")?
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            if item_cnt > 3 || has_sync {
                let mut prefs = db.get_app_prefs()?;
                if !prefs.onboarding_completed {
                    prefs.onboarding_completed = true;
                    let raw = serde_json::to_string(&prefs)?;
                    db.set_setting("app_prefs_v1", &raw)?;
                }
            }
            db.set_setting("onboarding_migrated_v1", "1")?;
        }
        Ok(db)
    }

    pub fn open_in_memory(device_id: impl Into<String>) -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA cache_size = -4000;",
        )?;
        let dev = device_id.into();
        let db = Self {
            conn,
            db_path: PathBuf::from(":memory:"),
            device_id: dev.clone(),
            hlc: HlcTimestamp::new(Utc::now().timestamp_millis(), 0, dev),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    fn load_or_init_hlc(&mut self) -> Result<()> {
        let saved: Option<(i64, u32)> = self
            .conn
            .query_row(
                "SELECT max_wall_ms, max_counter FROM sync_hlc_state WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((w, c)) = saved {
            self.hlc.wall_ms = self.hlc.wall_ms.max(w);
            if self.hlc.wall_ms == w {
                self.hlc.counter = c;
            }
        }
        Ok(())
    }

    pub fn next_hlc(&mut self) -> HlcTimestamp {
        self.hlc.tick(Utc::now().timestamp_millis())
    }

    pub fn persist_hlc(&self) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync_hlc_state(id, max_wall_ms, max_counter, device_id)
             VALUES (1, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET max_wall_ms = excluded.max_wall_ms, max_counter = excluded.max_counter",
            params![self.hlc.wall_ms, self.hlc.counter, self.device_id],
        )?;
        Ok(())
    }

    fn migrate(&self) -> Result<()> {
        self.conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS lists (
                uid TEXT PRIMARY KEY,
                source TEXT NOT NULL DEFAULT 'ticklite',
                source_id TEXT NOT NULL DEFAULT '',
                name TEXT NOT NULL,
                kind TEXT NOT NULL DEFAULT 'task',
                color TEXT,
                view_mode TEXT,
                archived INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER,
                ai_protected INTEGER NOT NULL DEFAULT 0,
                icon TEXT,
                folder_name TEXT,
                smart_list_visibility TEXT NOT NULL DEFAULT 'all',
                list_role TEXT NOT NULL DEFAULT 'standard',
                is_work_scope INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS sections (
                uid TEXT PRIMARY KEY,
                list_uid TEXT NOT NULL,
                name TEXT NOT NULL,
                sort_order INTEGER
            );

            CREATE TABLE IF NOT EXISTS tags (
                uid TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                label TEXT NOT NULL,
                parent_uid TEXT,
                color TEXT,
                sort_order INTEGER,
                pinned INTEGER NOT NULL DEFAULT 0,
                ai_protected INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS items (
                uid TEXT PRIMARY KEY,
                source TEXT NOT NULL DEFAULT 'ticklite',
                source_id TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL DEFAULT 'task',
                status TEXT NOT NULL DEFAULT 'open',
                title TEXT NOT NULL,
                desc_text TEXT,
                content TEXT,
                content_sha256 TEXT,
                list_uid TEXT NOT NULL,
                list_name TEXT,
                section_uid TEXT,
                section_name TEXT,
                parent_uid TEXT,
                children_uids_json TEXT NOT NULL DEFAULT '[]',
                priority INTEGER NOT NULL DEFAULT 0,
                pinned INTEGER NOT NULL DEFAULT 0,
                tags_text TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                start_at TEXT,
                due_at TEXT,
                due_epoch_ms INTEGER,
                all_day INTEGER NOT NULL DEFAULT 0,
                timezone TEXT,
                repeat_rrule TEXT,
                reminders_json TEXT NOT NULL DEFAULT '[]',
                progress INTEGER,
                focus_sessions INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER,
                created_at TEXT,
                updated_at TEXT,
                completed_at TEXT,
                deleted_at TEXT,
                vault_rel_path TEXT,
                ai_protected INTEGER NOT NULL DEFAULT 0,
                ai_session_id TEXT,
                jedi_box TEXT DEFAULT NULL,
                is_green INTEGER NOT NULL DEFAULT 0,
                is_project INTEGER NOT NULL DEFAULT 0,
                defer_until INTEGER DEFAULT NULL,
                last_rephrased_at INTEGER DEFAULT NULL,
                repeat_mode TEXT NOT NULL DEFAULT 'calendar'
            );

            CREATE INDEX IF NOT EXISTS idx_items_status_list ON items(status, list_uid);
            CREATE INDEX IF NOT EXISTS idx_items_status_due ON items(status, due_at);
            CREATE INDEX IF NOT EXISTS idx_items_parent ON items(parent_uid);
            CREATE INDEX IF NOT EXISTS idx_items_parent_status ON items(parent_uid, status);
            CREATE INDEX IF NOT EXISTS idx_items_status_completed_at ON items(status, completed_at DESC, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_items_status_deleted_at ON items(status, deleted_at DESC, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_items_status_kind ON items(status, kind);
            CREATE INDEX IF NOT EXISTS idx_items_sort ON items(sort_order);

            CREATE TABLE IF NOT EXISTS search_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                query TEXT UNIQUE NOT NULL,
                used_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS checklist_items (
                id TEXT NOT NULL,
                item_uid TEXT NOT NULL,
                title TEXT NOT NULL,
                completed INTEGER NOT NULL DEFAULT 0,
                sort_order INTEGER NOT NULL DEFAULT 0,
                completed_at TEXT,
                reminder_at TEXT,
                PRIMARY KEY (item_uid, id)
            );

            CREATE TABLE IF NOT EXISTS item_tags (
                item_uid TEXT NOT NULL,
                tag_uid TEXT NOT NULL,
                PRIMARY KEY (item_uid, tag_uid)
            );
            CREATE INDEX IF NOT EXISTS idx_item_tags_tag ON item_tags(tag_uid, item_uid);
            CREATE INDEX IF NOT EXISTS idx_checklist_item_completed ON checklist_items(item_uid, completed);

            CREATE TABLE IF NOT EXISTS attachments (
                id TEXT NOT NULL,
                item_uid TEXT NOT NULL,
                ref_id TEXT,
                file_name TEXT,
                file_type TEXT NOT NULL,
                size_bytes INTEGER,
                sha256 TEXT,
                vault_rel_path TEXT,
                available INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (item_uid, id)
            );
            CREATE INDEX IF NOT EXISTS idx_attachments_sha ON attachments(sha256);

            CREATE TABLE IF NOT EXISTS habit_sections (
                uid TEXT PRIMARY KEY,
                raw_name TEXT,
                name TEXT NOT NULL,
                sort_order INTEGER
            );

            CREATE TABLE IF NOT EXISTS habits (
                uid TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                section_uid TEXT,
                habit_type TEXT,
                goal REAL,
                step REAL,
                unit TEXT,
                repeat_rrule TEXT,
                reminders_json TEXT NOT NULL DEFAULT '[]',
                total_checkins INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'active',
                encouragement TEXT,
                created_at TEXT,
                archived_at TEXT,
                icon TEXT,
                color TEXT,
                start_date TEXT,
                target_days INTEGER,
                auto_journal INTEGER NOT NULL DEFAULT 0,
                jedi_kind TEXT NOT NULL DEFAULT 'practice',
                input_mode TEXT NOT NULL DEFAULT 'boolean'
            );

            CREATE TABLE IF NOT EXISTS jedi_daily_reflections (
                day_key TEXT PRIMARY KEY,
                gratitude_yesterday TEXT NOT NULL DEFAULT '',
                morning_freshness INTEGER,
                subjective_minute_sec REAL,
                inbox_zero_reached INTEGER NOT NULL DEFAULT 0,
                no_list_day INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS habit_journal (
                uid TEXT PRIMARY KEY,
                habit_uid TEXT NOT NULL,
                stamp INTEGER NOT NULL,
                mood TEXT,
                note TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_habit_journal_habit_stamp ON habit_journal(habit_uid, stamp DESC);

            CREATE TABLE IF NOT EXISTS stats_reports (
                id TEXT PRIMARY KEY,
                period_key TEXT NOT NULL,
                scope TEXT NOT NULL,
                title TEXT NOT NULL,
                summary_json TEXT NOT NULL,
                markdown TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_stats_reports_created ON stats_reports(created_at DESC);

            CREATE TABLE IF NOT EXISTS habit_checkins (
                uid TEXT PRIMARY KEY,
                habit_uid TEXT NOT NULL,
                stamp INTEGER NOT NULL,
                value REAL NOT NULL,
                goal REAL NOT NULL,
                status INTEGER NOT NULL,
                checkin_at TEXT,
                op_at TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_habit_checkins_habit_stamp ON habit_checkins(habit_uid, stamp);

            CREATE TABLE IF NOT EXISTS focus_stats_baseline (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                total_count INTEGER NOT NULL DEFAULT 0,
                total_minutes INTEGER NOT NULL DEFAULT 0
            );
            INSERT OR IGNORE INTO focus_stats_baseline(id, total_count, total_minutes) VALUES (1, 0, 0);

            CREATE TABLE IF NOT EXISTS focus_sessions_log (
                id TEXT PRIMARY KEY,
                item_uid TEXT,
                started_at TEXT NOT NULL,
                ended_at TEXT NOT NULL,
                duration_sec INTEGER NOT NULL,
                mode TEXT NOT NULL,
                completed INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS reminder_queue (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                item_uid TEXT NOT NULL,
                checklist_id TEXT,
                trigger_at TEXT NOT NULL,
                snoozed_until TEXT,
                status TEXT NOT NULL DEFAULT 'pending'
            );
            CREATE INDEX IF NOT EXISTS idx_reminder_queue_status ON reminder_queue(status, trigger_at);

            CREATE TABLE IF NOT EXISTS task_templates (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                content TEXT,
                priority TEXT NOT NULL DEFAULT 'none',
                tags_json TEXT NOT NULL DEFAULT '[]',
                checklist_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS custom_filters (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                color TEXT,
                list_uids_json TEXT NOT NULL DEFAULT '[]',
                tags_json TEXT NOT NULL DEFAULT '[]',
                priorities_json TEXT NOT NULL DEFAULT '[]',
                date_scope TEXT NOT NULL DEFAULT 'any',
                only_with_attachments INTEGER NOT NULL DEFAULT 0,
                kind TEXT NOT NULL DEFAULT 'all'
            );

            CREATE TABLE IF NOT EXISTS item_activity (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                item_uid TEXT NOT NULL,
                action TEXT NOT NULL,
                detail TEXT,
                created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_item_activity_uid ON item_activity(item_uid, id DESC);

            CREATE TABLE IF NOT EXISTS integration_connections (
                id TEXT PRIMARY KEY,
                provider TEXT NOT NULL,
                account_label TEXT NOT NULL,
                mode TEXT NOT NULL,
                ics_url TEXT,
                client_id TEXT,
                client_secret TEXT,
                access_token TEXT,
                refresh_token TEXT,
                expires_at_epoch INTEGER,
                sync_list_uid TEXT,
                default_tags_json TEXT NOT NULL DEFAULT '[]',
                gmail_label TEXT,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_sync_at TEXT,
                last_error TEXT
            );

            CREATE TABLE IF NOT EXISTS external_calendar_events (
                id TEXT PRIMARY KEY,
                connection_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                external_uid TEXT NOT NULL,
                title TEXT NOT NULL,
                start_at TEXT NOT NULL,
                end_at TEXT,
                all_day INTEGER NOT NULL DEFAULT 0,
                location TEXT,
                color TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_ext_events_conn ON external_calendar_events(connection_id);

            CREATE TABLE IF NOT EXISTS window_stickies (
                item_uid TEXT PRIMARY KEY,
                x INTEGER,
                y INTEGER,
                width INTEGER,
                height INTEGER,
                color TEXT,
                topmost INTEGER NOT NULL DEFAULT 1,
                collapsed INTEGER NOT NULL DEFAULT 0,
                is_open INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS window_groups (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                hotkey TEXT NOT NULL DEFAULT '',
                sort_order INTEGER NOT NULL DEFAULT 0,
                windows_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS agent_runs (
                id TEXT PRIMARY KEY,
                provider TEXT NOT NULL,
                model_id TEXT NOT NULL,
                session_id TEXT,
                prompt TEXT NOT NULL,
                summary TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL DEFAULT 'proposed',
                ops_applied INTEGER NOT NULL DEFAULT 0,
                ops_blocked INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                rolled_back_at TEXT
            );

            CREATE TABLE IF NOT EXISTS agent_run_snapshots (
                run_id TEXT PRIMARY KEY,
                snapshot_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sync_hlc_state (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                max_wall_ms INTEGER NOT NULL,
                max_counter INTEGER NOT NULL,
                device_id TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sync_entity_hlc (
                entity_type TEXT NOT NULL,
                entity_uid TEXT NOT NULL,
                hlc_lex TEXT NOT NULL,
                PRIMARY KEY (entity_type, entity_uid)
            );

            CREATE TABLE IF NOT EXISTS sync_item_field_hlc (
                item_uid TEXT NOT NULL,
                field_group TEXT NOT NULL,
                hlc_lex TEXT NOT NULL,
                PRIMARY KEY (item_uid, field_group)
            );

            CREATE TABLE IF NOT EXISTS op_log (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                op_id TEXT NOT NULL UNIQUE,
                hlc_lex TEXT NOT NULL,
                hlc_wall_ms INTEGER NOT NULL,
                hlc_counter INTEGER NOT NULL,
                device_id TEXT NOT NULL,
                entity_type TEXT NOT NULL,
                entity_uid TEXT NOT NULL,
                op_kind TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                synced INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_op_log_synced ON op_log(synced, seq);

            CREATE VIRTUAL TABLE IF NOT EXISTS items_fts USING fts5(
                uid UNINDEXED,
                title,
                desc_text,
                content,
                tags_text,
                tokenize='unicode61 remove_diacritics 2'
            );

            CREATE TRIGGER IF NOT EXISTS items_fts_ai AFTER INSERT ON items BEGIN
                INSERT INTO items_fts(rowid, uid, title, desc_text, content, tags_text)
                VALUES (new.rowid, new.uid, new.title, COALESCE(new.desc_text, ''), COALESCE(new.content, ''), COALESCE(new.tags_text, ''));
            END;

            CREATE TRIGGER IF NOT EXISTS items_fts_ad AFTER DELETE ON items BEGIN
                DELETE FROM items_fts WHERE rowid = old.rowid;
            END;

            CREATE TRIGGER IF NOT EXISTS items_fts_au AFTER UPDATE OF title, desc_text, content, tags_text ON items BEGIN
                DELETE FROM items_fts WHERE rowid = old.rowid;
                INSERT INTO items_fts(rowid, uid, title, desc_text, content, tags_text)
                VALUES (new.rowid, new.uid, new.title, COALESCE(new.desc_text, ''), COALESCE(new.content, ''), COALESCE(new.tags_text, ''));
            END;
            ",
        )?;

        self.ensure_column_migrations()?;
        Self::deduplicate_inbox_conn(&self.conn)?;
        Ok(())
    }

    fn has_column(&self, table: &str, col: &str) -> Result<bool> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let names = stmt
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(names.iter().any(|n| n == col))
    }

    fn ensure_column_migrations(&self) -> Result<()> {
        if !self.has_column("tags", "pinned")? {
            self.conn
                .execute("ALTER TABLE tags ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("items", "due_epoch_ms")? {
            self.conn
                .execute("ALTER TABLE items ADD COLUMN due_epoch_ms INTEGER", [])?;
        }
        if !self.has_column("checklist_items", "reminder_at")? {
            self.conn
                .execute("ALTER TABLE checklist_items ADD COLUMN reminder_at TEXT", [])?;
        }
        if !self.has_column("reminder_queue", "checklist_id")? {
            self.conn
                .execute("ALTER TABLE reminder_queue ADD COLUMN checklist_id TEXT", [])?;
        }
        if !self.has_column("lists", "ai_protected")? {
            self.conn
                .execute("ALTER TABLE lists ADD COLUMN ai_protected INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("tags", "ai_protected")? {
            self.conn
                .execute("ALTER TABLE tags ADD COLUMN ai_protected INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("items", "ai_protected")? {
            self.conn
                .execute("ALTER TABLE items ADD COLUMN ai_protected INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("items", "ai_session_id")? {
            self.conn
                .execute("ALTER TABLE items ADD COLUMN ai_session_id TEXT", [])?;
        }
        if !self.has_column("agent_runs", "diff_json")? {
            self.conn
                .execute("ALTER TABLE agent_runs ADD COLUMN diff_json TEXT", [])?;
        }
        if !self.has_column("agent_runs", "scope")? {
            self.conn
                .execute("ALTER TABLE agent_runs ADD COLUMN scope TEXT NOT NULL DEFAULT 'all'", [])?;
        }
        if !self.has_column("agent_runs", "scope_id")? {
            self.conn
                .execute("ALTER TABLE agent_runs ADD COLUMN scope_id TEXT", [])?;
        }
        if !self.has_column("agent_runs", "changeset_json")? {
            self.conn
                .execute("ALTER TABLE agent_runs ADD COLUMN changeset_json TEXT", [])?;
        }
        if !self.has_column("agent_runs", "est_input_tokens")? {
            self.conn
                .execute("ALTER TABLE agent_runs ADD COLUMN est_input_tokens INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("agent_runs", "source_device")? {
            self.conn
                .execute("ALTER TABLE agent_runs ADD COLUMN source_device TEXT", [])?;
        }
        if !self.has_column("agent_runs", "updated_at")? {
            self.conn
                .execute("ALTER TABLE agent_runs ADD COLUMN updated_at TEXT", [])?;
        }
        if !self.has_column("lists", "icon")? {
            self.conn.execute("ALTER TABLE lists ADD COLUMN icon TEXT", [])?;
        }
        if !self.has_column("lists", "folder_name")? {
            self.conn.execute("ALTER TABLE lists ADD COLUMN folder_name TEXT", [])?;
        }
        if !self.has_column("lists", "smart_list_visibility")? {
            self.conn.execute("ALTER TABLE lists ADD COLUMN smart_list_visibility TEXT NOT NULL DEFAULT 'all'", [])?;
        }
        if !self.has_column("habits", "icon")? {
            self.conn.execute("ALTER TABLE habits ADD COLUMN icon TEXT", [])?;
        }
        if !self.has_column("habits", "color")? {
            self.conn.execute("ALTER TABLE habits ADD COLUMN color TEXT", [])?;
        }
        if !self.has_column("habits", "start_date")? {
            self.conn.execute("ALTER TABLE habits ADD COLUMN start_date TEXT", [])?;
        }
        if !self.has_column("habits", "target_days")? {
            self.conn.execute("ALTER TABLE habits ADD COLUMN target_days INTEGER", [])?;
        }
        if !self.has_column("habits", "auto_journal")? {
            self.conn.execute("ALTER TABLE habits ADD COLUMN auto_journal INTEGER NOT NULL DEFAULT 0", [])?;
        }
        // Pre-Jedi fail-closed online backup (Amendment #6): run strictly OUTSIDE any transaction
        // and only when migrating an existing non-empty file DB.
        let needs_jedi_migration = !self.has_column("items", "jedi_box")?;
        if needs_jedi_migration && self.db_path != Path::new(":memory:") && self.db_path.is_file() {
            let item_count: i64 = self
                .conn
                .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
                .unwrap_or(0);
            if item_count > 0 {
                let bak_path = PathBuf::from(format!("{}.pre-jedi-vNext.bak", self.db_path.display()));
                if !bak_path.exists() {
                    let bak_str = bak_path
                        .to_str()
                        .context("Pre-Jedi backup path is not valid UTF-8")?;
                    self.conn
                        .execute("VACUUM INTO ?1", [bak_str])
                        .with_context(|| {
                            format!(
                                "Pre-Jedi VACUUM INTO backup to '{}' failed; aborting migration",
                                bak_path.display()
                            )
                        })?;
                }
            }
        }
        // Strictly additive Jedi Edition columns (Amendment #3: lists adds ONLY list_role and is_work_scope)
        if !self.has_column("items", "jedi_box")? {
            self.conn.execute("ALTER TABLE items ADD COLUMN jedi_box TEXT DEFAULT NULL", [])?;
        }
        if !self.has_column("items", "is_green")? {
            self.conn.execute("ALTER TABLE items ADD COLUMN is_green INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("items", "is_project")? {
            self.conn.execute("ALTER TABLE items ADD COLUMN is_project INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("items", "defer_until")? {
            self.conn.execute("ALTER TABLE items ADD COLUMN defer_until INTEGER DEFAULT NULL", [])?;
        }
        if !self.has_column("items", "last_rephrased_at")? {
            self.conn.execute("ALTER TABLE items ADD COLUMN last_rephrased_at INTEGER DEFAULT NULL", [])?;
        }
        if !self.has_column("items", "repeat_mode")? {
            self.conn.execute("ALTER TABLE items ADD COLUMN repeat_mode TEXT NOT NULL DEFAULT 'calendar'", [])?;
        }
        if !self.has_column("lists", "list_role")? {
            self.conn.execute("ALTER TABLE lists ADD COLUMN list_role TEXT NOT NULL DEFAULT 'standard'", [])?;
        }
        if !self.has_column("lists", "is_work_scope")? {
            self.conn.execute("ALTER TABLE lists ADD COLUMN is_work_scope INTEGER NOT NULL DEFAULT 0", [])?;
        }
        if !self.has_column("habits", "jedi_kind")? {
            self.conn.execute("ALTER TABLE habits ADD COLUMN jedi_kind TEXT NOT NULL DEFAULT 'practice'", [])?;
        }
        if !self.has_column("habits", "input_mode")? {
            self.conn.execute("ALTER TABLE habits ADD COLUMN input_mode TEXT NOT NULL DEFAULT 'boolean'", [])?;
        }
        if !self.has_column("items", "folder_uid")? {
            self.conn.execute("ALTER TABLE items ADD COLUMN folder_uid TEXT DEFAULT NULL", [])?;
        }
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS jedi_daily_reflections (
                day_key TEXT PRIMARY KEY,
                gratitude_yesterday TEXT NOT NULL DEFAULT '',
                morning_freshness INTEGER,
                subjective_minute_sec REAL,
                inbox_zero_reached INTEGER NOT NULL DEFAULT 0,
                no_list_day INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
             CREATE TABLE IF NOT EXISTS note_folders (
                uid TEXT PRIMARY KEY,
                list_uid TEXT NOT NULL,
                parent_uid TEXT DEFAULT NULL,
                name TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
             CREATE INDEX IF NOT EXISTS idx_items_folder_uid ON items(folder_uid);
             CREATE INDEX IF NOT EXISTS idx_note_folders_list_parent ON note_folders(list_uid, parent_uid, sort_order);
             CREATE INDEX IF NOT EXISTS idx_items_jedi_box ON items(jedi_box);
             CREATE INDEX IF NOT EXISTS idx_items_is_green ON items(is_green);
             CREATE INDEX IF NOT EXISTS idx_items_defer_until ON items(defer_until);
             CREATE INDEX IF NOT EXISTS idx_items_status_due_ms ON items(status, due_epoch_ms);
             CREATE INDEX IF NOT EXISTS idx_items_parent_status ON items(parent_uid, status);
             CREATE INDEX IF NOT EXISTS idx_items_status_completed_at ON items(status, completed_at DESC, updated_at DESC);
             CREATE INDEX IF NOT EXISTS idx_items_status_deleted_at ON items(status, deleted_at DESC, updated_at DESC);
             CREATE INDEX IF NOT EXISTS idx_items_status_kind ON items(status, kind);
             CREATE INDEX IF NOT EXISTS idx_checklist_item_completed ON checklist_items(item_uid, completed);
             CREATE INDEX IF NOT EXISTS idx_checklist_item_sort ON checklist_items(item_uid, sort_order);
             CREATE INDEX IF NOT EXISTS idx_focus_sessions_started ON focus_sessions_log(started_at);",
        )?;
        // Backfill any rows where due_at is set but due_epoch_ms is NULL
        let pending_dates: Vec<(String, String)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT uid, due_at FROM items WHERE due_at IS NOT NULL AND due_epoch_ms IS NULL")?;
            let collected = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            collected
        };
        if !pending_dates.is_empty() {
            let mut upd = self
                .conn
                .prepare("UPDATE items SET due_epoch_ms = ?2 WHERE uid = ?1")?;
            for (uid, due_str) in pending_dates {
                if let Some(ms) = parse_rfc3339_ms(&due_str) {
                    upd.execute(params![uid, ms])?;
                }
            }
        }
        // One-time migration: anchor duration-block reminders to start_at & normalize UTC Z timestamps
        let anchor_v2: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'reminders_start_anchor_v2'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if anchor_v2.as_deref() != Some("1") {
            let tx = self.conn.unchecked_transaction()?;
            Self::rebuild_all_pending_reminders_tx(&tx)?;
            // Normalize any pending snoozed_until timestamps ending in +00:00 to canonical UTC Z
            tx.execute(
                "UPDATE reminder_queue
                 SET snoozed_until = substr(snoozed_until, 1, 19) || 'Z'
                 WHERE status = 'pending' AND snoozed_until LIKE '____-__-__T__:__:__+00:00'",
                [],
            )?;
            let mut snoozed_rows: Vec<(i64, String)> = Vec::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT id, snoozed_until FROM reminder_queue WHERE status = 'pending' AND snoozed_until IS NOT NULL AND snoozed_until NOT LIKE '%Z'",
                )?;
                let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows.flatten() {
                    snoozed_rows.push(row);
                }
            }
            for (rid, raw) in snoozed_rows {
                if let Ok(dt) = DateTime::parse_from_rfc3339(&raw) {
                    tx.execute(
                        "UPDATE reminder_queue SET snoozed_until = ?2 WHERE id = ?1",
                        params![rid, Self::fmt_utc_z(dt.with_timezone(&Utc))],
                    )?;
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO app_settings(key, value) VALUES ('reminders_start_anchor_v2', '1')",
                [],
            )?;
            tx.commit()?;
        }
        // BL-120: Normalize any legacy '+00:00' trigger_at / snoozed_until timestamps to canonical UTC 'Z'
        let utc_z_v3: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'reminders_utc_z_v3'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if utc_z_v3.as_deref() != Some("1") {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute(
                "UPDATE reminder_queue
                 SET trigger_at = substr(trigger_at, 1, 19) || 'Z'
                 WHERE status = 'pending' AND trigger_at LIKE '____-__-__T__:__:__+00:00'",
                [],
            )?;
            tx.execute(
                "UPDATE reminder_queue
                 SET snoozed_until = substr(snoozed_until, 1, 19) || 'Z'
                 WHERE status = 'pending' AND snoozed_until LIKE '____-__-__T__:__:__+00:00'",
                [],
            )?;
            tx.execute(
                "UPDATE reminder_queue
                 SET trigger_at = substr(trigger_at, 1, 19) || 'Z'
                 WHERE status = 'pending' AND trigger_at LIKE '____-__-__T__:__:__.%+00:00'",
                [],
            )?;
            Self::rebuild_all_pending_reminders_tx(&tx)?;
            tx.execute(
                "INSERT OR REPLACE INTO app_settings(key, value) VALUES ('reminders_utc_z_v3', '1')",
                [],
            )?;
            tx.commit()?;
        }
        // One-time Jedi backfill: populate last_rephrased_at without touching items.updated_at or op_log.
        let jedi_backfill_v1: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'jedi_schema_backfill_v1'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if jedi_backfill_v1.as_deref() != Some("1") {
            let pending_rephrased: Vec<(String, Option<String>, Option<String>)> = {
                let mut stmt = self.conn.prepare(
                    "SELECT uid, updated_at, created_at FROM items WHERE last_rephrased_at IS NULL",
                )?;
                let collected = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                collected
            };
            let now_ms = Utc::now().timestamp_millis();
            let tx = self.conn.unchecked_transaction()?;
            if !pending_rephrased.is_empty() {
                let mut upd = tx.prepare(
                    "UPDATE items SET last_rephrased_at = ?2 WHERE uid = ?1 AND last_rephrased_at IS NULL",
                )?;
                for (uid, upd_at, cr_at) in pending_rephrased {
                    let ms = upd_at
                        .as_deref()
                        .and_then(parse_rfc3339_ms)
                        .or_else(|| cr_at.as_deref().and_then(parse_rfc3339_ms))
                        .unwrap_or(now_ms);
                    upd.execute(params![uid, ms])?;
                }
            }
            tx.execute(
                "INSERT OR REPLACE INTO app_settings(key, value) VALUES ('jedi_schema_backfill_v1', '1')",
                [],
            )?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn checkpoint_wal(&self) -> Result<()> {
        #[cfg(not(target_os = "android"))]
        let _ = self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    fn collect_descendant_uids_tx(tx: &Connection, root_uid: &str, only_open: bool) -> Result<Vec<String>> {
        let outer_filter = if only_open {
            "WHERE i.status = 'open'"
        } else {
            "WHERE i.status != 'trashed'"
        };
        let sql = format!(
            "WITH RECURSIVE desc_tree(uid, depth) AS (
                SELECT c.uid, 1 FROM items c WHERE c.parent_uid = ?1 AND c.status != 'trashed'
                UNION ALL
                SELECT c.uid, dt.depth + 1 FROM items c JOIN desc_tree dt ON c.parent_uid = dt.uid
                WHERE dt.depth < 12 AND c.status != 'trashed'
             )
             SELECT DISTINCT dt.uid FROM desc_tree dt
             JOIN items i ON i.uid = dt.uid
             {outer_filter}"
        );
        let mut stmt = tx.prepare(&sql)?;
        let rows = stmt
            .query_map([root_uid], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn propagate_list_to_descendants_tx(
        tx: &Connection,
        hlc: &HlcTimestamp,
        root_uid: &str,
        list_uid: &str,
        list_name: Option<&str>,
        now: &str,
    ) -> Result<Vec<String>> {
        let descendants = Self::collect_descendant_uids_tx(tx, root_uid, false)?;
        for child_uid in &descendants {
            tx.execute(
                "UPDATE items SET list_uid = ?2, list_name = ?3, section_uid = NULL, updated_at = ?4 WHERE uid = ?1",
                params![child_uid, list_uid, list_name, now],
            )?;
            Self::append_op_tx(
                tx,
                hlc,
                "item",
                child_uid,
                OpKind::Patch,
                &serde_json::json!({ "list_uid": list_uid, "updated_at": now }),
            )?;
        }
        Ok(descendants)
    }

    /// Merges the synthetic default `inbox` list into any imported real TickTick Inbox (`inbox*`)
    /// so the sidebar never shows two `Входящие (Inbox)` entries.
    pub fn deduplicate_inbox_conn(conn: &Connection) -> Result<()> {
        let real_inbox: Option<String> = conn
            .query_row(
                "SELECT uid FROM lists WHERE uid LIKE 'inbox%' AND uid != 'inbox' ORDER BY COALESCE(sort_order, 0) ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(target_uid) = real_inbox {
            let has_synth: bool = conn
                .query_row("SELECT EXISTS(SELECT 1 FROM lists WHERE uid = 'inbox')", [], |r| r.get::<_, i64>(0))
                .unwrap_or(0)
                != 0;
            if has_synth {
                conn.execute(
                    "UPDATE items SET list_uid = ?1 WHERE list_uid = 'inbox'",
                    [&target_uid],
                )?;
                conn.execute("DELETE FROM lists WHERE uid = 'inbox'", [])?;
            }
        }
        Ok(())
    }

    pub fn ensure_default_inbox(&mut self) -> Result<()> {
        let count: i64 = self.conn.query_row("SELECT COUNT(*) FROM lists", [], |r| r.get(0))?;
        if count == 0 {
            self.conn.execute(
                "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order)
                 VALUES ('inbox', 'ticklite', 'inbox', 'Входящие (Inbox)', 'task', NULL, 'list', 0, -9000000000000000)",
                [],
            )?;
        }
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM app_settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .map_err(Into::into)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO app_settings(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn default_inbox_uid(&self) -> Result<String> {
        let uid: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM lists WHERE uid LIKE 'inbox%' ORDER BY sort_order ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(uid.unwrap_or_else(|| "inbox".to_string()))
    }

    fn ensure_tag_tx(
        tx: &Connection,
        label: &str,
        color: Option<&str>,
        parent_uid: Option<&str>,
    ) -> Result<(String, bool)> {
        let trimmed = label.trim().trim_start_matches('#').trim();
        let tag_uid = trimmed.to_lowercase();
        let existing: Option<String> = tx
            .query_row("SELECT uid FROM tags WHERE uid = ?1", [&tag_uid], |r| r.get(0))
            .optional()?;
        if existing.is_some() {
            return Ok((tag_uid, false));
        }
        let p_clean = parent_uid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());
        let min_so: Option<i64> = tx
            .query_row(
                "SELECT MIN(sort_order) FROM tags WHERE COALESCE(parent_uid, '') = COALESCE(?1, '')",
                [p_clean.as_deref().unwrap_or("")],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let next_so = min_so.unwrap_or(0).saturating_sub(1024);
        tx.execute(
            "INSERT OR IGNORE INTO tags(uid, name, label, parent_uid, color, sort_order, pinned)
             VALUES (?1, ?1, ?2, ?3, ?4, ?5, 0)",
            params![tag_uid, trimmed, p_clean, color, next_so],
        )?;
        Ok((tag_uid, true))
    }

    pub fn create_list(
        &mut self,
        name: &str,
        color: Option<&str>,
        kind: Option<&str>,
    ) -> Result<ListDto> {
        let clean = name.trim();
        anyhow::ensure!(!clean.is_empty(), "Название списка не может быть пустым");
        let list_kind = if kind == Some("note") { "note" } else { "task" };
        let color_clean = color.map(str::trim).filter(|s| !s.is_empty());
        let uid = format!("list_{}", Uuid::now_v7().simple());
        let max_so: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(sort_order), 0) FROM lists", [], |r| r.get(0))
            .unwrap_or(0);
        let sort_order = max_so.saturating_add(1024);
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order)
             VALUES (?1, 'ticklite', ?1, ?2, ?3, ?4, 'list', 0, ?5)",
            params![uid, clean, list_kind, color_clean, sort_order],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "list",
            &uid,
            OpKind::Upsert,
            &serde_json::json!({
                "name": clean,
                "kind": list_kind,
                "color": color_clean,
                "view_mode": "list",
                "archived": false,
                "sort_order": sort_order,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(ListDto {
            uid,
            name: clean.to_string(),
            kind: list_kind.to_string(),
            color: color_clean.map(String::from),
            view_mode: Some("list".into()),
            archived: false,
            sort_order: Some(sort_order.to_string()),
            open_count: 0,
            ai_protected: false,
            icon: None,
            folder_name: None,
            smart_list_visibility: "all".into(),
            list_role: "standard".into(),
            is_work_scope: false,
        })
    }

    pub fn save_list_full(&mut self, inp: &ListSaveInputDto) -> Result<ListDto> {
        let clean = inp.name.trim();
        anyhow::ensure!(!clean.is_empty(), "Название списка не может быть пустым");
        let list_kind = if inp.kind == "note" { "note" } else { "task" };
        let color_clean = inp.color.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let icon_clean = inp.icon.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let folder_clean = inp.folder_name.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let view_mode = inp
            .view_mode
            .as_deref()
            .filter(|v| matches!(*v, "list" | "kanban" | "timeline"))
            .unwrap_or("list");
        let list_role = match inp.list_role.as_str() {
            "incubator" | "waiting" | "people_agenda" => inp.list_role.as_str(),
            _ => "standard",
        };
        let smart_vis = if matches!(list_role, "incubator" | "people_agenda") && inp.smart_list_visibility.is_empty() {
            "hide"
        } else if inp.smart_list_visibility == "hide" {
            "hide"
        } else {
            "all"
        };
        let is_work_scope = inp.is_work_scope;

        let existing_uid = inp
            .uid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        let uid = existing_uid.clone().unwrap_or_else(|| format!("list_{}", Uuid::now_v7().simple()));
        let sort_order: i64 = if let Some(ref ex_uid) = existing_uid {
            self.conn
                .query_row("SELECT COALESCE(sort_order, 0) FROM lists WHERE uid = ?1", [ex_uid], |r| r.get(0))
                .unwrap_or(0)
        } else {
            self.conn
                .query_row("SELECT COALESCE(MAX(sort_order), 0) FROM lists", [], |r| r.get::<_, i64>(0))
                .unwrap_or(0)
                .saturating_add(1024)
        };
        let ai_prot: bool = if existing_uid.is_some() {
            self.conn
                .query_row("SELECT COALESCE(ai_protected, 0) FROM lists WHERE uid = ?1", [&uid], |r| r.get::<_, i64>(0))
                .unwrap_or(0)
                != 0
        } else {
            false
        };

        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order, ai_protected, icon, folder_name, smart_list_visibility, list_role, is_work_scope)
             VALUES (?1, 'ticklite', ?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(uid) DO UPDATE SET
                name = excluded.name,
                kind = excluded.kind,
                color = excluded.color,
                view_mode = excluded.view_mode,
                icon = excluded.icon,
                folder_name = excluded.folder_name,
                smart_list_visibility = excluded.smart_list_visibility,
                list_role = excluded.list_role,
                is_work_scope = excluded.is_work_scope",
            params![
                uid,
                clean,
                list_kind,
                color_clean,
                view_mode,
                sort_order,
                if ai_prot { 1 } else { 0 },
                icon_clean,
                folder_clean,
                smart_vis,
                list_role,
                if is_work_scope { 1 } else { 0 }
            ],
        )?;
        tx.execute(
            "UPDATE items SET list_name = ?2 WHERE list_uid = ?1",
            params![uid, clean],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "list",
            &uid,
            OpKind::Upsert,
            &serde_json::json!({
                "name": clean,
                "kind": list_kind,
                "color": color_clean,
                "view_mode": view_mode,
                "archived": false,
                "sort_order": sort_order,
                "icon": icon_clean,
                "folder_name": folder_clean,
                "smart_list_visibility": smart_vis,
                "ai_protected": ai_prot,
                "list_role": list_role,
                "is_work_scope": is_work_scope,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        let found = self
            .get_sidebar_counts(None)?
            .lists
            .into_iter()
            .find(|l| l.uid == uid)
            .context("list disappeared after save_list_full")?;
        Ok(found)
    }

    pub fn delete_list(&mut self, uid: &str) -> Result<bool> {
        anyhow::ensure!(!uid.starts_with("inbox"), "Нельзя удалить системный список Входящие");
        let inbox_uid = self.default_inbox_uid()?;
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE items SET list_uid = ?2, list_name = (SELECT name FROM lists WHERE uid = ?2), updated_at = ?3 WHERE list_uid = ?1",
            params![uid, inbox_uid, now],
        )?;
        let changed = tx.execute("DELETE FROM lists WHERE uid = ?1", [uid])?;
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                "list",
                uid,
                OpKind::Delete,
                &serde_json::json!({ "uid": uid }),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        Ok(changed > 0)
    }

    pub fn create_tag(
        &mut self,
        label: &str,
        color: Option<&str>,
        parent_uid: Option<&str>,
    ) -> Result<TagDto> {
        let clean = label.trim().trim_start_matches('#').trim();
        anyhow::ensure!(!clean.is_empty(), "Название метки не может быть пустым");
        let color_clean = color.map(str::trim).filter(|s| !s.is_empty());
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let (uid, created) = Self::ensure_tag_tx(&tx, clean, color_clean, parent_uid)?;
        if created {
            let so: Option<i64> = tx
                .query_row("SELECT sort_order FROM tags WHERE uid = ?1", [&uid], |r| r.get(0))
                .optional()?
                .flatten();
            Self::append_op_tx(
                &tx,
                &hlc,
                "tag",
                &uid,
                OpKind::Upsert,
                &serde_json::json!({
                    "name": uid,
                    "label": clean,
                    "parent_uid": parent_uid.map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()),
                    "color": color_clean,
                    "sort_order": so,
                    "pinned": false,
                }),
            )?;
        }
        tx.commit()?;
        if created {
            self.persist_hlc()?;
        }
        let dto = self
            .get_sidebar_counts(None)?
            .tags
            .into_iter()
            .find(|t| t.uid == uid)
            .context("tag disappeared after create_tag")?;
        Ok(dto)
    }

    pub fn reorder_tags(
        &mut self,
        ordered_uids: &[String],
        parent_uid: Option<&str>,
    ) -> Result<()> {
        let p_norm = parent_uid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        for (idx, uid_raw) in ordered_uids.iter().enumerate() {
            let uid = uid_raw.trim().to_lowercase();
            if uid.is_empty() {
                continue;
            }
            let so = (idx as i64) * 1024;
            let changed = tx.execute(
                "UPDATE tags SET sort_order = ?2 WHERE uid = ?1 AND COALESCE(parent_uid, '') = COALESCE(?3, '')",
                params![uid, so, p_norm.as_deref().unwrap_or("")],
            )?;
            if changed > 0 {
                if let Ok((name, label, color, pinned)) = tx.query_row(
                    "SELECT name, label, color, pinned FROM tags WHERE uid = ?1",
                    [&uid],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, i64>(3)? != 0,
                        ))
                    },
                ) {
                    Self::append_op_tx(
                        &tx,
                        &hlc,
                        "tag",
                        &uid,
                        OpKind::Upsert,
                        &serde_json::json!({
                            "name": name,
                            "label": label,
                            "parent_uid": p_norm,
                            "color": color,
                            "sort_order": so,
                            "pinned": pinned,
                        }),
                    )?;
                }
            }
        }
        tx.commit()?;
        self.persist_hlc()?;
        Ok(())
    }

    pub fn move_tag(
        &mut self,
        uid: &str,
        new_parent_uid: Option<&str>,
        ordered_sibling_uids: &[String],
    ) -> Result<bool> {
        let uid_norm = uid.trim().to_lowercase();
        anyhow::ensure!(!uid_norm.is_empty(), "Tag UID cannot be empty");
        let target_parent = new_parent_uid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_lowercase());
        if target_parent.as_deref() == Some(uid_norm.as_str()) {
            anyhow::bail!("Cannot move a tag inside itself");
        }
        let exists: Option<(String, String, Option<String>, bool)> = self
            .conn
            .query_row(
                "SELECT name, label, color, pinned FROM tags WHERE uid = ?1",
                [&uid_norm],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)),
            )
            .optional()?;
        let Some((name, label, color, pinned)) = exists else {
            return Ok(false);
        };
        if let Some(ref tp) = target_parent {
            let parent_exists: bool = self
                .conn
                .query_row("SELECT EXISTS(SELECT 1 FROM tags WHERE uid = ?1)", [tp], |r| r.get::<_, i64>(0))
                .unwrap_or(0)
                != 0;
            anyhow::ensure!(parent_exists, "Target parent tag not found");
            // Descendant-cycle guard: walk upward from target_parent.
            let mut cursor: Option<String> = Some(tp.clone());
            let mut visited: HashSet<String> = HashSet::new();
            while let Some(cur) = cursor {
                if cur == uid_norm {
                    anyhow::bail!("Cannot move a tag into its own descendant");
                }
                if !visited.insert(cur.clone()) || visited.len() > 64 {
                    break;
                }
                cursor = self
                    .conn
                    .query_row("SELECT parent_uid FROM tags WHERE uid = ?1", [&cur], |r| r.get::<_, Option<String>>(0))
                    .optional()?
                    .flatten()
                    .map(|s| s.trim().to_lowercase())
                    .filter(|s| !s.is_empty());
            }
        }
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let new_so_opt = ordered_sibling_uids
            .iter()
            .position(|s| s.trim().eq_ignore_ascii_case(&uid_norm))
            .map(|idx| (idx as i64) * 1024);
        let max_so: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 0) FROM tags WHERE COALESCE(parent_uid, '') = ?1",
                [target_parent.as_deref().unwrap_or("")],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let moved_so = new_so_opt.unwrap_or_else(|| max_so.saturating_add(1024));
        tx.execute(
            "UPDATE tags SET parent_uid = ?2, sort_order = ?3 WHERE uid = ?1",
            params![uid_norm, target_parent.as_deref(), moved_so],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "tag",
            &uid_norm,
            OpKind::Upsert,
            &serde_json::json!({
                "name": name,
                "label": label,
                "parent_uid": target_parent,
                "color": color,
                "sort_order": moved_so,
                "pinned": pinned,
            }),
        )?;
        for (idx, sib_raw) in ordered_sibling_uids.iter().enumerate() {
            let sib = sib_raw.trim().to_lowercase();
            if sib.is_empty() || sib == uid_norm {
                continue;
            }
            let so = (idx as i64) * 1024;
            let changed = tx.execute(
                "UPDATE tags SET sort_order = ?2 WHERE uid = ?1 AND COALESCE(parent_uid, '') = ?3",
                params![sib, so, target_parent.as_deref().unwrap_or("")],
            )?;
            if changed > 0 {
                if let Ok((sn, sl, sc, sp)) = tx.query_row(
                    "SELECT name, label, color, pinned FROM tags WHERE uid = ?1",
                    [&sib],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, Option<String>>(2)?,
                            r.get::<_, i64>(3)? != 0,
                        ))
                    },
                ) {
                    Self::append_op_tx(
                        &tx,
                        &hlc,
                        "tag",
                        &sib,
                        OpKind::Upsert,
                        &serde_json::json!({
                            "name": sn,
                            "label": sl,
                            "parent_uid": target_parent,
                            "color": sc,
                            "sort_order": so,
                            "pinned": sp,
                        }),
                    )?;
                }
            }
        }
        tx.commit()?;
        self.persist_hlc()?;
        Ok(true)
    }

    pub fn list_sections(&self, list_uid: Option<&str>) -> Result<Vec<SectionRecord>> {
        let sql = if list_uid.is_some() {
            "SELECT uid, list_uid, name, sort_order FROM sections WHERE list_uid = ?1 ORDER BY COALESCE(sort_order, 0) ASC, name ASC"
        } else {
            "SELECT uid, list_uid, name, sort_order FROM sections ORDER BY list_uid ASC, COALESCE(sort_order, 0) ASC, name ASC"
        };
        let mut stmt = self.conn.prepare(sql)?;
        let rows = if let Some(luid) = list_uid {
            stmt.query_map([luid], |r| {
                Ok(SectionRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    list_uid: r.get(1)?,
                    name: r.get(2)?,
                    sort_order: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], |r| {
                Ok(SectionRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    list_uid: r.get(1)?,
                    name: r.get(2)?,
                    sort_order: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?
        };
        Ok(rows)
    }

    pub fn create_section(&mut self, list_uid: &str, name: &str) -> Result<SectionRecord> {
        let clean = name.trim();
        anyhow::ensure!(!clean.is_empty(), "Название секции не может быть пустым");
        let uid = format!("sec_{}", Uuid::now_v7().simple());
        let max_so: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 0) FROM sections WHERE list_uid = ?1",
                [list_uid],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let sort_order = max_so.saturating_add(1024);
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO sections(uid, list_uid, name, sort_order) VALUES (?1, ?2, ?3, ?4)",
            params![uid, list_uid, clean, sort_order],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "section",
            &uid,
            OpKind::Upsert,
            &serde_json::json!({
                "uid": uid,
                "list_uid": list_uid,
                "name": clean,
                "sort_order": sort_order,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(SectionRecord {
            schema_version: 2,
            uid,
            list_uid: list_uid.to_string(),
            name: clean.to_string(),
            sort_order: Some(sort_order),
        })
    }

    pub fn create_habit(
        &mut self,
        name: &str,
        encouragement: Option<&str>,
        goal: f64,
        unit: Option<&str>,
        repeat_rrule: Option<&str>,
    ) -> Result<HabitViewDto> {
        let clean = name.trim();
        anyhow::ensure!(!clean.is_empty(), "Название привычки не может быть пустым");
        let uid = format!("hab_{}", Uuid::now_v7().simple());
        let now = Utc::now().to_rfc3339();
        let safe_goal = if goal > 0.0 { goal } else { 1.0 };
        let unit_clean = unit.map(str::trim).filter(|s| !s.is_empty());
        let rrule_clean = repeat_rrule.map(str::trim).filter(|s| !s.is_empty());
        let enc_clean = encouragement.map(str::trim).filter(|s| !s.is_empty());
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO habits(uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, total_checkins, status, encouragement, created_at)
             VALUES (?1, ?2, NULL, 'Boolean', ?3, 1.0, ?4, ?5, '[]', 0, 'active', ?6, ?7)",
            params![uid, clean, safe_goal, unit_clean, rrule_clean, enc_clean, now],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "habit",
            &uid,
            OpKind::Upsert,
            &serde_json::json!({
                "uid": uid,
                "name": clean,
                "goal": safe_goal,
                "unit": unit_clean,
                "repeat_rrule": rrule_clean,
                "status": "active",
                "created_at": now,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        let found = self
            .list_habits()?
            .into_iter()
            .find(|h| h.uid == uid)
            .context("habit disappeared after create_habit")?;
        Ok(found)
    }

    pub fn bulk_update_items(&mut self, req: &BulkItemActionDto) -> Result<usize> {
        let mut uids: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for raw in &req.uids {
            let clean = raw.trim();
            if !clean.is_empty() && seen.insert(clean.to_string()) {
                uids.push(clean.to_string());
            }
        }
        if uids.is_empty() {
            return Ok(0);
        }

        let now = Utc::now().to_rfc3339();
        let mut updated_count = 0usize;

        match req.action.as_str() {
            "complete" => {
                for uid in &uids {
                    let prev_status: Option<String> = self
                        .conn
                        .query_row("SELECT status FROM items WHERE uid = ?1", [uid], |r| r.get(0))
                        .optional()?;
                    if let Some(st) = prev_status {
                        if st != "trashed" {
                            let (_det, cascaded) = self.complete_item_with_cascade(uid)?;
                            if st != "completed" || !cascaded.is_empty() {
                                updated_count += 1;
                            }
                        }
                    }
                }
                return Ok(updated_count);
            }
            "reopen" | "cancel" | "trash" => {
                let target_status = match req.action.as_str() {
                    "cancel" => "cancelled",
                    "trash" => "trashed",
                    _ => "open",
                };
                let hlc = self.next_hlc();
                let tx = self.conn.transaction()?;
                let deleted_at = if target_status == "trashed" { Some(now.clone()) } else { None };
                for uid in &uids {
                    let changed = tx.execute(
                        "UPDATE items SET status = ?2, completed_at = NULL, deleted_at = ?3, updated_at = ?4 WHERE uid = ?1",
                        params![uid, target_status, deleted_at, now],
                    )?;
                    if changed > 0 {
                        Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;
                        Self::append_op_tx(
                            &tx,
                            &hlc,
                            "item",
                            uid,
                            if target_status == "trashed" { OpKind::Delete } else { OpKind::Patch },
                            &serde_json::json!({
                                "status": target_status,
                                "completed_at": serde_json::Value::Null,
                                "deleted_at": deleted_at,
                                "updated_at": now,
                            }),
                        )?;
                        updated_count += 1;
                    }
                }
                tx.commit()?;
                self.persist_hlc()?;
            }
            "set_due" => {
                let due_at = req.due_at.as_deref().filter(|s| !s.trim().is_empty());
                let due_ms = due_at.and_then(parse_rfc3339_ms);
                let all_day = req.all_day.unwrap_or(due_at.is_some());
                let hlc = self.next_hlc();
                let tx = self.conn.transaction()?;
                for uid in &uids {
                    let changed = tx.execute(
                        "UPDATE items SET due_at = ?2, due_epoch_ms = ?3, start_at = ?2, all_day = ?4, updated_at = ?5 WHERE uid = ?1",
                        params![uid, due_at, due_ms, if all_day { 1 } else { 0 }, now],
                    )?;
                    if changed > 0 {
                        Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;
                        Self::record_activity_conn(&tx, uid, "due_changed", due_at)?;
                        Self::append_op_tx(
                            &tx,
                            &hlc,
                            "item",
                            uid,
                            OpKind::Patch,
                            &serde_json::json!({
                                "due_at": due_at,
                                "start_at": due_at,
                                "all_day": all_day,
                                "updated_at": now,
                            }),
                        )?;
                        updated_count += 1;
                    }
                }
                tx.commit()?;
                self.persist_hlc()?;
            }
            "move_list" => {
                let list_uid = req.list_uid.as_deref().context("missing list_uid")?.trim();
                let list_name: Option<String> = self
                    .conn
                    .query_row("SELECT name FROM lists WHERE uid = ?1", [list_uid], |r| r.get(0))
                    .optional()?;
                let hlc = self.next_hlc();
                let tx = self.conn.transaction()?;
                for uid in &uids {
                    let changed = tx.execute(
                        "UPDATE items SET list_uid = ?2, list_name = ?3, section_uid = NULL, updated_at = ?4 WHERE uid = ?1",
                        params![uid, list_uid, list_name, now],
                    )?;
                    if changed > 0 {
                        Self::record_activity_conn(&tx, uid, "moved", list_name.as_deref().or(Some(list_uid)))?;
                        Self::append_op_tx(
                            &tx,
                            &hlc,
                            "item",
                            uid,
                            OpKind::Patch,
                            &serde_json::json!({ "list_uid": list_uid, "updated_at": now }),
                        )?;
                        updated_count += 1;
                    }
                }
                tx.commit()?;
                self.persist_hlc()?;
            }
            "set_priority" => {
                let prio_str = req.priority.as_deref().unwrap_or("none");
                let prio_i = priority_to_int(prio_str);
                let hlc = self.next_hlc();
                let tx = self.conn.transaction()?;
                for uid in &uids {
                    let changed = tx.execute(
                        "UPDATE items SET priority = ?2, updated_at = ?3 WHERE uid = ?1",
                        params![uid, prio_i, now],
                    )?;
                    if changed > 0 {
                        Self::append_op_tx(
                            &tx,
                            &hlc,
                            "item",
                            uid,
                            OpKind::Patch,
                            &serde_json::json!({ "priority": prio_str, "updated_at": now }),
                        )?;
                        updated_count += 1;
                    }
                }
                tx.commit()?;
                self.persist_hlc()?;
            }
            "add_tag" | "remove_tag" => {
                let tag_clean = req
                    .tag
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches('#')
                    .trim();
                anyhow::ensure!(!tag_clean.is_empty(), "Метка не указана");
                let is_add = req.action == "add_tag";
                let hlc = self.next_hlc();
                let tx = self.conn.transaction()?;
                if is_add {
                    Self::ensure_tag_tx(&tx, tag_clean, None, None)?;
                }
                let tag_lower = tag_clean.to_lowercase();
                for uid in &uids {
                    let cur_json: Option<String> = tx
                        .query_row("SELECT tags_json FROM items WHERE uid = ?1", [uid], |r| r.get(0))
                        .optional()?;
                    let Some(raw) = cur_json else { continue };
                    let mut tags: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
                    if is_add {
                        if !tags.iter().any(|t| t.to_lowercase() == tag_lower) {
                            tags.push(tag_clean.to_string());
                        }
                    } else {
                        tags.retain(|t| t.to_lowercase() != tag_lower);
                    }
                    let tags_json = serde_json::to_string(&tags)?;
                    let tags_text = tags.join(" ");
                    tx.execute(
                        "UPDATE items SET tags_json = ?2, tags_text = ?3, updated_at = ?4 WHERE uid = ?1",
                        params![uid, tags_json, tags_text, now],
                    )?;
                    tx.execute("DELETE FROM item_tags WHERE item_uid = ?1", [uid])?;
                    for t in &tags {
                        let (t_uid, _) = Self::ensure_tag_tx(&tx, t, None, None)?;
                        tx.execute(
                            "INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)",
                            params![uid, t_uid],
                        )?;
                    }
                    Self::append_op_tx(
                        &tx,
                        &hlc,
                        "item",
                        uid,
                        OpKind::Patch,
                        &serde_json::json!({ "tags": tags, "updated_at": now }),
                    )?;
                    updated_count += 1;
                }
                tx.commit()?;
                self.persist_hlc()?;
            }
            other => anyhow::bail!("Неизвестное массовое действие: {other}"),
        }

        Ok(updated_count)
    }

    pub fn get_sidebar_counts(&self, tz_name: Option<&str>) -> Result<SidebarCountsDto> {
        let (tomorrow_start_ms, day2_start_ms, day8_start_ms) =
            if let Some(t) = tz_name.map(str::trim).filter(|s| !s.is_empty()) {
                let tz = parse_tz(Some(t));
                let lt = Utc::now().with_timezone(&tz).date_naive();
                let t1 = from_civil_in_tz(lt + Duration::days(1), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                let t2 = from_civil_in_tz(lt + Duration::days(2), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                let t8 = from_civil_in_tz(lt + Duration::days(8), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                (
                    t1.timestamp_millis(),
                    t2.timestamp_millis(),
                    t8.timestamp_millis(),
                )
            } else {
                let lt = Local::now().date_naive();
                let mid = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
                let t1 = crate::jedi::local_civil_to_utc(lt + Duration::days(1), mid);
                let t2 = crate::jedi::local_civil_to_utc(lt + Duration::days(2), mid);
                let t8 = crate::jedi::local_civil_to_utc(lt + Duration::days(8), mid);
                (
                    t1.timestamp_millis(),
                    t2.timestamp_millis(),
                    t8.timestamp_millis(),
                )
            };

        let inbox: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items WHERE status = 'open' AND list_uid LIKE 'inbox%'",
            [],
            |r| r.get(0),
        )?;
        let prefs_sb = self.get_app_prefs().unwrap_or_default();
        let today: i64 = if prefs_sb.jedi_mode != "off" {
            crate::jedi::compute_jedi_metrics(self, tz_name)
                .map(|m| m.must_today_count)
                .unwrap_or(0)
        } else {
            self.conn.query_row(
                "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
                 WHERE i.status = 'open' AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                   AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                   AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?1",
                [tomorrow_start_ms],
                |r| r.get(0),
            )?
        };
        let tomorrow: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open' AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
               AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
               AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms >= ?1 AND i.due_epoch_ms < ?2",
            params![tomorrow_start_ms, day2_start_ms],
            |r| r.get(0),
        )?;
        let next_7_days: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open' AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
               AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
               AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?1",
            [day8_start_ms],
            |r| r.get(0),
        )?;
        let all_open: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open' AND COALESCE(l.smart_list_visibility, 'all') != 'hide'",
            [],
            |r| r.get(0),
        )?;
        let notes: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open' AND (i.kind = 'note' OR COALESCE(l.kind, 'task') = 'note')",
            [],
            |r| r.get(0),
        )?;
        let today_end_ms = tomorrow_start_ms - 1;
        let vac_later_clause = if prefs_sb.jedi_vacation_mode {
            "AND COALESCE(l.is_work_scope, 0) = 0"
        } else {
            ""
        };
        let later_sql = format!(
            "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open'
               AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
               AND (i.list_uid NOT LIKE 'inbox%' OR i.jedi_box IS NOT NULL OR i.due_epoch_ms IS NOT NULL)
               AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
               {vac_later_clause}
               AND (i.jedi_box = 'later' OR (i.defer_until IS NOT NULL AND i.defer_until > ?1))"
        );
        let later: i64 = self.conn.query_row(&later_sql, [today_end_ms], |r| r.get(0))?;
        let completed: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items WHERE status = 'completed'",
            [],
            |r| r.get(0),
        )?;
        let cancelled: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items WHERE status = 'cancelled'",
            [],
            |r| r.get(0),
        )?;
        let trash: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items WHERE status = 'trashed'",
            [],
            |r| r.get(0),
        )?;

        let mut list_stmt = self.conn.prepare(
            "SELECT l.uid, l.name, l.kind, l.color, l.view_mode, l.archived, l.sort_order,
                    (SELECT COUNT(*) FROM items i WHERE i.list_uid = l.uid AND i.status = 'open') AS cnt,
                    COALESCE(l.ai_protected, 0),
                    l.icon, l.folder_name, COALESCE(l.smart_list_visibility, 'all'),
                    COALESCE(l.list_role, 'standard'), COALESCE(l.is_work_scope, 0)
             FROM lists l
             ORDER BY COALESCE(l.sort_order, 0) ASC, l.name ASC",
        )?;
        let lists = list_stmt
            .query_map([], |r| {
                let so: Option<i64> = r.get(6)?;
                Ok(ListDto {
                    uid: r.get(0)?,
                    name: r.get(1)?,
                    kind: r.get(2)?,
                    color: r.get(3)?,
                    view_mode: r.get(4)?,
                    archived: r.get::<_, i64>(5)? != 0,
                    sort_order: so.map(|v| v.to_string()),
                    open_count: r.get(7)?,
                    ai_protected: r.get::<_, i64>(8).unwrap_or(0) != 0,
                    icon: r.get(9)?,
                    folder_name: r.get(10)?,
                    smart_list_visibility: r.get::<_, String>(11).unwrap_or_else(|_| "all".into()),
                    list_role: r.get::<_, String>(12).unwrap_or_else(|_| "standard".into()),
                    is_work_scope: r.get::<_, i64>(13).unwrap_or(0) != 0,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut tag_stmt = self.conn.prepare(
            "SELECT t.uid, t.name, t.label, t.parent_uid, t.color, t.sort_order, t.pinned, COALESCE(t.ai_protected, 0)
             FROM tags t
             ORDER BY t.pinned DESC, COALESCE(t.sort_order, 0) ASC, t.name ASC",
        )?;
        let mut tags = tag_stmt
            .query_map([], |r| {
                let so: Option<i64> = r.get(5)?;
                Ok(TagDto {
                    uid: r.get(0)?,
                    name: r.get(1)?,
                    label: r.get(2)?,
                    parent_uid: r.get(3)?,
                    color: r.get(4)?,
                    sort_order: so.map(|v| v.to_string()),
                    open_count: 0,
                    pinned: r.get::<_, i64>(6)? != 0,
                    ai_protected: r.get::<_, i64>(7).unwrap_or(0) != 0,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        // Compute recursive rolled-up distinct open item counts across tag hierarchies
        let mut direct_items: HashMap<String, Vec<String>> = HashMap::new();
        {
            let mut it_stmt = self.conn.prepare(
                "SELECT it.tag_uid, it.item_uid
                 FROM item_tags it
                 JOIN items i ON i.uid = it.item_uid
                 WHERE i.status = 'open'",
            )?;
            let pairs = it_stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for p in pairs {
                let (t_uid, i_uid) = p?;
                direct_items.entry(t_uid).or_default().push(i_uid);
            }
        }
        let mut children_map: HashMap<String, Vec<String>> = HashMap::new();
        for tg in &tags {
            if let Some(p) = &tg.parent_uid {
                children_map.entry(p.clone()).or_default().push(tg.uid.clone());
            }
        }
        fn collect_subtree_items<'a>(
            uid: &str,
            children_map: &HashMap<String, Vec<String>>,
            direct_items: &'a HashMap<String, Vec<String>>,
            visited_tags: &mut HashSet<String>,
            out_items: &mut HashSet<&'a str>,
        ) {
            if !visited_tags.insert(uid.to_string()) {
                return;
            }
            if let Some(items) = direct_items.get(uid) {
                for id in items {
                    out_items.insert(id.as_str());
                }
            }
            if let Some(kids) = children_map.get(uid) {
                for k in kids {
                    collect_subtree_items(k, children_map, direct_items, visited_tags, out_items);
                }
            }
        }
        for tg in &mut tags {
            let mut visited_tags = HashSet::new();
            let mut out_items = HashSet::new();
            collect_subtree_items(&tg.uid, &children_map, &direct_items, &mut visited_tags, &mut out_items);
            tg.open_count = out_items.len() as i64;
        }

        Ok(SidebarCountsDto {
            inbox,
            today,
            tomorrow,
            next_7_days,
            all_open,
            notes,
            later,
            completed,
            cancelled,
            trash,
            lists,
            tags,
        })
    }

    pub fn query_smart_view(
        &self,
        view: &SmartView,
        limit: i64,
        offset: i64,
        tz_name: Option<&str>,
    ) -> Result<Vec<ItemSummaryDto>> {
        self.query_smart_view_ext(view, limit, offset, tz_name, false, None, None)
    }

    pub fn query_smart_view_ext(
        &self,
        view: &SmartView,
        limit: i64,
        offset: i64,
        tz_name: Option<&str>,
        include_completed: bool,
        sort_by: Option<&str>,
        sort_dir: Option<&str>,
    ) -> Result<Vec<ItemSummaryDto>> {
        let (local_today, today_start_ms, tomorrow_start_ms, day2_start_ms, day8_start_ms, today_start_utc, tomorrow_start_utc) =
            if let Some(t) = tz_name.map(str::trim).filter(|s| !s.is_empty()) {
                let tz = parse_tz(Some(t));
                let lt = Utc::now().with_timezone(&tz).date_naive();
                let t0 = from_civil_in_tz(lt, NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                let t1 = from_civil_in_tz(lt + Duration::days(1), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                let t2 = from_civil_in_tz(lt + Duration::days(2), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                let t8 = from_civil_in_tz(lt + Duration::days(8), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                (
                    lt,
                    t0.timestamp_millis(),
                    t1.timestamp_millis(),
                    t2.timestamp_millis(),
                    t8.timestamp_millis(),
                    t0.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    t1.format("%Y-%m-%dT%H:%M:%S").to_string(),
                )
            } else {
                let lt = Local::now().date_naive();
                let mid = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
                let t0 = crate::jedi::local_civil_to_utc(lt, mid);
                let t1 = crate::jedi::local_civil_to_utc(lt + Duration::days(1), mid);
                let t2 = crate::jedi::local_civil_to_utc(lt + Duration::days(2), mid);
                let t8 = crate::jedi::local_civil_to_utc(lt + Duration::days(8), mid);
                (
                    lt,
                    t0.timestamp_millis(),
                    t1.timestamp_millis(),
                    t2.timestamp_millis(),
                    t8.timestamp_millis(),
                    t0.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    t1.format("%Y-%m-%dT%H:%M:%S").to_string(),
                )
            };
        let _ = local_today;

        let status_cond = if include_completed {
            "i.status IN ('open', 'completed')"
        } else {
            "i.status = 'open'"
        };
        let status_cond_i2 = if include_completed {
            "i2.status IN ('open', 'completed')"
        } else {
            "i2.status = 'open'"
        };
        let completed_last_prefix = if include_completed {
            "CASE WHEN i.status = 'completed' THEN 1 ELSE 0 END ASC, "
        } else {
            ""
        };
        let dir_sql = if matches!(sort_dir, Some("desc") | Some("DESC")) {
            "DESC"
        } else {
            "ASC"
        };
        let build_order = |default_order: &str| -> String {
            match sort_by.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
                Some("due") => format!(
                    "{completed_last_prefix}i.pinned DESC, CASE WHEN i.due_epoch_ms IS NULL THEN 1 ELSE 0 END ASC, i.due_epoch_ms {dir_sql}, i.priority DESC"
                ),
                Some("priority") => format!(
                    "{completed_last_prefix}i.pinned DESC, i.priority {dir_sql}, COALESCE(i.sort_order, 0) ASC"
                ),
                Some("title") => format!(
                    "{completed_last_prefix}i.pinned DESC, LOWER(i.title) {dir_sql}"
                ),
                Some("created") => format!(
                    "{completed_last_prefix}i.pinned DESC, i.created_at {dir_sql}"
                ),
                Some("updated") => format!(
                    "{completed_last_prefix}i.pinned DESC, i.updated_at {dir_sql}"
                ),
                _ => format!("{completed_last_prefix}{default_order}"),
            }
        };

        let base_select = ITEM_SUMMARY_SELECT;

        let items = match view {
            SmartView::Inbox => {
                let order = build_order("i.pinned DESC, COALESCE(i.sort_order, 0) ASC, i.created_at DESC");
                let sql = format!("{base_select} WHERE {status_cond} AND i.list_uid LIKE 'inbox%' ORDER BY {order} LIMIT ?1 OFFSET ?2");
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Today => {
                let prefs = self.get_app_prefs().unwrap_or_default();
                let defaults = prefs.defaults;
                let overdue_bucket_sql = if defaults.overdue_position == "bottom" {
                    "CASE WHEN i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?2 THEN 1 ELSE 0 END ASC"
                } else {
                    "CASE WHEN i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?2 THEN 0 ELSE 1 END ASC"
                };
                let order = build_order(&format!(
                    "{overdue_bucket_sql}, i.pinned DESC, COALESCE(i.sort_order, 0) ASC, i.due_epoch_ms ASC, i.priority DESC"
                ));
                if prefs.jedi_mode != "off" {
                    let vac_clause = if prefs.jedi_vacation_mode {
                        "AND COALESCE(l.is_work_scope, 0) = 0"
                    } else {
                        ""
                    };
                    let today_end_ms = tomorrow_start_ms - 1;
                    let open_jedi_cond = format!(
                        "(i.status = 'open' AND (i.list_uid NOT LIKE 'inbox%' OR i.jedi_box IS NOT NULL OR i.due_epoch_ms IS NOT NULL) {vac_clause}
                            AND (i.defer_until IS NULL OR i.defer_until <= ?8)
                            AND (
                                i.jedi_box IN ('must_today', 'can_week')
                                OR (i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?7 AND (i.jedi_box IS NULL OR i.jedi_box != 'later'))
                                OR (i.defer_until IS NOT NULL AND (i.jedi_box IS NULL OR i.jedi_box = 'later'))
                            ))"
                    );
                    let sql = if include_completed {
                        format!(
                            "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                             WHERE i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                               AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                               AND (
                                   {open_jedi_cond}
                                   OR (i.status = 'completed' {vac_clause} AND (
                                       (i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms >= ?2 AND i.due_epoch_ms < ?1)
                                       OR (i.completed_at IS NOT NULL AND i.completed_at >= ?5 AND i.completed_at < ?6)
                                   ))
                               )
                             ORDER BY {order}
                             LIMIT ?3 OFFSET ?4"
                        )
                    } else {
                        format!(
                            "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                             WHERE i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                               AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                               AND {open_jedi_cond}
                               AND (i.uid IS NOT NULL OR ?1 = ?1 OR ?5 = ?5 OR ?6 = ?6)
                             ORDER BY {order}
                             LIMIT ?3 OFFSET ?4"
                        )
                    };
                    let mut stmt = self.conn.prepare(&sql)?;
                    let rows = stmt.query_map(
                        params![
                            tomorrow_start_ms,
                            today_start_ms,
                            limit,
                            offset,
                            today_start_utc,
                            tomorrow_start_utc,
                            day8_start_ms,
                            today_end_ms
                        ],
                        map_item_summary_row,
                    )?;
                    rows.collect::<std::result::Result<Vec<_>, _>>()?
                } else if include_completed {
                    let sql = format!(
                        "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                         WHERE i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                           AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                           AND (
                               (i.status = 'open' AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?1)
                               OR (i.status = 'completed' AND (
                                   (i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms >= ?2 AND i.due_epoch_ms < ?1)
                                   OR (i.completed_at IS NOT NULL AND i.completed_at >= ?5 AND i.completed_at < ?6)
                               ))
                           )
                         ORDER BY {order}
                         LIMIT ?3 OFFSET ?4"
                    );
                    let mut stmt = self.conn.prepare(&sql)?;
                    let rows = stmt.query_map(
                        params![tomorrow_start_ms, today_start_ms, limit, offset, today_start_utc, tomorrow_start_utc],
                        map_item_summary_row,
                    )?;
                    rows.collect::<std::result::Result<Vec<_>, _>>()?
                } else {
                    let sql = format!(
                        "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                         WHERE i.status = 'open' AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                           AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                           AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?1
                         ORDER BY {order}
                         LIMIT ?3 OFFSET ?4"
                    );
                    let mut stmt = self.conn.prepare(&sql)?;
                    let rows = stmt.query_map(
                        params![tomorrow_start_ms, today_start_ms, limit, offset],
                        map_item_summary_row,
                    )?;
                    rows.collect::<std::result::Result<Vec<_>, _>>()?
                }
            }
            SmartView::Tomorrow => {
                let order = build_order("i.due_epoch_ms ASC, i.priority DESC");
                let sql = format!(
                    "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                     WHERE {status_cond} AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                       AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                       AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms >= ?1 AND i.due_epoch_ms < ?2
                     ORDER BY {order}
                     LIMIT ?3 OFFSET ?4"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![tomorrow_start_ms, day2_start_ms, limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Next7Days => {
                let order = build_order("i.due_epoch_ms ASC, i.priority DESC");
                let sql = format!(
                    "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                     WHERE {status_cond} AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                       AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                       AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?1
                     ORDER BY {order}
                     LIMIT ?2 OFFSET ?3"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![day8_start_ms, limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::AllOpen => {
                let order = build_order("i.pinned DESC, i.priority DESC, COALESCE(i.sort_order, 0) ASC");
                let order_i2 = order.replace("i.", "i2.");
                let sql = format!(
                    "WITH page AS (
                        SELECT i2.uid FROM items i2 LEFT JOIN lists l ON l.uid = i2.list_uid
                        WHERE {status_cond_i2} AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                        ORDER BY {order_i2}
                        LIMIT ?1 OFFSET ?2
                     )
                     {base_select} JOIN page p ON p.uid = i.uid
                     ORDER BY {order}"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Projects => {
                let vacation_mode = self
                    .get_app_prefs()
                    .map(|p| p.jedi_vacation_mode)
                    .unwrap_or(false);
                let vac_clause = if vacation_mode {
                    "AND COALESCE(l.is_work_scope, 0) = 0"
                } else {
                    ""
                };
                let order = build_order("i.pinned DESC, i.priority DESC, COALESCE(i.sort_order, 0) ASC");
                let sql = format!(
                    "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                     WHERE i.status = 'open'
                       AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                       AND (i.list_uid NOT LIKE 'inbox%' OR i.jedi_box IS NOT NULL OR i.due_epoch_ms IS NOT NULL)
                       AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                       {vac_clause}
                       AND (
                           COALESCE(i.is_project, 0) = 1
                           OR EXISTS (
                               SELECT 1 FROM items c
                               WHERE c.parent_uid = i.uid AND c.status = 'open' AND c.kind != 'note'
                           )
                       )
                     ORDER BY {order}
                     LIMIT ?1 OFFSET ?2"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Later => {
                let vacation_mode = self
                    .get_app_prefs()
                    .map(|p| p.jedi_vacation_mode)
                    .unwrap_or(false);
                let vac_clause = if vacation_mode {
                    "AND COALESCE(l.is_work_scope, 0) = 0"
                } else {
                    ""
                };
                let today_end_ms = tomorrow_start_ms - 1;
                let sql = format!(
                    "{base_select} LEFT JOIN lists l ON l.uid = i.list_uid
                     WHERE i.status = 'open'
                       AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
                       AND (i.list_uid NOT LIKE 'inbox%' OR i.jedi_box IS NOT NULL OR i.due_epoch_ms IS NOT NULL)
                       AND COALESCE(l.smart_list_visibility, 'all') != 'hide'
                       {vac_clause}
                       AND (i.jedi_box = 'later' OR (i.defer_until IS NOT NULL AND i.defer_until > ?1))
                     ORDER BY CASE WHEN i.defer_until IS NOT NULL THEN 0 ELSE 1 END ASC, COALESCE(i.defer_until, 0) ASC, i.updated_at DESC
                     LIMIT ?2 OFFSET ?3"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![today_end_ms, limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Notes => {
                let order = build_order("i.pinned DESC, i.updated_at DESC");
                let order_i2 = order.replace("i.", "i2.");
                let sql = format!(
                    "WITH page AS (
                        SELECT i2.uid FROM items i2 LEFT JOIN lists l ON l.uid = i2.list_uid
                        WHERE {status_cond_i2} AND (i2.kind = 'note' OR COALESCE(l.kind, 'task') = 'note')
                        ORDER BY {order_i2}
                        LIMIT ?1 OFFSET ?2
                     )
                     {base_select} JOIN page p ON p.uid = i.uid
                     ORDER BY {order}"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Completed => {
                let sql = format!(
                    "WITH page AS (
                        SELECT uid FROM items WHERE status = 'completed'
                        ORDER BY completed_at DESC, updated_at DESC
                        LIMIT ?1 OFFSET ?2
                     )
                     {base_select} JOIN page p ON p.uid = i.uid
                     ORDER BY i.completed_at DESC, i.updated_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Cancelled => {
                let sql = format!(
                    "WITH page AS (
                        SELECT uid FROM items WHERE status = 'cancelled'
                        ORDER BY updated_at DESC
                        LIMIT ?1 OFFSET ?2
                     )
                     {base_select} JOIN page p ON p.uid = i.uid
                     ORDER BY i.updated_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Trash => {
                let sql = format!(
                    "WITH page AS (
                        SELECT uid FROM items WHERE status = 'trashed'
                        ORDER BY deleted_at DESC, updated_at DESC
                        LIMIT ?1 OFFSET ?2
                     )
                     {base_select} JOIN page p ON p.uid = i.uid
                     ORDER BY i.deleted_at DESC, i.updated_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::List { uid } => {
                let list_role: Option<String> = self
                    .conn
                    .query_row("SELECT COALESCE(list_role, 'standard') FROM lists WHERE uid = ?1", [uid], |r| r.get(0))
                    .optional()?;
                let default_list_order = if list_role.as_deref() == Some("incubator") {
                    "i.pinned DESC, COALESCE(i.updated_at, i.created_at) ASC"
                } else {
                    "i.pinned DESC, COALESCE(i.sort_order, 0) ASC, i.created_at DESC"
                };
                let order = build_order(default_list_order);
                let sql = format!("{base_select} WHERE {status_cond} AND i.list_uid = ?1 ORDER BY {order} LIMIT ?2 OFFSET ?3");
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![uid, limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Tag { uid } => {
                let order = build_order("i.pinned DESC, i.priority DESC, COALESCE(i.sort_order, 0) ASC");
                let sql = format!(
                    "WITH RECURSIVE tag_tree(t_uid) AS (
                        SELECT ?1
                        UNION ALL
                        SELECT t.uid FROM tags t JOIN tag_tree tt ON t.parent_uid = tt.t_uid
                     )
                     {base_select}
                     WHERE {status_cond} AND EXISTS (
                        SELECT 1 FROM item_tags it WHERE it.item_uid = i.uid AND it.tag_uid IN (SELECT t_uid FROM tag_tree)
                     )
                     ORDER BY {order}
                     LIMIT ?2 OFFSET ?3"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(params![uid, limit, offset], map_item_summary_row)?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
            SmartView::Filter { id } => {
                self.query_custom_filter(id, limit, offset, tz_name)?
            }
        };

        Ok(items)
    }

    /// Recursively fetches all non-trashed subtask descendants for the given parent UIDs (up to depth 8).
    pub fn list_subtasks_tree(&self, parent_uids: &[String]) -> Result<Vec<ItemSummaryDto>> {
        let mut clean: Vec<String> = Vec::new();
        for u in parent_uids {
            let t = u.trim();
            if !t.is_empty() && !clean.contains(&t.to_string()) {
                clean.push(t.to_string());
            }
        }
        if clean.is_empty() {
            return Ok(Vec::new());
        }
        let seeds = clean
            .iter()
            .map(|u| format!("'{}'", u.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "WITH RECURSIVE sub_tree(uid, depth) AS (
                SELECT uid, 1 FROM items WHERE parent_uid IN ({seeds}) AND status != 'trashed'
                UNION ALL
                SELECT c.uid, st.depth + 1 FROM items c JOIN sub_tree st ON c.parent_uid = st.uid
                WHERE st.depth < 8 AND c.status != 'trashed'
             )
             {ITEM_SUMMARY_SELECT}
             JOIN sub_tree st ON st.uid = i.uid
             ORDER BY st.depth ASC, CASE WHEN i.status = 'open' THEN 0 ELSE 1 END, COALESCE(i.sort_order, 0) ASC, i.created_at ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], map_item_summary_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_item_detail(&self, uid: &str) -> Result<Option<ItemDetailDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT i.uid, i.kind, i.status, i.title, i.desc_text, i.content, i.list_uid,
                    COALESCE(i.list_name, (SELECT name FROM lists l WHERE l.uid = i.list_uid)),
                    i.section_uid, i.parent_uid, i.priority, i.pinned, i.tags_json,
                    i.start_at, i.due_at, i.all_day, i.timezone, i.repeat_rrule,
                    i.reminders_json, i.focus_sessions, i.sort_order,
                    i.created_at, i.updated_at, i.completed_at,
                    COALESCE(i.ai_protected, 0), i.ai_session_id,
                    i.jedi_box, COALESCE(i.is_green, 0), COALESCE(i.is_project, 0),
                    i.defer_until, i.last_rephrased_at, COALESCE(i.repeat_mode, 'calendar'),
                    i.folder_uid
             FROM items i WHERE i.uid = ?1",
        )?;

        let item = stmt
            .query_row([uid], |r| {
                let prio_i: i32 = r.get(10)?;
                let tags_raw: String = r.get(12)?;
                let rem_raw: String = r.get(18)?;
                let so: Option<i64> = r.get(20)?;
                Ok(ItemDetailDto {
                    uid: r.get(0)?,
                    kind: r.get(1)?,
                    status: r.get(2)?,
                    title: r.get(3)?,
                    desc: r.get(4)?,
                    content: r.get(5)?,
                    list_uid: r.get(6)?,
                    list_name: r.get(7)?,
                    section_uid: r.get(8)?,
                    parent_uid: r.get(9)?,
                    priority: int_to_priority(prio_i).to_string(),
                    pinned: r.get::<_, i64>(11)? != 0,
                    tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                    start_at: r.get(13)?,
                    due_at: r.get(14)?,
                    all_day: r.get::<_, i64>(15)? != 0,
                    timezone: r.get(16)?,
                    repeat_rrule: r.get(17)?,
                    reminders: serde_json::from_str(&rem_raw).unwrap_or_default(),
                    focus_sessions: r.get(19)?,
                    sort_order: so.map(|v| v.to_string()),
                    created_at: r.get(21)?,
                    updated_at: r.get(22)?,
                    completed_at: r.get(23)?,
                    checklist: Vec::new(),
                    attachments: Vec::new(),
                    subtasks: Vec::new(),
                    parent_chain: Vec::new(),
                    ai_protected: r.get::<_, i64>(24).unwrap_or(0) != 0,
                    ai_session_id: r.get(25)?,
                    jedi_box: r.get(26).unwrap_or(None),
                    is_green: r.get::<_, i64>(27).unwrap_or(0) != 0,
                    is_project: r.get::<_, i64>(28).unwrap_or(0) != 0,
                    defer_until: r.get(29).unwrap_or(None),
                    last_rephrased_at: r.get(30).unwrap_or(None),
                    repeat_mode: r.get::<_, String>(31).unwrap_or_else(|_| "calendar".into()),
                    folder_uid: r.get(32).unwrap_or(None),
                })
            })
            .optional()?;

        let Some(mut detail) = item else {
            return Ok(None);
        };

        let mut chk_stmt = self.conn.prepare(
            "SELECT id, title, completed, sort_order, completed_at, reminder_at
             FROM checklist_items WHERE item_uid = ?1 ORDER BY sort_order ASC",
        )?;
        detail.checklist = chk_stmt
            .query_map([uid], |r| {
                Ok(ChecklistItem {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    completed: r.get::<_, i64>(2)? != 0,
                    sort_order: r.get(3)?,
                    completed_at: r.get(4)?,
                    reminder_at: r.get(5)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut att_stmt = self.conn.prepare(
            "SELECT id, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available
             FROM attachments WHERE item_uid = ?1",
        )?;
        detail.attachments = att_stmt
            .query_map([uid], |r| {
                Ok(AttachmentRef {
                    id: r.get(0)?,
                    ref_id: r.get(1)?,
                    file_name: r.get(2)?,
                    file_type: r.get(3)?,
                    size_bytes: r.get(4)?,
                    sha256: r.get(5)?,
                    vault_rel_path: r.get(6)?,
                    available: r.get::<_, i64>(7)? != 0,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let sub_sql = format!(
            "{ITEM_SUMMARY_SELECT} WHERE i.parent_uid = ?1 AND i.status != 'trashed'
             ORDER BY CASE WHEN i.status = 'open' THEN 0 ELSE 1 END, i.pinned DESC, i.priority DESC, COALESCE(i.sort_order, 0) ASC, i.created_at ASC"
        );
        let mut sub_stmt = self.conn.prepare(&sub_sql)?;
        detail.subtasks = sub_stmt
            .query_map([uid], map_item_summary_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        // Walk parent_uid upward to build breadcrumb chain [root, ..., immediate_parent]
        let mut chain: Vec<ItemParentCrumbDto> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        seen.insert(detail.uid.clone());
        let mut next_parent = detail.parent_uid.clone();
        while let Some(p_uid) = next_parent {
            let trimmed = p_uid.trim().to_string();
            if trimmed.is_empty() || chain.len() >= 10 || !seen.insert(trimmed.clone()) {
                break;
            }
            let row_opt: Option<(String, String, String, Option<String>)> = self
                .conn
                .query_row(
                    "SELECT uid, title, status, parent_uid FROM items WHERE uid = ?1",
                    [&trimmed],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((c_uid, c_title, c_status, c_parent)) = row_opt else {
                break;
            };
            chain.push(ItemParentCrumbDto {
                uid: c_uid,
                title: c_title,
                status: c_status,
            });
            next_parent = c_parent;
        }
        chain.reverse();
        detail.parent_chain = chain;

        Ok(Some(detail))
    }

    pub fn search_fts(&self, query: &str, include_completed: bool, limit: usize) -> Result<SearchResponseDto> {
        let t0 = Instant::now();
        let tokens: Vec<String> = query
            .split_whitespace()
            .filter_map(|w| {
                let clean: String = w
                    .chars()
                    .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                    .collect();
                if clean.is_empty() {
                    None
                } else {
                    Some(format!("\"{clean}\"*"))
                }
            })
            .collect();

        if tokens.is_empty() {
            return Ok(SearchResponseDto {
                items: Vec::new(),
                elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            });
        }

        let match_expr = tokens.join(" AND ");
        let status_filter = if include_completed {
            "i.status != 'trashed'"
        } else {
            "i.status = 'open'"
        };

        let sql = format!(
            "SELECT i.uid, i.title,
                    snippet(items_fts, -1, '[', ']', '…', 12) AS snip,
                    i.status, i.kind, i.list_uid,
                    COALESCE(i.list_name, (SELECT name FROM lists l WHERE l.uid = i.list_uid)),
                    i.due_at, i.priority, i.pinned, i.tags_json, i.parent_uid, i.all_day,
                    i.completed_at, i.created_at,
                    (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid) AS chk_total,
                    (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid AND c.completed = 1) AS chk_done,
                    (SELECT COUNT(*) FROM items s WHERE s.parent_uid = i.uid AND s.status != 'trashed') AS sub_total,
                    (SELECT COUNT(*) FROM items s WHERE s.parent_uid = i.uid AND s.status = 'completed') AS sub_done,
                    (SELECT COUNT(*) FROM attachments a WHERE a.item_uid = i.uid) AS att_count
             FROM items_fts
             JOIN items i ON i.rowid = items_fts.rowid
             WHERE items_fts MATCH ?1 AND {status_filter}
             ORDER BY bm25(items_fts, 0.0, 10.0, 4.0, 2.0, 6.0) ASC
             LIMIT ?2"
        );

        let mut stmt = self.conn.prepare(&sql)?;
        let items = stmt
            .query_map(params![match_expr, limit as i64], |r| {
                let snip: String = r.get::<_, Option<String>>(2)?.unwrap_or_default();
                let prio_i: i32 = r.get(8)?;
                let tags_raw: String = r.get(10)?;
                Ok(SearchResultItem {
                    uid: r.get(0)?,
                    title: r.get(1)?,
                    snippet: snip,
                    status: r.get(3)?,
                    kind: r.get(4)?,
                    list_uid: r.get(5)?,
                    list_name: r.get(6)?,
                    due_at: r.get(7)?,
                    priority: int_to_priority(prio_i).to_string(),
                    pinned: r.get::<_, i64>(9).unwrap_or(0) != 0,
                    tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                    parent_uid: r.get(11)?,
                    all_day: r.get::<_, i64>(12).unwrap_or(0) != 0,
                    completed_at: r.get(13)?,
                    created_at: r.get(14)?,
                    checklist_total: r.get(15)?,
                    checklist_done: r.get(16)?,
                    subtask_total: r.get(17)?,
                    subtask_done: r.get(18)?,
                    attachment_count: r.get(19)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok(SearchResponseDto {
            items,
            elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        })
    }

    pub fn upsert_item(&mut self, input: UpsertItemInput) -> Result<ItemDetailDto> {
        let now = Utc::now().to_rfc3339();
        let uid = input.uid.unwrap_or_else(|| Uuid::now_v7().simple().to_string());
        let is_existing: Option<(
            String,
            Option<String>,
            Option<i64>,
            Option<String>,
            Option<String>,
            bool,
            Option<String>,
            String,
            Option<String>,
            String,
            Option<i64>,
        )> = self
            .conn
            .query_row(
                "SELECT status, created_at, sort_order, start_at, due_at, all_day, timezone, COALESCE(reminders_json, '[]'), repeat_rrule, title, last_rephrased_at
                 FROM items WHERE uid = ?1",
                [&uid],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get::<_, i64>(5)? != 0,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                    ))
                },
            )
            .optional()?;

        let is_new = is_existing.is_none();
        let now_ms = Utc::now().timestamp_millis();
        let title_changed = is_existing
            .as_ref()
            .map(|r| r.9 != input.title)
            .unwrap_or(true);
        let prev_rephrased_at = is_existing.as_ref().and_then(|r| r.10);
        let next_rephrased_at = if is_new || title_changed {
            Some(now_ms)
        } else {
            prev_rephrased_at
        };
        let prev_schedule = is_existing
            .as_ref()
            .map(|r| (r.0.clone(), r.3.clone(), r.4.clone(), r.5, r.6.clone(), r.7.clone(), r.8.clone()));
        let (status, created_at, sort_order) = match is_existing {
            Some((st, cr, so, ..)) => (st, cr.unwrap_or_else(|| now.clone()), so),
            None => {
                let insert_pos = self
                    .get_app_prefs()
                    .map(|p| p.defaults.insert_position)
                    .unwrap_or_else(|_| "top".into());
                let next_so = if insert_pos == "bottom" {
                    let max_so: Option<i64> = match input.parent_uid.as_deref() {
                        Some(p_uid) if !p_uid.trim().is_empty() => self
                            .conn
                            .query_row(
                                "SELECT MAX(sort_order) FROM items WHERE list_uid = ?1 AND status = 'open' AND parent_uid = ?2",
                                params![&input.list_uid, p_uid],
                                |r| r.get(0),
                            )
                            .optional()?
                            .flatten(),
                        _ => self
                            .conn
                            .query_row(
                                "SELECT MAX(sort_order) FROM items WHERE list_uid = ?1 AND status = 'open' AND parent_uid IS NULL",
                                [&input.list_uid],
                                |r| r.get(0),
                            )
                            .optional()?
                            .flatten(),
                    };
                    max_so.unwrap_or(0).saturating_add(1_048_576)
                } else {
                    let min_so: Option<i64> = match input.parent_uid.as_deref() {
                        Some(p_uid) if !p_uid.trim().is_empty() => self
                            .conn
                            .query_row(
                                "SELECT MIN(sort_order) FROM items WHERE list_uid = ?1 AND status = 'open' AND parent_uid = ?2",
                                params![&input.list_uid, p_uid],
                                |r| r.get(0),
                            )
                            .optional()?
                            .flatten(),
                        _ => self
                            .conn
                            .query_row(
                                "SELECT MIN(sort_order) FROM items WHERE list_uid = ?1 AND status = 'open' AND parent_uid IS NULL",
                                [&input.list_uid],
                                |r| r.get(0),
                            )
                            .optional()?
                            .flatten(),
                    };
                    min_so.unwrap_or(0).saturating_sub(1_048_576)
                };
                ("open".to_string(), now.clone(), Some(next_so))
            }
        };

        let kind = match input.kind {
            Some(k) => k,
            None => {
                let list_kind: Option<String> = self
                    .conn
                    .query_row("SELECT kind FROM lists WHERE uid = ?1", [&input.list_uid], |r| r.get(0))
                    .optional()?;
                if list_kind.as_deref() == Some("note") {
                    "note".to_string()
                } else {
                    "task".to_string()
                }
            }
        };
        let prio_str = input.priority.unwrap_or_else(|| "none".to_string());
        let prio_int = priority_to_int(&prio_str);
        let pinned = input.pinned.unwrap_or(false);
        let all_day = input.all_day.unwrap_or(false);
        let tags_json = serde_json::to_string(&input.tags)?;
        let tags_text = input.tags.join(" ");
        let rem_json = serde_json::to_string(&input.reminders.unwrap_or_default())?;
        let body_for_hash = input.content.as_deref().or(input.desc.as_deref()).unwrap_or("");
        let mut hasher = Sha256::new();
        hasher.update(body_for_hash.as_bytes());
        let content_sha256 = hex::encode(hasher.finalize());

        let due_ms = input.due_at.as_deref().and_then(parse_rfc3339_ms);

        let mut effective_content = input.content.clone();
        if is_new
            && effective_content.as_deref().map(str::trim).unwrap_or("").is_empty()
            && input.desc.as_deref().map(str::trim).unwrap_or("").is_empty()
        {
            let target_role: Option<String> = self
                .conn
                .query_row(
                    "SELECT COALESCE(list_role, 'standard') FROM lists WHERE uid = ?1",
                    [&input.list_uid],
                    |r| r.get(0),
                )
                .optional()?;
            if target_role.as_deref() == Some("incubator") {
                let is_en = self
                    .get_app_prefs()
                    .map(|p| p.language.to_ascii_lowercase().starts_with("en"))
                    .unwrap_or(false);
                effective_content = Some(if is_en {
                    "Source: \nWhy / benefit: ".to_string()
                } else {
                    "Источник: \nЗачем / польза: ".to_string()
                });
            }
        }
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        // BL-112: When parent_uid is set, always inherit parent's list_uid automatically.
        let mut effective_list_uid = input.list_uid.clone();
        if let Some(p_uid) = input.parent_uid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if p_uid != uid {
                if let Some(parent_list) = tx
                    .query_row("SELECT list_uid FROM items WHERE uid = ?1", [p_uid], |r| r.get::<_, String>(0))
                    .optional()?
                {
                    effective_list_uid = parent_list;
                }
            }
        }
        tx.execute(
            "INSERT INTO items(
                uid, source, source_id, kind, status, title, desc_text, content, content_sha256,
                list_uid, section_uid, parent_uid, priority, pinned, tags_text, tags_json,
                start_at, due_at, due_epoch_ms, all_day, timezone, repeat_rrule, reminders_json,
                sort_order, created_at, updated_at, last_rephrased_at
             ) VALUES (
                ?1, 'ticklite', ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                ?15, ?16, ?17, ?18, ?19, ?20, ?21,
                ?22, ?23, ?24, ?25
             )
             ON CONFLICT(uid) DO UPDATE SET
                kind = excluded.kind,
                title = excluded.title,
                desc_text = excluded.desc_text,
                content = excluded.content,
                content_sha256 = excluded.content_sha256,
                list_uid = excluded.list_uid,
                section_uid = excluded.section_uid,
                parent_uid = excluded.parent_uid,
                priority = excluded.priority,
                pinned = excluded.pinned,
                tags_text = excluded.tags_text,
                tags_json = excluded.tags_json,
                start_at = excluded.start_at,
                due_at = excluded.due_at,
                due_epoch_ms = excluded.due_epoch_ms,
                all_day = excluded.all_day,
                timezone = excluded.timezone,
                repeat_rrule = excluded.repeat_rrule,
                reminders_json = excluded.reminders_json,
                updated_at = excluded.updated_at,
                last_rephrased_at = excluded.last_rephrased_at",
            params![
                uid,
                kind,
                status,
                input.title,
                input.desc,
                effective_content,
                content_sha256,
                effective_list_uid,
                input.section_uid,
                input.parent_uid,
                prio_int,
                if pinned { 1 } else { 0 },
                tags_text,
                tags_json,
                input.start_at,
                input.due_at,
                due_ms,
                if all_day { 1 } else { 0 },
                input.timezone,
                input.repeat_rrule,
                rem_json,
                sort_order,
                created_at,
                now,
                next_rephrased_at
            ],
        )?;

        tx.execute("DELETE FROM item_tags WHERE item_uid = ?1", [&uid])?;
        for t in &input.tags {
            let clean = t.trim();
            if clean.is_empty() {
                continue;
            }
            let (tag_uid, _) = Self::ensure_tag_tx(&tx, clean, None, None)?;
            tx.execute(
                "INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)",
                params![uid, tag_uid],
            )?;
        }

        let new_schedule = (
            status.clone(),
            input.start_at.clone(),
            input.due_at.clone(),
            all_day,
            input.timezone.clone(),
            rem_json.clone(),
            input.repeat_rrule.clone(),
        );
        let schedule_changed = is_new || prev_schedule.as_ref() != Some(&new_schedule);
        if schedule_changed {
            Self::rebuild_pending_reminders_for_item_tx(&tx, &uid)?;
        }
        Self::record_activity_conn(
            &tx,
            &uid,
            if is_new { "created" } else { "updated" },
            Some(&input.title),
        )?;

        let (list_name, section_name, completed_at, deleted_at, progress, focus_sessions, ai_protected, jedi_box, is_green, is_project, defer_until, repeat_mode, folder_uid) = tx
            .query_row(
                "SELECT COALESCE(i.list_name, (SELECT l.name FROM lists l WHERE l.uid = i.list_uid)),
                        COALESCE(i.section_name, (SELECT s.name FROM sections s WHERE s.uid = i.section_uid)),
                        i.completed_at, i.deleted_at, i.progress, i.focus_sessions, COALESCE(i.ai_protected, 0),
                        i.jedi_box, COALESCE(i.is_green, 0), COALESCE(i.is_project, 0), i.defer_until, COALESCE(i.repeat_mode, 'calendar'),
                        i.folder_uid
                 FROM items i WHERE i.uid = ?1",
                [&uid],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, i64>(6).unwrap_or(0) != 0,
                        r.get::<_, Option<String>>(7).unwrap_or(None),
                        r.get::<_, i64>(8).unwrap_or(0) != 0,
                        r.get::<_, i64>(9).unwrap_or(0) != 0,
                        r.get::<_, Option<i64>>(10).unwrap_or(None),
                        r.get::<_, String>(11).unwrap_or_else(|_| "calendar".into()),
                        r.get::<_, Option<String>>(12).unwrap_or(None),
                    ))
                },
            )
            .unwrap_or((None, None, None, None, None, 0, false, None, false, false, None, "calendar".into(), None));
        let reminders_vec: Vec<String> = serde_json::from_str(&rem_json).unwrap_or_default();
        // BL-112: Keep any descendants aligned with effective_list_uid on reparent / list change
        let eff_list_name_opt = tx
            .query_row("SELECT name FROM lists WHERE uid = ?1", [&effective_list_uid], |r| r.get::<_, String>(0))
            .optional()?;
        let _ = Self::propagate_list_to_descendants_tx(
            &tx,
            &hlc,
            &uid,
            &effective_list_uid,
            eff_list_name_opt.as_deref(),
            &now,
        )?;
        let op_payload = serde_json::json!({
            "uid": uid,
            "kind": kind,
            "status": status,
            "title": input.title,
            "desc": input.desc,
            "content": effective_content,
            "list_uid": effective_list_uid,
            "list_name": list_name,
            "section_uid": input.section_uid,
            "section_name": section_name,
            "parent_uid": input.parent_uid,
            "priority": prio_str,
            "pinned": pinned,
            "tags": input.tags,
            "start_at": input.start_at,
            "due_at": input.due_at,
            "all_day": all_day,
            "timezone": input.timezone,
            "repeat_rrule": input.repeat_rrule,
            "reminders": reminders_vec,
            "progress": progress,
            "focus_sessions": focus_sessions,
            "sort_order": sort_order,
            "created_at": created_at,
            "updated_at": now,
            "completed_at": completed_at,
            "deleted_at": deleted_at,
            "ai_protected": ai_protected,
            "jedi_box": jedi_box,
            "is_green": is_green,
            "is_project": is_project,
            "defer_until": defer_until,
            "last_rephrased_at": next_rephrased_at,
            "repeat_mode": repeat_mode,
            "folder_uid": folder_uid,
        });
        Self::append_op_tx(&tx, &hlc, "item", &uid, OpKind::Upsert, &op_payload)?;
        tx.commit()?;
        self.persist_hlc()?;

        self.get_item_detail(&uid)?
            .context("item disappeared after upsert")
    }

    pub fn toggle_complete(&mut self, uid: &str) -> Result<Option<ItemDetailDto>> {
        let (det, _) = self.toggle_complete_with_cascade(uid)?;
        Ok(det)
    }

    pub fn complete_item_with_cascade(&mut self, uid: &str) -> Result<(Option<ItemDetailDto>, Vec<String>)> {
        let cascade = self
            .get_app_prefs()
            .map(|p| p.cascade_parent_changes)
            .unwrap_or(true);
        let row: Option<(String, Option<String>, Option<String>, Option<String>, bool, Option<String>, String, String)> = self
            .conn
            .query_row(
                "SELECT status, repeat_rrule, start_at, due_at, all_day, timezone, COALESCE(reminders_json, '[]'), COALESCE(repeat_mode, 'calendar') FROM items WHERE uid = ?1",
                [uid],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get::<_, i64>(4)? != 0,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                    ))
                },
            )
            .optional()?;

        let Some((status, repeat_rrule, start_at, due_at, all_day, timezone, _reminders_json, repeat_mode)) = row else {
            return Ok((None, Vec::new()));
        };
        if status == "trashed" {
            return Ok((None, Vec::new()));
        }

        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let mut cascaded_uids: Vec<String> = Vec::new();
        let mut mutated = false;

        if status == "open" {
            // Check recurrence rollover
            if let (Some(rule), Some(due)) = (repeat_rrule.as_deref(), due_at.as_deref()) {
                if !rule.trim().is_empty() {
                    let next_opt: Option<String> = if repeat_mode == "after_completion" {
                        let eff_tz = timezone.as_deref().map(str::trim).filter(|s| !s.is_empty());
                        let today = crate::jedi::resolve_today_date(eff_tz);
                        let time_of_day = if !all_day {
                            DateTime::parse_from_rfc3339(due)
                                .ok()
                                .map(|dt| match eff_tz {
                                    Some(t) => dt.with_timezone(&parse_tz(Some(t))).time(),
                                    None => dt.with_timezone(&Local).time(),
                                })
                                .unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap())
                        } else {
                            NaiveTime::from_hms_opt(0, 0, 0).unwrap()
                        };
                        if let Some(t) = eff_tz {
                            let tz = parse_tz(Some(t));
                            let anchor_due = from_civil_in_tz(today, time_of_day, tz).to_rfc3339();
                            next_occurrence(rule, &anchor_due, all_day, Some(t))
                                .ok()
                                .and_then(|r| r.next_rfc3339)
                        } else {
                            let fake_anchor = today.and_time(time_of_day).and_utc().to_rfc3339();
                            next_occurrence(rule, &fake_anchor, all_day, Some("UTC"))
                                .ok()
                                .and_then(|r| r.civil_date)
                                .and_then(|cd| NaiveDate::parse_from_str(&cd, "%Y-%m-%d").ok())
                                .map(|nd| crate::jedi::local_civil_to_utc(nd, time_of_day).to_rfc3339())
                        }
                    } else {
                        next_occurrence(rule, due, all_day, timezone.as_deref())
                            .ok()
                            .and_then(|r| r.next_rfc3339)
                    };
                    if let Some(next_due) = next_opt {
                            let next_ms = parse_rfc3339_ms(&next_due);
                            let next_start = match (
                                !all_day,
                                start_at.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok()),
                                DateTime::parse_from_rfc3339(due).ok(),
                                DateTime::parse_from_rfc3339(&next_due).ok(),
                            ) {
                                (true, Some(st_dt), Some(old_due_dt), Some(new_due_dt)) => {
                                    let dur = old_due_dt.signed_duration_since(st_dt);
                                    if dur >= Duration::zero() && dur <= Duration::days(30) {
                                        (new_due_dt - dur).to_rfc3339()
                                    } else {
                                        next_due.clone()
                                    }
                                }
                                _ => next_due.clone(),
                            };

                            let eff_tz_roll = timezone.as_deref().map(str::trim).filter(|s| !s.is_empty());
                            let local_today_roll = crate::jedi::resolve_today_date(eff_tz_roll);
                            let today_end_ms = crate::jedi::civil_to_utc_rfc3339(
                                local_today_roll + Duration::days(1),
                                NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
                                eff_tz_roll,
                            );
                            let today_end_ms = parse_rfc3339_ms(&today_end_ms).unwrap_or(i64::MAX) - 1;
                            let clear_jedi_box = next_ms.map(|m| m > today_end_ms).unwrap_or(false);

                            tx.execute(
                                "UPDATE items SET due_at = ?2, due_epoch_ms = ?3, start_at = ?4, jedi_box = CASE WHEN ?6 THEN NULL ELSE jedi_box END, updated_at = ?5 WHERE uid = ?1",
                                params![uid, next_due, next_ms, next_start, now, clear_jedi_box],
                            )?;

                            Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;

                            Self::record_activity_conn(&tx, uid, "recurring_rollover", Some(&next_due))?;
                            let mut patch = serde_json::json!({
                                "due_at": next_due,
                                "start_at": next_start,
                                "updated_at": now,
                            });
                            if clear_jedi_box {
                                patch["jedi_box"] = serde_json::Value::Null;
                            }
                            Self::append_op_tx(
                                &tx,
                                &hlc,
                                "item",
                                uid,
                                OpKind::Patch,
                                &patch,
                            )?;
                            tx.commit()?;
                            self.persist_hlc()?;
                            return Ok((self.get_item_detail(uid)?, Vec::new()));
                    }
                }
            }
        }

        if status != "completed" {
            tx.execute(
                "UPDATE items SET status = 'completed', completed_at = ?2, updated_at = ?2 WHERE uid = ?1",
                params![uid, now],
            )?;
            tx.execute("DELETE FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending'", [uid])?;
            Self::record_activity_conn(&tx, uid, "completed", None)?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "item",
                uid,
                OpKind::Patch,
                &serde_json::json!({"status": "completed", "completed_at": now, "updated_at": now}),
            )?;
            mutated = true;
        }

        if cascade {
            let kids = Self::collect_descendant_uids_tx(&tx, uid, true)?;
            for kid_uid in kids {
                tx.execute(
                    "UPDATE items SET status = 'completed', completed_at = ?2, updated_at = ?2 WHERE uid = ?1",
                    params![kid_uid, now],
                )?;
                tx.execute("DELETE FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending'", [&kid_uid])?;
                Self::record_activity_conn(&tx, &kid_uid, "completed", Some("cascade"))?;
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "item",
                    &kid_uid,
                    OpKind::Patch,
                    &serde_json::json!({"status": "completed", "completed_at": now, "updated_at": now}),
                )?;
                cascaded_uids.push(kid_uid);
                mutated = true;
            }
        }

        tx.commit()?;
        if mutated {
            self.persist_hlc()?;
        }
        Ok((self.get_item_detail(uid)?, cascaded_uids))
    }

    pub fn toggle_complete_with_cascade(&mut self, uid: &str) -> Result<(Option<ItemDetailDto>, Vec<String>)> {
        let status: Option<String> = self
            .conn
            .query_row("SELECT status FROM items WHERE uid = ?1", [uid], |r| r.get(0))
            .optional()?;
        let Some(st) = status else {
            return Ok((None, Vec::new()));
        };
        if st == "open" {
            return self.complete_item_with_cascade(uid);
        }
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE items SET status = 'open', completed_at = NULL, updated_at = ?2 WHERE uid = ?1",
            params![uid, now],
        )?;
        Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;
        Self::record_activity_conn(&tx, uid, "reopened", None)?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "item",
            uid,
            OpKind::Patch,
            &serde_json::json!({"status": "open", "completed_at": null, "updated_at": now}),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok((self.get_item_detail(uid)?, Vec::new()))
    }

    pub fn reopen_items_batch(&mut self, uids: &[String]) -> Result<usize> {
        if uids.is_empty() {
            return Ok(0);
        }
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let mut count = 0usize;
        for uid in uids {
            let changed = tx.execute(
                "UPDATE items SET status = 'open', completed_at = NULL, updated_at = ?2 WHERE uid = ?1 AND status = 'completed'",
                params![uid, now],
            )?;
            if changed > 0 {
                Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;
                Self::record_activity_conn(&tx, uid, "reopened", Some("undo"))?;
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "item",
                    uid,
                    OpKind::Patch,
                    &serde_json::json!({"status": "open", "completed_at": null, "updated_at": now}),
                )?;
                count += 1;
            }
        }
        tx.commit()?;
        self.persist_hlc()?;
        Ok(count)
    }

    pub fn set_checklist(&mut self, item_uid: &str, items: &[ChecklistItem]) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute("DELETE FROM checklist_items WHERE item_uid = ?1", [item_uid])?;
        let mut normalized = Vec::with_capacity(items.len());
        for (idx, c) in items.iter().enumerate() {
            let cid = if c.id.trim().is_empty() {
                format!("chk_{idx}_{}", Uuid::now_v7().simple())
            } else {
                c.id.clone()
            };
            tx.execute(
                "INSERT INTO checklist_items(id, item_uid, title, completed, sort_order, completed_at, reminder_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    cid,
                    item_uid,
                    c.title,
                    if c.completed { 1 } else { 0 },
                    c.sort_order,
                    c.completed_at,
                    c.reminder_at
                ],
            )?;
            normalized.push(ChecklistItem {
                id: cid,
                title: c.title.clone(),
                completed: c.completed,
                sort_order: c.sort_order,
                completed_at: c.completed_at.clone(),
                reminder_at: c.reminder_at.clone(),
            });
        }
        tx.execute("UPDATE items SET updated_at = ?2 WHERE uid = ?1", params![item_uid, now])?;
        Self::rebuild_pending_reminders_for_item_tx(&tx, item_uid)?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "checklist_replace",
            item_uid,
            OpKind::Upsert,
            &serde_json::json!({
                "item_uid": item_uid,
                "items": normalized,
                "updated_at": now,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(())
    }

    pub fn set_entity_ai_protected(&mut self, entity_type: &str, uid: &str, protected: bool) -> Result<bool> {
        let flag = if protected { 1 } else { 0 };
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let changed = match entity_type {
            "item" => tx.execute("UPDATE items SET ai_protected = ?2 WHERE uid = ?1", params![uid, flag])?,
            "list" => tx.execute("UPDATE lists SET ai_protected = ?2 WHERE uid = ?1", params![uid, flag])?,
            "tag" => tx.execute("UPDATE tags SET ai_protected = ?2 WHERE uid = ?1", params![uid, flag])?,
            other => anyhow::bail!("Неизвестный тип сущности для ai_protected: {other}"),
        };
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                entity_type,
                uid,
                OpKind::Patch,
                &serde_json::json!({ "ai_protected": protected }),
            )?;
        }
        tx.commit()?;
        if changed > 0 {
            self.persist_hlc()?;
        }
        Ok(changed > 0)
    }

    pub fn set_item_ai_session(&self, uid: &str, session_id: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE items SET ai_session_id = ?2 WHERE uid = ?1",
            params![uid, session_id],
        )?;
        Ok(())
    }

    pub fn set_app_lock_pin(&mut self, pin: &str) -> Result<bool> {
        let clean = pin.trim();
        let mut prefs = self.get_app_prefs()?;
        if clean.is_empty() {
            self.conn
                .execute("DELETE FROM app_settings WHERE key = 'app_lock_hash'", [])?;
            prefs.app_lock_enabled = false;
            self.save_app_prefs(&prefs)?;
            return Ok(false);
        }
        let salt = Uuid::now_v7().simple().to_string();
        let mut hasher = Sha256::new();
        hasher.update(format!("ticklite-lock-v1:{salt}:{clean}").as_bytes());
        let digest = hex::encode(hasher.finalize());
        self.set_setting("app_lock_hash", &format!("{salt}:{digest}"))?;
        prefs.app_lock_enabled = true;
        self.save_app_prefs(&prefs)?;
        Ok(true)
    }

    pub fn has_app_lock_pin(&self) -> Result<bool> {
        Ok(self
            .get_setting("app_lock_hash")?
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false))
    }

    pub fn verify_app_lock_pin(&self, pin: &str) -> Result<bool> {
        let Some(stored) = self.get_setting("app_lock_hash")? else {
            return Ok(true);
        };
        let Some((salt, expected)) = stored.split_once(':') else {
            return Ok(false);
        };
        let mut hasher = Sha256::new();
        hasher.update(format!("ticklite-lock-v1:{salt}:{}", pin.trim()).as_bytes());
        let actual = hex::encode(hasher.finalize());
        Ok(actual == expected)
    }

    pub fn move_to_trash(&mut self, uid: &str) -> Result<bool> {
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE items SET status = 'trashed', deleted_at = ?2, updated_at = ?2 WHERE uid = ?1",
            params![uid, now],
        )?;
        if changed > 0 {
            tx.execute("DELETE FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending'", [uid])?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "item",
                uid,
                OpKind::Delete,
                &serde_json::json!({"status": "trashed", "deleted_at": now}),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        Ok(changed > 0)
    }

    pub fn toggle_checklist_item(&mut self, item_uid: &str, checklist_id: &str) -> Result<Option<ItemDetailDto>> {
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE checklist_items
             SET completed = CASE WHEN completed = 1 THEN 0 ELSE 1 END,
                 completed_at = CASE WHEN completed = 1 THEN NULL ELSE ?3 END
             WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, checklist_id, now],
        )?;
        tx.execute(
            "UPDATE items SET updated_at = ?2 WHERE uid = ?1",
            params![item_uid, now],
        )?;
        Self::rebuild_pending_reminders_for_item_tx(&tx, item_uid)?;
        if let Ok(row) = tx.query_row(
            "SELECT title, completed, sort_order, completed_at, reminder_at FROM checklist_items WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, checklist_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)? != 0,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            },
        ) {
            Self::append_op_tx(
                &tx,
                &hlc,
                "checklist_item",
                checklist_id,
                OpKind::Upsert,
                &serde_json::json!({
                    "id": checklist_id,
                    "item_uid": item_uid,
                    "title": row.0,
                    "completed": row.1,
                    "sort_order": row.2,
                    "completed_at": row.3,
                    "reminder_at": row.4,
                }),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(item_uid)
    }

    pub fn add_checklist_item(&mut self, item_uid: &str, title: &str) -> Result<Option<ItemDetailDto>> {
        let id = Uuid::now_v7().simple().to_string();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let max_so: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sort_order), 0) FROM checklist_items WHERE item_uid = ?1",
            [item_uid],
            |r| r.get(0),
        )?;
        let sort_order = max_so + 1024;
        tx.execute(
            "INSERT INTO checklist_items(id, item_uid, title, completed, sort_order) VALUES (?1, ?2, ?3, 0, ?4)",
            params![id, item_uid, title, sort_order],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "checklist_item",
            &id,
            OpKind::Upsert,
            &serde_json::json!({
                "id": id,
                "item_uid": item_uid,
                "title": title,
                "completed": false,
                "sort_order": sort_order,
                "completed_at": null,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(item_uid)
    }

    pub fn delete_checklist_item(&mut self, item_uid: &str, checklist_id: &str) -> Result<Option<ItemDetailDto>> {
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "DELETE FROM checklist_items WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, checklist_id],
        )?;
        if changed > 0 {
            Self::rebuild_pending_reminders_for_item_tx(&tx, item_uid)?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "checklist_item",
                checklist_id,
                OpKind::Delete,
                &serde_json::json!({ "id": checklist_id, "item_uid": item_uid }),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(item_uid)
    }

    pub fn update_checklist_item_title(
        &mut self,
        item_uid: &str,
        checklist_id: &str,
        title: &str,
    ) -> Result<Option<ItemDetailDto>> {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return self.get_item_detail(item_uid);
        }
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE checklist_items SET title = ?3 WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, checklist_id, trimmed],
        )?;
        if changed > 0 {
            tx.execute(
                "UPDATE items SET updated_at = ?2 WHERE uid = ?1",
                params![item_uid, now],
            )?;
            if let Ok(row) = tx.query_row(
                "SELECT title, completed, sort_order, completed_at, reminder_at FROM checklist_items WHERE item_uid = ?1 AND id = ?2",
                params![item_uid, checklist_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)? != 0,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                },
            ) {
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "checklist_item",
                    checklist_id,
                    OpKind::Upsert,
                    &serde_json::json!({
                        "id": checklist_id,
                        "item_uid": item_uid,
                        "title": row.0,
                        "completed": row.1,
                        "sort_order": row.2,
                        "completed_at": row.3,
                        "reminder_at": row.4,
                    }),
                )?;
            }
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(item_uid)
    }

    pub fn reorder_checklist_items(
        &mut self,
        item_uid: &str,
        ordered_ids: &[String],
    ) -> Result<Option<ItemDetailDto>> {
        let now = Utc::now().to_rfc3339();
        let mut hlc_dirty = false;
        {
            let tx = self.conn.transaction()?;
            let mut touched = false;
            for (idx, cid) in ordered_ids.iter().enumerate() {
                let so = (idx as i64) * 512;
                let changed = tx.execute(
                    "UPDATE checklist_items SET sort_order = ?3 WHERE item_uid = ?1 AND id = ?2",
                    params![item_uid, cid, so],
                )?;
                if changed > 0 {
                    touched = true;
                }
            }
            if touched {
                tx.execute(
                    "UPDATE items SET updated_at = ?2 WHERE uid = ?1",
                    params![item_uid, now],
                )?;
                let mut stmt = tx.prepare(
                    "SELECT id, title, completed, sort_order, completed_at, reminder_at
                     FROM checklist_items WHERE item_uid = ?1 ORDER BY sort_order ASC, id ASC",
                )?;
                let rows = stmt
                    .query_map([item_uid], |r| {
                        Ok(ChecklistItem {
                            id: r.get(0)?,
                            title: r.get(1)?,
                            completed: r.get::<_, i64>(2)? != 0,
                            sort_order: r.get(3)?,
                            completed_at: r.get(4)?,
                            reminder_at: r.get(5)?,
                        })
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                drop(stmt);
                let hlc = self.hlc.tick(Utc::now().timestamp_millis());
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "checklist_replace",
                    item_uid,
                    OpKind::Upsert,
                    &serde_json::json!({ "items": rows }),
                )?;
                hlc_dirty = true;
            }
            tx.commit()?;
        }
        if hlc_dirty {
            self.persist_hlc()?;
        }
        self.get_item_detail(item_uid)
    }

    pub fn append_agent_run_op(&mut self, run_id: &str) -> Result<()> {
        let row_opt = self
            .conn
            .query_row(
                "SELECT id, provider, model_id, session_id, prompt, summary, status,
                        ops_applied, ops_blocked, created_at, rolled_back_at, diff_json,
                        COALESCE(scope, 'all'), scope_id, changeset_json,
                        COALESCE(est_input_tokens, 0), source_device, updated_at
                 FROM agent_runs WHERE id = ?1",
                [run_id],
                |r| {
                    Ok(serde_json::json!({
                        "id": r.get::<_, String>(0)?,
                        "provider": r.get::<_, String>(1)?,
                        "model_id": r.get::<_, String>(2)?,
                        "session_id": r.get::<_, Option<String>>(3)?,
                        "prompt": r.get::<_, String>(4)?,
                        "summary": r.get::<_, String>(5)?,
                        "status": r.get::<_, String>(6)?,
                        "ops_applied": r.get::<_, i64>(7)?,
                        "ops_blocked": r.get::<_, i64>(8)?,
                        "created_at": r.get::<_, String>(9)?,
                        "rolled_back_at": r.get::<_, Option<String>>(10)?,
                        "diff_json": r.get::<_, Option<String>>(11)?,
                        "scope": r.get::<_, String>(12)?,
                        "scope_id": r.get::<_, Option<String>>(13)?,
                        "changeset_json": r.get::<_, Option<String>>(14)?,
                        "est_input_tokens": r.get::<_, i64>(15)?,
                        "source_device": r.get::<_, Option<String>>(16)?,
                        "updated_at": r.get::<_, Option<String>>(17)?,
                    }))
                },
            )
            .optional()?;
        if let Some(payload) = row_opt {
            let hlc = self.next_hlc();
            Self::append_op_tx(&self.conn, &hlc, "agent_run", run_id, OpKind::Upsert, &payload)?;
            self.persist_hlc()?;
        }
        Ok(())
    }

    pub fn append_agent_run_delete_op(&mut self, run_id: &str) -> Result<()> {
        let hlc = self.next_hlc();
        Self::append_op_tx(
            &self.conn,
            &hlc,
            "agent_run",
            run_id,
            OpKind::Delete,
            &serde_json::json!({ "id": run_id }),
        )?;
        self.persist_hlc()?;
        Ok(())
    }

    pub fn get_focus_totals(&self) -> Result<(i64, i64, i64, i64)> {
        let (base_cnt, base_min): (i64, i64) = self.conn.query_row(
            "SELECT total_count, total_minutes FROM focus_stats_baseline WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (log_cnt, log_sec): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(duration_sec), 0) FROM focus_sessions_log WHERE completed = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let local_today = Local::now().date_naive();
        let lookback_iso = (Utc::now() - Duration::hours(48)).to_rfc3339();
        let mut today_cnt = 0i64;
        let mut today_sec = 0i64;
        let mut stmt = self.conn.prepare(
            "SELECT ended_at, duration_sec FROM focus_sessions_log WHERE completed = 1 AND ended_at >= ?1",
        )?;
        let rows = stmt.query_map([&lookback_iso], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (ended_at, dur_sec) = row?;
            if let Ok(dt) = DateTime::parse_from_rfc3339(ended_at.trim()) {
                if dt.with_timezone(&Local).date_naive() == local_today {
                    today_cnt += 1;
                    today_sec += dur_sec;
                }
            }
        }
        Ok((
            base_cnt + log_cnt,
            base_min + (log_sec / 60),
            today_cnt,
            today_sec / 60,
        ))
    }

    pub fn record_focus_session(
        &mut self,
        item_uid: Option<&str>,
        duration_sec: u32,
        mode: &str,
    ) -> Result<()> {
        self.record_focus_session_with_id(None, item_uid, duration_sec, mode)
    }

    pub fn record_focus_session_with_id(
        &mut self,
        session_id: Option<&str>,
        item_uid: Option<&str>,
        duration_sec: u32,
        mode: &str,
    ) -> Result<()> {
        let id = session_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| Uuid::now_v7().simple().to_string());
        let ended_at = Utc::now();
        let started_at = ended_at - Duration::seconds(duration_sec as i64);
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO focus_sessions_log(id, item_uid, started_at, ended_at, duration_sec, mode, completed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
            params![
                id,
                item_uid,
                started_at.to_rfc3339(),
                ended_at.to_rfc3339(),
                duration_sec as i64,
                mode
            ],
        )?;
        if inserted > 0 {
            if let Some(uid) = item_uid {
                tx.execute(
                    "UPDATE items SET focus_sessions = focus_sessions + 1 WHERE uid = ?1",
                    [uid],
                )?;
            }
            Self::append_op_tx(
                &tx,
                &hlc,
                "focus_session",
                &id,
                OpKind::Upsert,
                &serde_json::json!({
                    "id": id,
                    "item_uid": item_uid,
                    "started_at": started_at.to_rfc3339(),
                    "ended_at": ended_at.to_rfc3339(),
                    "duration_sec": duration_sec as i64,
                    "mode": mode,
                }),
            )?;
        }
        tx.commit()?;
        if inserted > 0 {
            self.persist_hlc()?;
        }
        Ok(())
    }

    pub fn list_focus_log(&self, limit: i64) -> Result<Vec<FocusLogEntryDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT f.id, f.item_uid, i.title, f.started_at, f.ended_at, f.duration_sec, f.mode
             FROM focus_sessions_log f
             LEFT JOIN items i ON i.uid = f.item_uid
             WHERE f.completed = 1
             ORDER BY f.started_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit], |r| {
                Ok(FocusLogEntryDto {
                    id: r.get(0)?,
                    item_uid: r.get(1)?,
                    item_title: r.get(2)?,
                    started_at: r.get(3)?,
                    ended_at: r.get(4)?,
                    duration_sec: r.get(5)?,
                    mode: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_manual_focus_record(
        &mut self,
        item_uid: Option<&str>,
        started_at: &str,
        ended_at: &str,
        mode: &str,
    ) -> Result<FocusLogEntryDto> {
        let st = DateTime::parse_from_rfc3339(started_at)
            .with_context(|| format!("invalid started_at: {started_at}"))?;
        let en = DateTime::parse_from_rfc3339(ended_at)
            .with_context(|| format!("invalid ended_at: {ended_at}"))?;
        let duration_sec = (en - st).num_seconds().max(60);
        let id = Uuid::now_v7().simple().to_string();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO focus_sessions_log(id, item_uid, started_at, ended_at, duration_sec, mode, completed)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
            params![id, item_uid, started_at, ended_at, duration_sec, mode],
        )?;
        if let Some(uid) = item_uid {
            tx.execute(
                "UPDATE items SET focus_sessions = focus_sessions + 1 WHERE uid = ?1",
                [uid],
            )?;
        }
        Self::append_op_tx(
            &tx,
            &hlc,
            "focus_session",
            &id,
            OpKind::Upsert,
            &serde_json::json!({
                "id": id,
                "item_uid": item_uid,
                "started_at": started_at,
                "ended_at": ended_at,
                "duration_sec": duration_sec,
                "mode": mode,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;

        let item_title: Option<String> = match item_uid {
            Some(uid) => self
                .conn
                .query_row("SELECT title FROM items WHERE uid = ?1", [uid], |r| r.get(0))
                .optional()?,
            None => None,
        };
        Ok(FocusLogEntryDto {
            id,
            item_uid: item_uid.map(ToString::to_string),
            item_title,
            started_at: started_at.to_string(),
            ended_at: ended_at.to_string(),
            duration_sec,
            mode: mode.to_string(),
        })
    }

    pub fn delete_focus_record(&mut self, id: &str) -> Result<bool> {
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let changed = tx.execute("DELETE FROM focus_sessions_log WHERE id = ?1", [id])?;
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                "focus_session",
                id,
                OpKind::Delete,
                &serde_json::json!({ "id": id }),
            )?;
        }
        tx.commit()?;
        if changed > 0 {
            self.persist_hlc()?;
        }
        Ok(changed > 0)
    }

    pub fn load_focus_config(&self) -> Result<FocusConfig> {
        match self.get_setting("focus_config")? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
            None => Ok(FocusConfig::default()),
        }
    }

    pub fn load_focus_runtime_state(&self) -> Result<Option<crate::PersistedFocusState>> {
        match self.get_setting("focus_runtime_state")? {
            Some(raw) if !raw.trim().is_empty() => Ok(serde_json::from_str(&raw).ok()),
            _ => Ok(None),
        }
    }

    pub fn save_focus_runtime_state(&mut self, state: &crate::PersistedFocusState) -> Result<()> {
        let raw = serde_json::to_string(state)?;
        self.set_setting("focus_runtime_state", &raw)
    }

    pub fn emit_focus_runtime_sync_op(&mut self, payload: &crate::focus::FocusRuntimeSyncPayload) -> Result<()> {
        let hlc = self.next_hlc();
        let hlc_lex = hlc.to_lex_key();
        let tx = self.conn.transaction()?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "focus_runtime",
            "singleton",
            OpKind::Upsert,
            &serde_json::to_value(payload)?,
        )?;
        tx.execute(
            "INSERT INTO sync_entity_hlc(entity_type, entity_uid, hlc_lex)
             VALUES ('focus_runtime', 'singleton', ?1)
             ON CONFLICT(entity_type, entity_uid) DO UPDATE SET
                hlc_lex = excluded.hlc_lex
             WHERE excluded.hlc_lex >= sync_entity_hlc.hlc_lex",
            [&hlc_lex],
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(())
    }

    pub fn get_remote_focus_runtime_sync(&self) -> Result<Option<crate::focus::FocusRuntimeSyncPayload>> {
        match self.get_setting("focus_runtime_remote_v1")? {
            Some(raw) if !raw.trim().is_empty() => Ok(serde_json::from_str(&raw).ok()),
            _ => Ok(None),
        }
    }

    pub fn save_focus_config(&mut self, cfg: &FocusConfig) -> Result<()> {
        let raw = serde_json::to_string(cfg)?;
        self.set_setting("focus_config", &raw)?;
        if cfg.sync_across_devices {
            let hlc = self.next_hlc();
            let tx = self.conn.savepoint()?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "focus_config",
                "global",
                OpKind::Upsert,
                &serde_json::to_value(cfg)?,
            )?;
            tx.commit()?;
            self.persist_hlc()?;
        }
        Ok(())
    }

    pub fn get_view_prefs(&self, view_key: &str) -> Result<ViewPrefsDto> {
        let key = format!("view_prefs:{view_key}");
        match self.get_setting(&key)? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_else(|_| ViewPrefsDto::default_for(view_key))),
            None => Ok(ViewPrefsDto::default_for(view_key)),
        }
    }

    pub fn set_view_prefs(&self, view_key: &str, prefs: &ViewPrefsDto) -> Result<()> {
        let key = format!("view_prefs:{view_key}");
        self.set_setting(&key, &serde_json::to_string(prefs)?)
    }

    pub fn default_date_presets() -> Vec<DatePresetDto> {
        vec![
            DatePresetDto {
                id: "today".into(),
                label: "Сегодня".into(),
                kind: "day_offset".into(),
                offset_days: Some(0),
                offset_minutes: None,
                hour: Some(0),
                minute: Some(0),
                enabled: true,
            },
            DatePresetDto {
                id: "tonight".into(),
                label: "Сегодня на вечер (19:00)".into(),
                kind: "day_time".into(),
                offset_days: Some(0),
                offset_minutes: None,
                hour: Some(19),
                minute: Some(0),
                enabled: true,
            },
            DatePresetDto {
                id: "tomorrow".into(),
                label: "Завтра".into(),
                kind: "day_offset".into(),
                offset_days: Some(1),
                offset_minutes: None,
                hour: Some(0),
                minute: Some(0),
                enabled: true,
            },
            DatePresetDto {
                id: "next_week".into(),
                label: "На неделю вперёд (+7д)".into(),
                kind: "day_offset".into(),
                offset_days: Some(7),
                offset_minutes: None,
                hour: Some(0),
                minute: Some(0),
                enabled: true,
            },
            DatePresetDto {
                id: "snooze_2h".into(),
                label: "Отложить (+2 ч)".into(),
                kind: "minute_offset".into(),
                offset_days: None,
                offset_minutes: Some(120),
                hour: None,
                minute: None,
                enabled: true,
            },
        ]
    }

    pub fn get_date_presets(&self) -> Result<Vec<DatePresetDto>> {
        match self.get_setting("date_presets")? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_else(|_| Self::default_date_presets())),
            None => Ok(Self::default_date_presets()),
        }
    }

    pub fn save_date_presets(&self, presets: &[DatePresetDto]) -> Result<()> {
        self.set_setting("date_presets", &serde_json::to_string(presets)?)
    }

    pub fn toggle_tag_pin(&mut self, uid: &str) -> Result<bool> {
        let cur: Option<i64> = self
            .conn
            .query_row("SELECT pinned FROM tags WHERE uid = ?1", [uid], |r| r.get(0))
            .optional()?;
        let Some(val) = cur else {
            return Ok(false);
        };
        let next = val == 0;
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "UPDATE tags SET pinned = ?2 WHERE uid = ?1",
            params![uid, if next { 1 } else { 0 }],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "tag",
            uid,
            OpKind::Patch,
            &serde_json::json!({ "pinned": next }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(next)
    }

    pub fn set_item_status(&mut self, uid: &str, target_status: &str) -> Result<Option<ItemDetailDto>> {
        if target_status == "completed" {
            let (det, _) = self.complete_item_with_cascade(uid)?;
            return Ok(det);
        }
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let completed_at = if target_status == "completed" {
            Some(now.clone())
        } else {
            None
        };
        let deleted_at = if target_status == "trashed" {
            Some(now.clone())
        } else {
            None
        };
        let changed = tx.execute(
            "UPDATE items SET status = ?2, completed_at = ?3, deleted_at = ?4, updated_at = ?5 WHERE uid = ?1",
            params![uid, target_status, completed_at, deleted_at, now],
        )?;
        if changed > 0 {
            Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "item",
                uid,
                if target_status == "trashed" { OpKind::Delete } else { OpKind::Patch },
                &serde_json::json!({
                    "status": target_status,
                    "completed_at": completed_at,
                    "deleted_at": deleted_at,
                    "updated_at": now,
                }),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn set_item_due(
        &mut self,
        uid: &str,
        due_at: Option<&str>,
        all_day: Option<bool>,
    ) -> Result<Option<ItemDetailDto>> {
        let now = Utc::now().to_rfc3339();
        let due_ms = due_at.and_then(parse_rfc3339_ms);
        let cascade = self
            .get_app_prefs()
            .map(|p| p.cascade_parent_changes)
            .unwrap_or(true);
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let cur_row: Option<(bool, Option<String>, Option<String>, Option<String>, String)> = tx
            .query_row(
                "SELECT all_day, start_at, due_at, timezone, COALESCE(reminders_json, '[]') FROM items WHERE uid = ?1",
                [uid],
                |r| Ok((r.get::<_, i64>(0)? != 0, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let (cur_all_day, cur_start, cur_due, _cur_tz, _reminders_json) =
            cur_row.unwrap_or((false, None, None, None, "[]".to_string()));
        let next_all_day = all_day.unwrap_or(cur_all_day);

        let next_start: Option<String> = match (due_at, next_all_day) {
            (None, _) => None,
            (Some(new_d), true) => Some(new_d.to_string()),
            (Some(new_d), false) => match (
                cur_start.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok()),
                cur_due.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok()),
                DateTime::parse_from_rfc3339(new_d).ok(),
            ) {
                (Some(st_dt), Some(old_d_dt), Some(new_d_dt)) => {
                    let dur = old_d_dt.signed_duration_since(st_dt);
                    // Preserve duration only for legitimate same-day timed blocks (<= 12h),
                    // never carry stale multi-day past start_at when rescheduling overdue tasks.
                    if dur > Duration::zero()
                        && dur <= Duration::hours(12)
                        && st_dt.date_naive() == old_d_dt.date_naive()
                    {
                        Some((new_d_dt - dur).to_rfc3339())
                    } else {
                        Some(new_d.to_string())
                    }
                }
                _ => Some(new_d.to_string()),
            },
        };

        let changed = tx.execute(
            "UPDATE items SET due_at = ?2, due_epoch_ms = ?3, start_at = ?4, all_day = ?5, updated_at = ?6 WHERE uid = ?1",
            params![uid, due_at, due_ms, next_start, if next_all_day { 1 } else { 0 }, now],
        )?;
        if changed > 0 {
            Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;
            Self::record_activity_conn(&tx, uid, "due_changed", due_at)?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "item",
                uid,
                OpKind::Patch,
                &serde_json::json!({
                    "due_at": due_at,
                    "start_at": next_start,
                    "all_day": next_all_day,
                    "updated_at": now,
                }),
            )?;
            if cascade {
                let kids = Self::collect_descendant_uids_tx(&tx, uid, true)?;
                for kid_uid in kids {
                    tx.execute(
                        "UPDATE items SET due_at = ?2, due_epoch_ms = ?3, start_at = ?4, all_day = ?5, updated_at = ?6 WHERE uid = ?1",
                        params![kid_uid, due_at, due_ms, next_start, if next_all_day { 1 } else { 0 }, now],
                    )?;
                    Self::rebuild_pending_reminders_for_item_tx(&tx, &kid_uid)?;
                    Self::record_activity_conn(&tx, &kid_uid, "due_changed", due_at.or(Some("cascade_clear")))?;
                    Self::append_op_tx(
                        &tx,
                        &hlc,
                        "item",
                        &kid_uid,
                        OpKind::Patch,
                        &serde_json::json!({
                            "due_at": due_at,
                            "start_at": next_start,
                            "all_day": next_all_day,
                            "updated_at": now,
                        }),
                    )?;
                }
            }
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn toggle_item_pin(&mut self, uid: &str) -> Result<Option<ItemDetailDto>> {
        let Some(det) = self.get_item_detail(uid)? else {
            return Ok(None);
        };
        let next = !det.pinned;
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE items SET pinned = ?2, updated_at = ?3 WHERE uid = ?1",
            params![uid, if next { 1 } else { 0 }, now],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "item",
            uid,
            OpKind::Patch,
            &serde_json::json!({ "pinned": next, "updated_at": now }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn move_item_to_list(&mut self, uid: &str, list_uid: &str) -> Result<Option<ItemDetailDto>> {
        let list_name: Option<String> = self
            .conn
            .query_row("SELECT name FROM lists WHERE uid = ?1", [list_uid], |r| r.get(0))
            .optional()?;
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE items SET list_uid = ?2, list_name = ?3, section_uid = NULL, updated_at = ?4 WHERE uid = ?1",
            params![uid, list_uid, list_name, now],
        )?;
        Self::record_activity_conn(&tx, uid, "moved", list_name.as_deref().or(Some(list_uid)))?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "item",
            uid,
            OpKind::Patch,
            &serde_json::json!({ "list_uid": list_uid, "updated_at": now }),
        )?;
        // BL-112: Cascade list change to all descendants so subtasks always inherit parent's category.
        let _ = Self::propagate_list_to_descendants_tx(
            &tx,
            &hlc,
            uid,
            list_uid,
            list_name.as_deref(),
            &now,
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn reorder_item(
        &mut self,
        uid: &str,
        sort_order: i64,
        list_uid: Option<&str>,
        parent_uid: Option<Option<&str>>,
    ) -> Result<bool> {
        if let Some(Some(p_uid)) = parent_uid {
            if p_uid.trim() == uid {
                anyhow::bail!("cannot set item as its own parent");
            }
        }
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let cur: Option<(String, Option<String>)> = tx
            .query_row(
                "SELECT list_uid, parent_uid FROM items WHERE uid = ?1",
                [uid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((cur_list_uid, cur_parent_uid)) = cur else {
            return Ok(false);
        };

        let next_parent_opt: Option<Option<String>> = match parent_uid {
            Some(Some(p)) => {
                let p_clean = p.trim();
                if p_clean.is_empty() {
                    Some(None)
                } else {
                    let descendants = Self::collect_descendant_uids_tx(&tx, uid, false)?;
                    if descendants.iter().any(|d| d == p_clean) {
                        anyhow::bail!("cannot move item inside its own descendant");
                    }
                    Some(Some(p_clean.to_string()))
                }
            }
            Some(None) => Some(None),
            None => None,
        };

        let mut target_list_uid = cur_list_uid.clone();
        let mut target_list_name: Option<String> = None;
        let mut list_changed = false;

        if let Some(lu) = list_uid.map(str::trim).filter(|s| !s.is_empty()) {
            if lu != cur_list_uid {
                target_list_uid = lu.to_string();
                target_list_name = tx
                    .query_row("SELECT name FROM lists WHERE uid = ?1", [lu], |r| r.get(0))
                    .optional()?;
                list_changed = true;
            }
        } else if let Some(Some(ref p_uid)) = next_parent_opt {
            if let Some((pl_uid, pl_name)) = tx
                .query_row(
                    "SELECT i.list_uid, COALESCE(i.list_name, (SELECT l.name FROM lists l WHERE l.uid = i.list_uid))
                     FROM items i WHERE i.uid = ?1",
                    [p_uid],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
                )
                .optional()?
            {
                if pl_uid != cur_list_uid {
                    target_list_uid = pl_uid;
                    target_list_name = pl_name;
                    list_changed = true;
                }
            }
        }

        let effective_parent = match next_parent_opt {
            Some(ref p) => p.as_deref(),
            None => cur_parent_uid.as_deref(),
        };
        let parent_changed = next_parent_opt.is_some() && next_parent_opt.as_ref() != Some(&cur_parent_uid);

        let mut patch = serde_json::json!({
            "sort_order": sort_order,
            "updated_at": now,
        });
        let changed = if list_changed {
            patch["list_uid"] = serde_json::json!(target_list_uid);
            if parent_changed {
                patch["parent_uid"] = serde_json::json!(effective_parent);
            }
            tx.execute(
                "UPDATE items SET sort_order = ?2, list_uid = ?3, list_name = ?4, section_uid = NULL, parent_uid = ?5, updated_at = ?6 WHERE uid = ?1",
                params![uid, sort_order, target_list_uid, target_list_name, effective_parent, now],
            )?
        } else if parent_changed {
            patch["parent_uid"] = serde_json::json!(effective_parent);
            tx.execute(
                "UPDATE items SET sort_order = ?2, parent_uid = ?3, updated_at = ?4 WHERE uid = ?1",
                params![uid, sort_order, effective_parent, now],
            )?
        } else {
            tx.execute(
                "UPDATE items SET sort_order = ?2, updated_at = ?3 WHERE uid = ?1",
                params![uid, sort_order, now],
            )?
        };

        if changed > 0 {
            Self::append_op_tx(&tx, &hlc, "item", uid, OpKind::Patch, &patch)?;
            if list_changed {
                let _ = Self::propagate_list_to_descendants_tx(
                    &tx,
                    &hlc,
                    uid,
                    &target_list_uid,
                    target_list_name.as_deref(),
                    &now,
                )?;
            }
        }
        tx.commit()?;
        self.persist_hlc()?;
        Ok(changed > 0)
    }

    pub fn set_item_tags(&mut self, uid: &str, tags: Vec<String>) -> Result<Option<ItemDetailDto>> {
        let now = Utc::now().to_rfc3339();
        let tags_json = serde_json::to_string(&tags)?;
        let tags_text = tags.join(" ");
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE items SET tags_json = ?2, tags_text = ?3, updated_at = ?4 WHERE uid = ?1",
            params![uid, tags_json, tags_text, now],
        )?;
        tx.execute("DELETE FROM item_tags WHERE item_uid = ?1", [uid])?;
        for t in &tags {
            let clean = t.trim();
            if clean.is_empty() {
                continue;
            }
            let (tag_uid, _) = Self::ensure_tag_tx(&tx, clean, None, None)?;
            tx.execute(
                "INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)",
                params![uid, tag_uid],
            )?;
        }
        Self::append_op_tx(
            &tx,
            &hlc,
            "item",
            uid,
            OpKind::Patch,
            &serde_json::json!({ "tags": tags, "updated_at": now }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn convert_item_kind(&mut self, uid: &str, kind: &str) -> Result<Option<ItemDetailDto>> {
        let next_kind = if kind == "note" { "note" } else { "task" };
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE items SET kind = ?2, updated_at = ?3 WHERE uid = ?1",
            params![uid, next_kind, now],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "item",
            uid,
            OpKind::Patch,
            &serde_json::json!({ "kind": next_kind, "updated_at": now }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn create_subtask(&mut self, parent_uid: &str, title: &str) -> Result<ItemDetailDto> {
        let parent = self
            .get_item_detail(parent_uid)?
            .with_context(|| format!("parent item not found: {parent_uid}"))?;
        self.upsert_item(UpsertItemInput {
            uid: None,
            kind: Some("task".into()),
            title: title.trim().to_string(),
            desc: None,
            content: None,
            list_uid: parent.list_uid,
            section_uid: parent.section_uid,
            parent_uid: Some(parent.uid),
            priority: Some("none".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: Some(false),
            timezone: parent.timezone,
            repeat_rrule: None,
            reminders: None,
        })
    }

    pub fn link_parent_item(&mut self, uid: &str, parent_uid: Option<&str>) -> Result<Option<ItemDetailDto>> {
        if parent_uid == Some(uid) {
            anyhow::bail!("cannot link item as its own parent");
        }
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let parent_list: Option<(String, Option<String>)> = match parent_uid.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p_uid) => tx
                .query_row(
                    "SELECT i.list_uid, COALESCE(i.list_name, (SELECT l.name FROM lists l WHERE l.uid = i.list_uid))
                     FROM items i WHERE i.uid = ?1",
                    [p_uid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?,
            None => None,
        };
        if let Some((ref p_list_uid, ref p_list_name)) = parent_list {
            tx.execute(
                "UPDATE items SET parent_uid = ?2, list_uid = ?3, list_name = ?4, section_uid = NULL, updated_at = ?5 WHERE uid = ?1",
                params![uid, parent_uid, p_list_uid, p_list_name, now],
            )?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "item",
                uid,
                OpKind::Patch,
                &serde_json::json!({ "parent_uid": parent_uid, "list_uid": p_list_uid, "updated_at": now }),
            )?;
            // BL-112: Propagate inherited list recursively to child's descendants.
            let _ = Self::propagate_list_to_descendants_tx(
                &tx,
                &hlc,
                uid,
                p_list_uid,
                p_list_name.as_deref(),
                &now,
            )?;
        } else {
            tx.execute(
                "UPDATE items SET parent_uid = ?2, updated_at = ?3 WHERE uid = ?1",
                params![uid, parent_uid, now],
            )?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "item",
                uid,
                OpKind::Patch,
                &serde_json::json!({ "parent_uid": parent_uid, "updated_at": now }),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn duplicate_item(&mut self, uid: &str) -> Result<Option<ItemDetailDto>> {
        let Some(src) = self.get_item_detail(uid)? else {
            return Ok(None);
        };
        let created = self.upsert_item(UpsertItemInput {
            uid: None,
            kind: Some(src.kind.clone()),
            title: format!("{} (копия)", src.title),
            desc: src.desc.clone(),
            content: src.content.clone(),
            list_uid: src.list_uid.clone(),
            section_uid: src.section_uid.clone(),
            parent_uid: src.parent_uid.clone(),
            priority: Some(src.priority.clone()),
            pinned: Some(src.pinned),
            tags: src.tags.clone(),
            start_at: src.start_at.clone(),
            due_at: src.due_at.clone(),
            all_day: Some(src.all_day),
            timezone: src.timezone.clone(),
            repeat_rrule: src.repeat_rrule.clone(),
            reminders: Some(src.reminders.clone()),
        })?;
        for chk in &src.checklist {
            let _ = self.add_checklist_item(&created.uid, &chk.title)?;
        }
        for sub in &src.subtasks {
            let _ = self.create_subtask(&created.uid, &sub.title)?;
        }
        self.get_item_detail(&created.uid)
    }

    pub fn attach_file_to_item(
        &mut self,
        item_uid: &str,
        source_path: &Path,
        data_dir: &Path,
    ) -> Result<Option<ItemDetailDto>> {
        let bytes = std::fs::read(source_path)
            .with_context(|| format!("reading attachment {}", source_path.display()))?;
        let file_name = source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment.bin")
            .to_string();
        self.attach_bytes_to_item(item_uid, &file_name, &bytes, data_dir)
    }

    pub fn attach_bytes_to_item(
        &mut self,
        item_uid: &str,
        file_name: &str,
        bytes: &[u8],
        data_dir: &Path,
    ) -> Result<Option<ItemDetailDto>> {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let sha_hex = hex::encode(hasher.finalize());
        let safe_name: String = Path::new(file_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment.bin")
            .chars()
            .map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
            .collect();
        let ext = Path::new(&safe_name)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("bin")
            .to_ascii_lowercase();
        let att_dir = data_dir.join("attachments");
        std::fs::create_dir_all(&att_dir)?;
        let rel_name = format!("{}_{}", &sha_hex[..12], safe_name);
        std::fs::write(att_dir.join(&rel_name), bytes)?;

        let att_id = Uuid::now_v7().simple().to_string();
        let rel_path = format!("attachments/{rel_name}");
        let size_i = bytes.len() as i64;
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO attachments(id, item_uid, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available)
             VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, 1)",
            params![
                att_id,
                item_uid,
                safe_name,
                ext,
                size_i,
                sha_hex,
                rel_path
            ],
        )?;
        Self::record_activity_conn(&tx, item_uid, "attached", Some(&safe_name))?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "attachment",
            &att_id,
            OpKind::Upsert,
            &serde_json::json!({
                "id": att_id,
                "item_uid": item_uid,
                "file_name": safe_name,
                "file_type": ext,
                "size_bytes": size_i,
                "sha256": sha_hex,
                "vault_rel_path": rel_path,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(item_uid)
    }

    pub fn delete_attachment(
        &mut self,
        item_uid: &str,
        att_id: &str,
        data_dir: &Path,
    ) -> Result<Option<(Option<String>, Option<ItemDetailDto>)>> {
        let info = self.get_attachment_file_info(item_uid, att_id)?;
        let Some(att) = info else {
            return Ok(None);
        };
        let sha_to_check = att.sha256.clone();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM attachments WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, att_id],
        )?;
        Self::record_activity_conn(
            &tx,
            item_uid,
            "attachment_removed",
            att.file_name.as_deref(),
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "attachment",
            att_id,
            OpKind::Delete,
            &serde_json::json!({ "id": att_id, "item_uid": item_uid }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;

        // Remove local cached blob only if no other attachment references the same relative path
        if let Some(rel) = att.vault_rel_path {
            let still_used: i64 = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM attachments WHERE vault_rel_path = ?1",
                    [&rel],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if still_used == 0 {
                let p = data_dir.join(&rel);
                if p.is_file() {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let sha_unreferenced = match sha_to_check {
            Some(sha) => {
                let used: i64 = self
                    .conn
                    .query_row(
                        "SELECT COUNT(*) FROM attachments WHERE sha256 = ?1",
                        [&sha],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                if used == 0 {
                    Some(sha)
                } else {
                    None
                }
            }
            None => None,
        };
        let det = self.get_item_detail(item_uid)?;
        Ok(Some((sha_unreferenced, det)))
    }

    pub fn list_local_attachments_with_sha(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT sha256, vault_rel_path FROM attachments
             WHERE available = 1 AND sha256 IS NOT NULL AND vault_rel_path IS NOT NULL",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_search_history(&self, limit: i64) -> Result<Vec<SearchHistoryEntryDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, query, used_at FROM search_history ORDER BY used_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit], |r| {
                Ok(SearchHistoryEntryDto {
                    id: r.get(0)?,
                    query: r.get(1)?,
                    used_at: r.get(2)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_search_history(&self, query: &str) -> Result<()> {
        let q = query.trim();
        if q.len() < 2 {
            return Ok(());
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO search_history(query, used_at) VALUES (?1, ?2)
             ON CONFLICT(query) DO UPDATE SET used_at = excluded.used_at",
            params![q, now],
        )?;
        Ok(())
    }

    pub fn clear_search_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM search_history", [])?;
        Ok(())
    }

    pub fn query_calendar_range(
        &self,
        start_epoch_ms: i64,
        end_epoch_ms: i64,
        include_completed: bool,
    ) -> Result<Vec<ItemSummaryDto>> {
        let status_clause = if include_completed {
            "i.status IN ('open', 'completed')"
        } else {
            "i.status = 'open'"
        };
        let sql = format!(
            "{ITEM_SUMMARY_SELECT} LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE {status_clause}
               AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
               AND i.due_epoch_ms IS NOT NULL
               AND i.due_epoch_ms >= ?1 AND i.due_epoch_ms < ?2
             ORDER BY i.due_epoch_ms ASC, i.priority DESC, COALESCE(i.sort_order, 0) ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params![start_epoch_ms, end_epoch_ms], map_item_summary_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_habits(&self) -> Result<Vec<HabitViewDto>> {
        self.list_habits_for_date(Local::now().date_naive())
    }

    pub fn list_habits_for_date(&self, today: NaiveDate) -> Result<Vec<HabitViewDto>> {
        let today_stamp = habit_date_stamp(today);
        let day_dates: Vec<(String, i64)> = (0..7)
            .rev()
            .map(|offset| {
                let d = today - Duration::days(offset);
                let stamp: i64 = d.format("%Y%m%d").to_string().parse().unwrap_or(0);
                (d.format("%Y-%m-%d").to_string(), stamp)
            })
            .collect();

        let mut checkins_by_habit: HashMap<String, HashMap<i64, f64>> = HashMap::new();
        {
            let mut chk_stmt = self.conn.prepare(
                "SELECT habit_uid, stamp, MAX(value) FROM habit_checkins GROUP BY habit_uid, stamp",
            )?;
            let chk_rows = chk_stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?))
            })?;
            for cr in chk_rows {
                let (h_uid, stamp, val) = cr?;
                checkins_by_habit.entry(h_uid).or_default().insert(stamp, val);
            }
        }

        let mut stmt = self.conn.prepare(
            "SELECT h.uid, h.name, h.section_uid, hs.name, COALESCE(h.goal, 1.0), h.unit, h.repeat_rrule,
                    h.total_checkins, h.status, h.icon, h.color, h.start_date, h.target_days,
                    COALESCE(h.auto_journal, 0), h.reminders_json, h.encouragement,
                    COALESCE(h.jedi_kind, 'practice'), COALESCE(h.input_mode, 'boolean')
             FROM habits h
             LEFT JOIN habit_sections hs ON hs.uid = h.section_uid
             ORDER BY CASE WHEN h.status = 'active' THEN 0 ELSE 1 END, COALESCE(hs.sort_order, 0) ASC, h.name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let uid: String = r.get(0)?;
                let goal: f64 = r.get(4)?;
                let jedi_kind: String = r.get::<_, String>(16).unwrap_or_else(|_| "practice".into());
                let input_mode: String = r.get::<_, String>(17).unwrap_or_else(|_| "boolean".into());
                let stamp_map = checkins_by_habit.get(&uid);
                let today_val = stamp_map.and_then(|m| m.get(&today_stamp).copied()).unwrap_or(0.0);
                let last_7_days: Vec<HabitDayDto> = day_dates
                    .iter()
                    .map(|(date, st)| {
                        let v = stamp_map.and_then(|m| m.get(st).copied()).unwrap_or(0.0);
                        HabitDayDto {
                            date: date.clone(),
                            stamp: *st,
                            done: crate::jedi::is_habit_day_recorded(&jedi_kind, v, goal),
                        }
                    })
                    .collect();
                let mut streak = 0i64;
                for offset in 0..365 {
                    let d = today - Duration::days(offset);
                    let st: i64 = d.format("%Y%m%d").to_string().parse().unwrap_or(0);
                    let v = stamp_map.and_then(|m| m.get(&st).copied()).unwrap_or(0.0);
                    if crate::jedi::is_habit_day_recorded(&jedi_kind, v, goal) {
                        streak += 1;
                    } else if offset == 0 {
                        continue;
                    } else {
                        break;
                    }
                }
                let rem_raw: String = r.get::<_, String>(14).unwrap_or_else(|_| "[]".into());
                Ok(HabitViewDto {
                    uid,
                    name: r.get(1)?,
                    section_uid: r.get(2)?,
                    section_name: r.get(3)?,
                    goal,
                    unit: r.get(5)?,
                    repeat_rrule: r.get(6)?,
                    total_checkins: r.get(7)?,
                    status: r.get(8)?,
                    checked_today: crate::jedi::is_habit_day_recorded(&jedi_kind, today_val, goal),
                    today_value: today_val,
                    current_streak: streak,
                    last_7_days,
                    icon: r.get(9)?,
                    color: r.get(10)?,
                    start_date: r.get(11)?,
                    target_days: r.get(12)?,
                    auto_journal: r.get::<_, i64>(13).unwrap_or(0) != 0,
                    reminders: serde_json::from_str(&rem_raw).unwrap_or_default(),
                    encouragement: r.get(15)?,
                    jedi_kind,
                    input_mode,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn save_habit_full(&mut self, inp: &HabitSaveInputDto) -> Result<HabitViewDto> {
        let clean = inp.name.trim();
        anyhow::ensure!(!clean.is_empty(), "Название привычки не может быть пустым");
        let existing_uid = inp
            .uid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let uid = existing_uid.clone().unwrap_or_else(|| format!("hab_{}", Uuid::now_v7().simple()));
        let now = Utc::now().to_rfc3339();
        let safe_goal = if inp.goal > 0.0 { inp.goal } else { 1.0 };
        let safe_step = if inp.step > 0.0 { inp.step } else { 1.0 };
        let unit_clean = inp.unit.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let rrule_clean = inp.repeat_rrule.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let icon_clean = inp.icon.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let color_clean = inp.color.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let start_clean = inp.start_date.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let enc_clean = inp.encouragement.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let htype = inp.habit_type.as_deref().unwrap_or(if safe_goal > 1.0 { "Real" } else { "Boolean" });
        let rem_json = serde_json::to_string(&inp.reminders)?;

        let section_uid: Option<String> = match inp.section_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(sec_name) => {
                let found: Option<String> = self
                    .conn
                    .query_row("SELECT uid FROM habit_sections WHERE LOWER(name) = LOWER(?1) LIMIT 1", [sec_name], |r| r.get(0))
                    .optional()?;
                if let Some(suid) = found {
                    Some(suid)
                } else {
                    let suid = format!("hsec_{}", Uuid::now_v7().simple());
                    let max_so: i64 = self.conn.query_row("SELECT COALESCE(MAX(sort_order), 0) FROM habit_sections", [], |r| r.get(0)).unwrap_or(0);
                    let so = max_so + 100;
                    self.conn.execute(
                        "INSERT INTO habit_sections(uid, raw_name, name, sort_order) VALUES (?1, ?2, ?2, ?3)",
                        params![suid, sec_name, so],
                    )?;
                    let hlc_sec = self.next_hlc();
                    let tx_sec = self.conn.savepoint()?;
                    Self::append_op_tx(
                        &tx_sec,
                        &hlc_sec,
                        "habit_section",
                        &suid,
                        OpKind::Upsert,
                        &serde_json::json!({ "uid": suid, "raw_name": sec_name, "name": sec_name, "sort_order": so }),
                    )?;
                    tx_sec.commit()?;
                    self.persist_hlc()?;
                    Some(suid)
                }
            }
            None => None,
        };

        let existing_meta: Option<(i64, String, Option<String>)> = self
            .conn
            .query_row("SELECT total_checkins, status, created_at FROM habits WHERE uid = ?1", [&uid], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let (total_checkins, status, created_at) = existing_meta.unwrap_or((0, "active".into(), Some(now.clone())));

        let hlc = self.next_hlc();
        let jedi_kind = match inp.jedi_kind.as_str() {
            "vaccine" | "indicator" => inp.jedi_kind.as_str(),
            _ => "practice",
        };
        let input_mode = match inp.input_mode.as_str() {
            "scale_1_10" | "number" => inp.input_mode.as_str(),
            _ => "boolean",
        };
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO habits(uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, total_checkins, status, encouragement, created_at, icon, color, start_date, target_days, auto_journal, jedi_kind, input_mode)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
             ON CONFLICT(uid) DO UPDATE SET
                name = excluded.name,
                section_uid = excluded.section_uid,
                habit_type = excluded.habit_type,
                goal = excluded.goal,
                step = excluded.step,
                unit = excluded.unit,
                repeat_rrule = excluded.repeat_rrule,
                reminders_json = excluded.reminders_json,
                encouragement = excluded.encouragement,
                icon = excluded.icon,
                color = excluded.color,
                start_date = excluded.start_date,
                target_days = excluded.target_days,
                auto_journal = excluded.auto_journal,
                jedi_kind = excluded.jedi_kind,
                input_mode = excluded.input_mode",
            params![
                uid, clean, section_uid, htype, safe_goal, safe_step, unit_clean, rrule_clean,
                rem_json, total_checkins, status, enc_clean, created_at, icon_clean, color_clean,
                start_clean, inp.target_days, if inp.auto_journal { 1 } else { 0 },
                jedi_kind, input_mode
            ],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "habit",
            &uid,
            OpKind::Upsert,
            &serde_json::json!({
                "uid": uid,
                "name": clean,
                "section_uid": section_uid,
                "habit_type": htype,
                "goal": safe_goal,
                "step": safe_step,
                "unit": unit_clean,
                "repeat_rrule": rrule_clean,
                "reminders": inp.reminders,
                "total_checkins": total_checkins,
                "status": status,
                "encouragement": enc_clean,
                "created_at": created_at,
                "icon": icon_clean,
                "color": color_clean,
                "start_date": start_clean,
                "target_days": inp.target_days,
                "auto_journal": inp.auto_journal,
                "jedi_kind": jedi_kind,
                "input_mode": input_mode,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.list_habits()?
            .into_iter()
            .find(|h| h.uid == uid)
            .context("habit disappeared after save_habit_full")
    }

    pub fn archive_habit(&mut self, uid: &str, archived: bool) -> Result<bool> {
        let next_status = if archived { "archived" } else { "active" };
        let arch_at = if archived { Some(Utc::now().to_rfc3339()) } else { None };
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let changed = tx.execute(
            "UPDATE habits SET status = ?2, archived_at = ?3 WHERE uid = ?1",
            params![uid, next_status, arch_at],
        )?;
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                "habit",
                uid,
                OpKind::Patch,
                &serde_json::json!({ "status": next_status, "archived_at": arch_at }),
            )?;
        }
        tx.commit()?;
        if changed > 0 {
            self.persist_hlc()?;
        }
        Ok(changed > 0)
    }

    pub fn delete_habit(&mut self, uid: &str) -> Result<bool> {
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM habit_checkins WHERE habit_uid = ?1", [uid])?;
        tx.execute("DELETE FROM habit_journal WHERE habit_uid = ?1", [uid])?;
        let changed = tx.execute("DELETE FROM habits WHERE uid = ?1", [uid])?;
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                "habit",
                uid,
                OpKind::Delete,
                &serde_json::json!({ "uid": uid }),
            )?;
        }
        tx.commit()?;
        if changed > 0 {
            self.persist_hlc()?;
        }
        Ok(changed > 0)
    }

    pub fn upsert_habit_journal(
        &mut self,
        habit_uid: &str,
        stamp: i64,
        mood: Option<&str>,
        note: &str,
    ) -> Result<HabitJournalEntryDto> {
        let now = Utc::now().to_rfc3339();
        let existing: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT uid, created_at FROM habit_journal WHERE habit_uid = ?1 AND stamp = ?2 LIMIT 1",
                params![habit_uid, stamp],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (uid, created_at) = existing.unwrap_or_else(|| (format!("hj_{}", Uuid::now_v7().simple()), now.clone()));
        let mood_clean = mood.map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let note_clean = note.trim().to_string();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO habit_journal(uid, habit_uid, stamp, mood, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(uid) DO UPDATE SET mood = excluded.mood, note = excluded.note, updated_at = excluded.updated_at",
            params![uid, habit_uid, stamp, mood_clean, note_clean, created_at, now],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "habit_journal",
            &uid,
            OpKind::Upsert,
            &serde_json::json!({
                "uid": uid,
                "habit_uid": habit_uid,
                "stamp": stamp,
                "mood": mood_clean,
                "note": note_clean,
                "created_at": created_at,
                "updated_at": now,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(HabitJournalEntryDto {
            uid,
            habit_uid: habit_uid.to_string(),
            stamp,
            mood: mood_clean,
            note: note_clean,
            created_at,
            updated_at: now,
        })
    }

    pub fn get_habit_month_detail(&self, uid: &str, year: i32, month: u32) -> Result<Option<HabitMonthDetailDto>> {
        let Some(habit) = self.list_habits()?.into_iter().find(|h| h.uid == uid) else {
            return Ok(None);
        };
        let month_clamped = month.clamp(1, 12);
        let first = chrono::NaiveDate::from_ymd_opt(year, month_clamped, 1)
            .unwrap_or_else(|| Utc::now().date_naive());
        let next_month = if month_clamped == 12 {
            chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
        } else {
            chrono::NaiveDate::from_ymd_opt(year, month_clamped + 1, 1).unwrap()
        };
        let days_in_month = (next_month - first).num_days() as u32;
        let min_stamp = year as i64 * 10000 + month_clamped as i64 * 100 + 1;
        let max_stamp = year as i64 * 10000 + month_clamped as i64 * 100 + days_in_month as i64;

        let mut all_map: std::collections::BTreeMap<i64, f64> = std::collections::BTreeMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT stamp, MAX(value) FROM habit_checkins WHERE habit_uid = ?1 GROUP BY stamp ORDER BY stamp ASC",
            )?;
            let rows = stmt.query_map([uid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?;
            for r in rows {
                let (st, val) = r?;
                all_map.insert(st, val);
            }
        }

        // Best streak across all recorded stamps
        let mut best_streak = 0i64;
        let mut cur_run = 0i64;
        let mut prev_date: Option<chrono::NaiveDate> = None;
        let mut total_volume = 0.0f64;
        for (st, val) in &all_map {
            if *val > 0.0 {
                total_volume += *val;
            }
            let done = crate::jedi::is_habit_day_recorded(&habit.jedi_kind, *val, habit.goal);
            let y = (*st / 10000) as i32;
            let m = ((*st / 100) % 100) as u32;
            let d = (*st % 100) as u32;
            if let Some(nd) = chrono::NaiveDate::from_ymd_opt(y, m, d) {
                if done {
                    if prev_date.map(|p| nd - p == Duration::days(1)).unwrap_or(false) {
                        cur_run += 1;
                    } else {
                        cur_run = 1;
                    }
                    if cur_run > best_streak {
                        best_streak = cur_run;
                    }
                    prev_date = Some(nd);
                } else {
                    cur_run = 0;
                    prev_date = None;
                }
            }
        }
        if habit.current_streak > best_streak {
            best_streak = habit.current_streak;
        }

        let mut days = Vec::with_capacity(days_in_month as usize);
        let mut monthly_checkins = 0i64;
        let mut monthly_volume = 0.0f64;
        for d_idx in 0..days_in_month {
            let dt = first + Duration::days(d_idx as i64);
            let stamp = dt.format("%Y%m%d").to_string().parse::<i64>().unwrap_or(0);
            let val = all_map.get(&stamp).copied().unwrap_or(0.0);
            let done = crate::jedi::is_habit_day_recorded(&habit.jedi_kind, val, habit.goal);
            if done {
                monthly_checkins += 1;
            }
            monthly_volume += val;
            days.push(HabitMonthDayDto {
                stamp,
                date: dt.format("%Y-%m-%d").to_string(),
                day: d_idx + 1,
                value: val,
                goal: habit.goal,
                done,
            });
        }
        let today = Utc::now().date_naive();
        let denom_days = if year == today.year() && month_clamped == today.month() {
            today.day().max(1) as f64
        } else {
            days_in_month.max(1) as f64
        };
        let monthly_rate_pct = ((monthly_checkins as f64 / denom_days) * 100.0).min(100.0).round();

        let mut j_stmt = self.conn.prepare(
            "SELECT uid, habit_uid, stamp, mood, note, created_at, updated_at
             FROM habit_journal WHERE habit_uid = ?1 AND stamp >= ?2 AND stamp <= ?3
             ORDER BY stamp DESC, updated_at DESC",
        )?;
        let journal = j_stmt
            .query_map(params![uid, min_stamp, max_stamp], |r| {
                Ok(HabitJournalEntryDto {
                    uid: r.get(0)?,
                    habit_uid: r.get(1)?,
                    stamp: r.get(2)?,
                    mood: r.get(3)?,
                    note: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok(Some(HabitMonthDetailDto {
            habit,
            year,
            month: month_clamped,
            monthly_checkins,
            monthly_rate_pct,
            best_streak,
            monthly_volume,
            total_volume,
            days,
            journal,
        }))
    }

    pub fn format_habit_markdown(&self, uid: &str, year: i32, month: u32) -> Result<String> {
        let det = self
            .get_habit_month_detail(uid, year, month)?
            .context("Привычка не найдена")?;
        let mut out = String::new();
        out.push_str("---\n");
        out.push_str(&format!("title: \"{}\"\n", det.habit.name.replace('"', "'")));
        out.push_str("type: habit-report\n");
        out.push_str(&format!("period: \"{:04}-{:02}\"\n", det.year, det.month));
        out.push_str("---\n\n");
        out.push_str(&format!("# {} {}\n\n", det.habit.icon.as_deref().unwrap_or("✨"), det.habit.name));
        out.push_str(&format!("- **Ежемесячная регистрация:** {} дн ({:.0}%)\n", det.monthly_checkins, det.monthly_rate_pct));
        out.push_str(&format!("- **Всего регистраций:** {}\n", det.habit.total_checkins));
        out.push_str(&format!("- **Текущая / Лучшая серия:** {} / {} дн\n", det.habit.current_streak, det.best_streak));
        out.push_str(&format!("- **Объём за месяц / всего:** {:.0} / {:.0} {}\n\n", det.monthly_volume, det.total_volume, det.habit.unit.as_deref().unwrap_or("")));
        out.push_str("## Отметки месяца\n\n| Дата | Статус | Значение |\n| --- | :---: | ---: |\n");
        for d in &det.days {
            if d.done || d.value > 0.0 {
                out.push_str(&format!("| {} | {} | {} / {} |\n", d.date, if d.done { "✅" } else { "▫️" }, d.value, d.goal));
            }
        }
        if !det.journal.is_empty() {
            out.push_str("\n## Журнал привычек\n\n");
            for j in &det.journal {
                out.push_str(&format!("- **{}** {}: {}\n", j.stamp, j.mood.as_deref().unwrap_or(""), j.note));
            }
        }
        Ok(out)
    }

    pub fn import_focus_history_json(&mut self, raw_json: &str) -> Result<FocusImportSummaryDto> {
        let root: serde_json::Value =
            serde_json::from_str(raw_json).context("Файл истории фокуса не является корректным JSON")?;
        let arr: Vec<serde_json::Value> = if let Some(a) = root.as_array() {
            a.clone()
        } else if let Some(a) = root.get("pomos").and_then(|v| v.as_array()) {
            a.clone()
        } else if let Some(a) = root.get("data").and_then(|v| v.as_array()) {
            a.clone()
        } else if let Some(a) = root.get("records").and_then(|v| v.as_array()) {
            a.clone()
        } else {
            anyhow::bail!("Ожидался JSON-массив или объект с полем pomos/data/records");
        };

        let (prev_base_cnt, prev_base_min): (i64, i64) = self
            .conn
            .query_row("SELECT total_count, total_minutes FROM focus_stats_baseline WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap_or((0, 0));

        let normalize_iso = |s: &str| -> Option<String> {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                return Some(dt.with_timezone(&Utc).to_rfc3339());
            }
            // TickTick format like 2026-12-17T11:15:00.000+0000
            if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%.f%z") {
                return Some(dt.with_timezone(&Utc).to_rfc3339());
            }
            if let Ok(dt) = DateTime::parse_from_str(trimmed, "%Y-%m-%dT%H:%M:%S%z") {
                return Some(dt.with_timezone(&Utc).to_rfc3339());
            }
            None
        };

        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let mut imported = 0usize;
        let mut skipped_duplicates = 0usize;
        let mut total_secs_imported = 0i64;

        for rec in &arr {
            let status = rec.get("status").and_then(|v| v.as_i64()).unwrap_or(1);
            if status != 1 && status != 0 {
                continue;
            }
            let st_raw = rec.get("startTime").or_else(|| rec.get("started_at")).and_then(|v| v.as_str());
            let en_raw = rec.get("endTime").or_else(|| rec.get("ended_at")).and_then(|v| v.as_str());
            let Some(raw_st_iso) = st_raw.and_then(normalize_iso) else { continue };
            let en_iso_opt = en_raw.and_then(normalize_iso);

            let span_sec_opt = en_iso_opt.as_ref().and_then(|en_iso| {
                let s_ms = parse_rfc3339_ms(&raw_st_iso)?;
                let e_ms = parse_rfc3339_ms(en_iso)?;
                let pause_sec = rec.get("pauseDuration").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
                let diff = (e_ms - s_ms) / 1000 - pause_sec;
                if diff >= 30 {
                    Some(diff)
                } else {
                    None
                }
            });
            // Legacy TickTick pomodoros (2019-2020) sometimes store epoch 1970-01-01 at top level while holding real timestamp inside tasks[0].startTime
            let st_iso = if raw_st_iso.starts_with("1970-") {
                rec.get("tasks")
                    .and_then(|t| t.as_array())
                    .and_then(|a| a.first())
                    .and_then(|x| x.get("startTime"))
                    .and_then(|v| v.as_str())
                    .and_then(normalize_iso)
                    .or_else(|| en_iso_opt.clone())
                    .unwrap_or(raw_st_iso)
            } else {
                raw_st_iso
            };

            let dur_sec: i64 = if let Some(d) = rec.get("duration_sec").and_then(|v| v.as_i64()) {
                d.max(60)
            } else if let Some(d) = rec.get("duration").and_then(|v| v.as_i64()) {
                if let Some(span) = span_sec_opt {
                    if (d - span).abs() <= (d * 60 - span).abs() {
                        d.max(60)
                    } else {
                        (d * 60).max(60)
                    }
                } else if d > 300 {
                    d.max(60)
                } else {
                    (d * 60).max(60)
                }
            } else if let Some(span) = span_sec_opt {
                span.max(60)
            } else {
                1500
            };
            let en_iso = en_iso_opt.unwrap_or_else(|| {
                DateTime::parse_from_rfc3339(&st_iso)
                    .map(|dt| (dt.with_timezone(&Utc) + Duration::seconds(dur_sec)).to_rfc3339())
                    .unwrap_or_else(|_| st_iso.clone())
            });

            let id = rec
                .get("id")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("imp_{}", Uuid::now_v7().simple()));

            let item_uid_cand = rec
                .get("item_uid")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    rec.get("tasks")
                        .and_then(|t| t.as_array())
                        .and_then(|a| a.first())
                        .and_then(|x| x.get("taskId"))
                        .and_then(|v| v.as_str())
                });
            let valid_item_uid: Option<String> = match item_uid_cand {
                Some(u) if !u.trim().is_empty() => tx
                    .query_row("SELECT uid FROM items WHERE uid = ?1 OR source_id = ?1 LIMIT 1", [u.trim()], |r| r.get(0))
                    .optional()?,
                _ => None,
            };
            let mode = rec
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| {
                    if rec.get("type").and_then(|v| v.as_i64()) == Some(1) {
                        "stopwatch"
                    } else {
                        "pomo"
                    }
                });

            let changed = tx.execute(
                "INSERT OR IGNORE INTO focus_sessions_log(id, item_uid, started_at, ended_at, duration_sec, mode, completed)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
                params![id, valid_item_uid, st_iso, en_iso, dur_sec, mode],
            )?;
            if changed > 0 {
                imported += 1;
                total_secs_imported += dur_sec;
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "focus_session",
                    &id,
                    OpKind::Upsert,
                    &serde_json::json!({
                        "id": id,
                        "item_uid": valid_item_uid,
                        "started_at": st_iso,
                        "ended_at": en_iso,
                        "duration_sec": dur_sec,
                        "mode": mode,
                    }),
                )?;
            } else {
                skipped_duplicates += 1;
            }
        }

        let mins_imported = total_secs_imported / 60;
        if imported > 0 && prev_base_cnt > 0 {
            let new_base_cnt = (prev_base_cnt - imported as i64).max(0);
            let new_base_min = (prev_base_min - mins_imported).max(0);
            tx.execute(
                "UPDATE focus_stats_baseline SET total_count = ?1, total_minutes = ?2 WHERE id = 1",
                params![new_base_cnt, new_base_min],
            )?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "focus_baseline",
                "global",
                OpKind::Upsert,
                &serde_json::json!({
                    "total_count": new_base_cnt,
                    "total_minutes": new_base_min,
                }),
            )?;
        }

        tx.commit()?;
        if imported > 0 {
            self.persist_hlc()?;
        }

        Ok(FocusImportSummaryDto {
            imported,
            skipped_duplicates,
            total_minutes_imported: mins_imported,
        })
    }

    pub fn save_stats_report(&mut self, report: StatsReportDto) -> Result<StatsReportDto> {
        let id = if report.id.trim().is_empty() {
            format!("rep_{}", Uuid::now_v7().simple())
        } else {
            report.id.clone()
        };
        let created_at = if report.created_at.trim().is_empty() {
            Utc::now().to_rfc3339()
        } else {
            report.created_at.clone()
        };
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO stats_reports(id, period_key, scope, title, summary_json, markdown, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                period_key = excluded.period_key,
                scope = excluded.scope,
                title = excluded.title,
                summary_json = excluded.summary_json,
                markdown = excluded.markdown",
            params![
                id,
                report.period_key,
                report.scope,
                report.title,
                report.summary_json,
                report.markdown,
                created_at
            ],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "stats_report",
            &id,
            OpKind::Upsert,
            &serde_json::json!({
                "id": id,
                "period_key": report.period_key,
                "scope": report.scope,
                "title": report.title,
                "summary_json": report.summary_json,
                "markdown": report.markdown,
                "created_at": created_at,
            }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(StatsReportDto {
            id,
            period_key: report.period_key,
            scope: report.scope,
            title: report.title,
            summary_json: report.summary_json,
            markdown: report.markdown,
            created_at,
        })
    }

    pub fn list_stats_reports(&self, limit: i64) -> Result<Vec<StatsReportDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, period_key, scope, title, summary_json, markdown, created_at
             FROM stats_reports ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit.clamp(1, 200)], |r| {
                Ok(StatsReportDto {
                    id: r.get(0)?,
                    period_key: r.get(1)?,
                    scope: r.get(2)?,
                    title: r.get(3)?,
                    summary_json: r.get(4)?,
                    markdown: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn toggle_habit_today(&mut self, habit_uid: &str) -> Result<Vec<HabitViewDto>> {
        let today = Local::now().date_naive();
        self.toggle_habit_for_date(habit_uid, today)
    }

    pub fn toggle_habit_for_date(&mut self, habit_uid: &str, today: NaiveDate) -> Result<Vec<HabitViewDto>> {
        let today_stamp = habit_date_stamp(today);
        self.toggle_habit_date(habit_uid, today_stamp)
    }

    pub fn toggle_habit_date(&mut self, habit_uid: &str, stamp: i64) -> Result<Vec<HabitViewDto>> {
        let goal: f64 = self
            .conn
            .query_row("SELECT COALESCE(goal, 1.0) FROM habits WHERE uid = ?1", [habit_uid], |r| r.get(0))
            .optional()?
            .unwrap_or(1.0);
        let existing: Option<(String, f64)> = self
            .conn
            .query_row(
                "SELECT uid, value FROM habit_checkins WHERE habit_uid = ?1 AND stamp = ?2 LIMIT 1",
                params![habit_uid, stamp],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        match existing {
            Some((chk_uid, val)) if val >= goal => {
                tx.execute("DELETE FROM habit_checkins WHERE uid = ?1", [&chk_uid])?;
                tx.execute(
                    "UPDATE habits SET total_checkins = MAX(0, total_checkins - 1) WHERE uid = ?1",
                    [habit_uid],
                )?;
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "habit_checkin",
                    &chk_uid,
                    OpKind::Delete,
                    &serde_json::json!({ "uid": chk_uid, "habit_uid": habit_uid, "stamp": stamp }),
                )?;
            }
            Some((chk_uid, _)) => {
                tx.execute(
                    "UPDATE habit_checkins SET value = ?2, status = 2, op_at = ?3 WHERE uid = ?1",
                    params![chk_uid, goal, now],
                )?;
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "habit_checkin",
                    &chk_uid,
                    OpKind::Upsert,
                    &serde_json::json!({
                        "uid": chk_uid,
                        "habit_uid": habit_uid,
                        "stamp": stamp,
                        "value": goal,
                        "goal": goal,
                        "status": 2,
                        "checkin_at": now,
                        "op_at": now,
                    }),
                )?;
            }
            None => {
                let chk_uid = Uuid::now_v7().simple().to_string();
                tx.execute(
                    "INSERT INTO habit_checkins(uid, habit_uid, stamp, value, goal, status, checkin_at, op_at)
                     VALUES (?1, ?2, ?3, ?4, ?4, 2, ?5, ?5)",
                    params![chk_uid, habit_uid, stamp, goal, now],
                )?;
                tx.execute(
                    "UPDATE habits SET total_checkins = total_checkins + 1 WHERE uid = ?1",
                    [habit_uid],
                )?;
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "habit_checkin",
                    &chk_uid,
                    OpKind::Upsert,
                    &serde_json::json!({
                        "uid": chk_uid,
                        "habit_uid": habit_uid,
                        "stamp": stamp,
                        "value": goal,
                        "goal": goal,
                        "status": 2,
                        "checkin_at": now,
                        "op_at": now,
                    }),
                )?;
            }
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.list_habits()
    }

    pub fn set_habit_checkin_value(
        &mut self,
        habit_uid: &str,
        stamp: i64,
        value: f64,
    ) -> Result<Vec<HabitViewDto>> {
        let clean_val = value.max(0.0);
        let goal: f64 = self
            .conn
            .query_row("SELECT COALESCE(goal, 1.0) FROM habits WHERE uid = ?1", [habit_uid], |r| r.get(0))
            .optional()?
            .unwrap_or(1.0_f64)
            .max(0.01_f64);
        let existing: Option<(String, f64, i64)> = self
            .conn
            .query_row(
                "SELECT uid, value, status FROM habit_checkins WHERE habit_uid = ?1 AND stamp = ?2 LIMIT 1",
                params![habit_uid, stamp],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let new_status: i64 = if clean_val >= goal { 2 } else { 0 };

        if clean_val <= 0.0 {
            if let Some((chk_uid, _, old_status)) = existing {
                tx.execute("DELETE FROM habit_checkins WHERE uid = ?1", [&chk_uid])?;
                if old_status == 2 {
                    tx.execute(
                        "UPDATE habits SET total_checkins = MAX(0, total_checkins - 1) WHERE uid = ?1",
                        [habit_uid],
                    )?;
                }
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "habit_checkin",
                    &chk_uid,
                    OpKind::Delete,
                    &serde_json::json!({ "uid": chk_uid, "habit_uid": habit_uid, "stamp": stamp }),
                )?;
            }
        } else if let Some((chk_uid, _, old_status)) = existing {
            tx.execute(
                "UPDATE habit_checkins SET value = ?2, goal = ?3, status = ?4, op_at = ?5 WHERE uid = ?1",
                params![chk_uid, clean_val, goal, new_status, now],
            )?;
            if old_status != 2 && new_status == 2 {
                tx.execute("UPDATE habits SET total_checkins = total_checkins + 1 WHERE uid = ?1", [habit_uid])?;
            } else if old_status == 2 && new_status != 2 {
                tx.execute("UPDATE habits SET total_checkins = MAX(0, total_checkins - 1) WHERE uid = ?1", [habit_uid])?;
            }
            Self::append_op_tx(
                &tx,
                &hlc,
                "habit_checkin",
                &chk_uid,
                OpKind::Upsert,
                &serde_json::json!({
                    "uid": chk_uid,
                    "habit_uid": habit_uid,
                    "stamp": stamp,
                    "value": clean_val,
                    "goal": goal,
                    "status": new_status,
                    "checkin_at": now,
                    "op_at": now,
                }),
            )?;
        } else {
            let chk_uid = Uuid::now_v7().simple().to_string();
            tx.execute(
                "INSERT INTO habit_checkins(uid, habit_uid, stamp, value, goal, status, checkin_at, op_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![chk_uid, habit_uid, stamp, clean_val, goal, new_status, now],
            )?;
            if new_status == 2 {
                tx.execute("UPDATE habits SET total_checkins = total_checkins + 1 WHERE uid = ?1", [habit_uid])?;
            }
            Self::append_op_tx(
                &tx,
                &hlc,
                "habit_checkin",
                &chk_uid,
                OpKind::Upsert,
                &serde_json::json!({
                    "uid": chk_uid,
                    "habit_uid": habit_uid,
                    "stamp": stamp,
                    "value": clean_val,
                    "goal": goal,
                    "status": new_status,
                    "checkin_at": now,
                    "op_at": now,
                }),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.list_habits()
    }

    pub fn drain_native_pending_actions(&mut self) -> Result<usize> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS native_pending_actions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                action TEXT NOT NULL,
                item_uid TEXT NOT NULL,
                payload TEXT,
                created_at TEXT NOT NULL
            );",
        )?;
        let pending: Vec<(i64, String, String, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, action, item_uid, created_at FROM native_pending_actions ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        if pending.is_empty() {
            return Ok(0);
        }
        let mut processed = 0usize;
        let stale_cutoff = Utc::now() - Duration::days(7);
        for (row_id, action, item_uid, created_at) in pending {
            self.conn.execute_batch("BEGIN IMMEDIATE;")?;
            let step_res: Result<bool> = (|| {
                if (action == "complete" || action == "cancel") && !item_uid.trim().is_empty() {
                    let status_opt: Option<String> = self
                        .conn
                        .query_row(
                            "SELECT status FROM items WHERE uid = ?1",
                            [&item_uid],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()?;
                    if let Some(cur_status) = status_opt {
                        // Atomically claim row inside BEGIN IMMEDIATE so concurrent drains cannot double-roll.
                        let claimed = self
                            .conn
                            .execute("DELETE FROM native_pending_actions WHERE id = ?1", [row_id])?;
                        if claimed == 0 {
                            return Ok(false);
                        }
                        if cur_status == "open" {
                            if action == "complete" {
                                let _ = self.toggle_complete(&item_uid)?;
                            } else {
                                let _ = self.set_item_status(&item_uid, "cancelled")?;
                            }
                            return Ok(true);
                        }
                        Ok(false)
                    } else {
                        // Item not yet pulled by Rust sync; keep fresh actions queued, treat unparseable timestamps as stale.
                        let is_stale = chrono::DateTime::parse_from_rfc3339(&created_at)
                            .map(|dt| dt.with_timezone(&Utc) < stale_cutoff)
                            .unwrap_or(true);
                        if is_stale {
                            self.conn
                                .execute("DELETE FROM native_pending_actions WHERE id = ?1", [row_id])?;
                        }
                        Ok(false)
                    }
                } else {
                    self.conn
                        .execute("DELETE FROM native_pending_actions WHERE id = ?1", [row_id])?;
                    Ok(false)
                }
            })();
            match step_res {
                Ok(did_process) => {
                    self.conn.execute_batch("COMMIT;")?;
                    if did_process {
                        processed += 1;
                    }
                }
                Err(e) => {
                    let _ = self.conn.execute_batch("ROLLBACK;");
                    return Err(e);
                }
            }
        }
        Ok(processed)
    }

    pub fn get_app_prefs(&self) -> Result<AppPrefsDto> {
        let mut prefs: AppPrefsDto = match self.get_setting("app_prefs_v1")? {
            Some(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            None => AppPrefsDto::default(),
        };
        prefs.theme = normalize_theme_id(&prefs.theme);
        #[cfg(target_os = "android")]
        normalize_ai_prefs_for_mobile(&mut prefs);
        Ok(prefs)
    }

    pub fn save_app_prefs(&mut self, prefs: &AppPrefsDto) -> Result<()> {
        let mut normalized = prefs.clone();
        normalized.theme = normalize_theme_id(&normalized.theme);
        let raw = serde_json::to_string(&normalized)?;
        let mut sanitized = normalized;
        sanitized.mcp.bearer_token.clear();
        sanitized.ai.api_key.clear();
        let sync_raw = serde_json::to_string(&sanitized)?;
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO app_settings(key, value) VALUES ('app_prefs_v1', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [&raw],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "app_setting",
            "app_prefs_v1",
            OpKind::Upsert,
            &serde_json::json!({ "key": "app_prefs_v1", "value": sync_raw }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(())
    }

    /// Local-only Telegram credentials & templates (NEVER replicated in sync op_log or snapshots).
    pub fn get_telegram_prefs(&self) -> Result<TelegramPrefsDto> {
        match self.get_setting("telegram_prefs")? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
            None => Ok(TelegramPrefsDto::default()),
        }
    }

    pub fn save_telegram_prefs(&self, prefs: &TelegramPrefsDto) -> Result<()> {
        let raw = serde_json::to_string(prefs)?;
        self.set_setting("telegram_prefs", &raw)
    }

    // ------------------------------------------------------------------------
    // Jedi Edition atomic helpers (Amendments #2, #3, #5)
    // ------------------------------------------------------------------------

    /// Moves a task between Jedi buckets atomically.
    /// Amendment #5: Hard timed meetings (`all_day == 0`) KEEP their `due_at`/`due_epoch_ms`
    /// when moved to `can_week`/`later`. Soft all-day tasks (`all_day == 1`) have their fake
    /// `due_at`/`due_epoch_ms`/`start_at` cleared on move to `can_week`/`later` so they never
    /// turn into red overdue tasks tomorrow.
    pub fn move_item_jedi_box(
        &mut self,
        uid: &str,
        target_box: &str,
        defer_until_ms: Option<i64>,
        tz_name: Option<&str>,
    ) -> Result<Option<ItemDetailDto>> {
        let cur: Option<(Option<String>, bool, Option<String>, String, String, String, String)> = self
            .conn
            .query_row(
                "SELECT i.due_at, i.all_day, i.timezone, i.kind, i.status, i.list_uid, COALESCE(l.kind, 'task')
                 FROM items i
                 LEFT JOIN lists l ON l.uid = i.list_uid
                 WHERE i.uid = ?1",
                [uid],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get::<_, i64>(1)? != 0,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()?;
        let Some((cur_due, all_day, item_tz, item_kind, item_status, item_list_uid, list_kind)) = cur else {
            return Ok(None);
        };
        if item_kind == "note" || list_kind == "note" || item_status != "open" {
            return Ok(None);
        }
        let is_inbox_item = item_list_uid == "inbox" || item_list_uid.starts_with("inbox");
        let moved_list_info: Option<(String, String)> = if is_inbox_item {
            let pref_list = self
                .get_app_prefs()
                .ok()
                .and_then(|p| p.defaults.default_list_uid)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let valid_pref = pref_list.and_then(|cand| {
                self.conn
                    .query_row(
                        "SELECT uid, name FROM lists
                         WHERE uid = ?1
                           AND COALESCE(archived, 0) = 0
                           AND uid != 'inbox' AND uid NOT LIKE 'inbox%'
                           AND COALESCE(kind, 'task') != 'note'
                           AND COALESCE(list_role, 'standard') != 'incubator'
                           AND COALESCE(smart_list_visibility, 'all') != 'hide'
                         LIMIT 1",
                        [&cand],
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                    )
                    .optional()
                    .ok()
                    .flatten()
            });
            if let Some(info_ok) = valid_pref {
                Some(info_ok)
            } else {
                let found = self
                    .conn
                    .query_row(
                        "SELECT uid, name FROM lists
                         WHERE COALESCE(archived, 0) = 0
                           AND uid != 'inbox' AND uid NOT LIKE 'inbox%'
                           AND COALESCE(kind, 'task') != 'note'
                           AND COALESCE(list_role, 'standard') != 'incubator'
                           AND COALESCE(smart_list_visibility, 'all') != 'hide'
                         ORDER BY COALESCE(sort_order, 0) ASC, name ASC
                         LIMIT 1",
                        [],
                        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                    )
                    .optional()?;
                if found.is_some() {
                    found
                } else {
                    let fallback_name = if self
                        .get_app_prefs()
                        .map(|p| p.language == "en")
                        .unwrap_or(false)
                    {
                        "Tasks"
                    } else {
                        "Задачи"
                    };
                    Some(("tasks".to_string(), fallback_name.to_string()))
                }
            }
        } else {
            None
        };
        let eff_tz = item_tz.as_deref().or(tz_name);
        let today = crate::jedi::resolve_today_date(eff_tz);
        let now = Utc::now().to_rfc3339();
        let next_box: Option<&str>;
        let mut next_due = cur_due.clone();
        let mut next_start_override: Option<Option<String>> = None;
        let next_defer: Option<i64>;

        match target_box {
            "must_today" => {
                next_box = Some("must_today");
                next_defer = None;
                let tod = if !all_day {
                    cur_due
                        .as_deref()
                        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                        .map(|dt| match eff_tz.map(str::trim).filter(|s| !s.is_empty()) {
                            Some(t) => dt.with_timezone(&parse_tz(Some(t))).time(),
                            None => dt.with_timezone(&Local).time(),
                        })
                        .unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).unwrap())
                } else {
                    NaiveTime::from_hms_opt(0, 0, 0).unwrap()
                };
                let iso = crate::jedi::civil_to_utc_rfc3339(today, tod, eff_tz);
                next_due = Some(iso.clone());
                next_start_override = Some(Some(iso));
            }
            "can_week" => {
                next_box = Some("can_week");
                next_defer = None;
                if all_day {
                    next_due = None;
                    next_start_override = Some(None);
                }
            }
            "later" => {
                next_box = Some("later");
                next_defer = defer_until_ms;
                if all_day {
                    next_due = None;
                    next_start_override = Some(None);
                }
            }
            "auto" | "" => {
                next_box = None;
                next_defer = None;
            }
            other => anyhow::bail!("Неизвестная джедайская коробочка: {other}"),
        }

        let next_due_ms = next_due.as_deref().and_then(parse_rfc3339_ms);
        let list_hlc = if moved_list_info.as_ref().map(|(u, _)| u.as_str()) == Some("tasks") {
            Some(self.next_hlc())
        } else {
            None
        };
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        if let Some((ref target_list, ref target_name)) = moved_list_info {
            if target_list == "tasks" {
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO lists(uid, source, source_id, name, kind, view_mode, archived, sort_order, smart_list_visibility, list_role, is_work_scope)
                     VALUES ('tasks', 'ticklite', 'tasks', ?1, 'task', 'list', 0, 0, 'all', 'standard', 0)",
                    [target_name],
                )?;
                if inserted > 0 {
                    if let Some(ref lhlc) = list_hlc {
                        let list_payload = serde_json::json!({
                            "uid": "tasks",
                            "source": "ticklite",
                            "source_id": "tasks",
                            "name": target_name,
                            "kind": "task",
                            "view_mode": "list",
                            "archived": false,
                            "sort_order": 0,
                            "smart_list_visibility": "all",
                            "list_role": "standard",
                            "is_work_scope": false,
                        });
                        Self::append_op_tx(&tx, lhlc, "list", "tasks", OpKind::Upsert, &list_payload)?;
                    }
                }
            }
            tx.execute(
                "UPDATE items SET list_uid = ?2, list_name = ?3, section_uid = NULL, section_name = NULL WHERE uid = ?1",
                params![uid, target_list, target_name],
            )?;
        }
        if let Some(ref st_ovr) = next_start_override {
            tx.execute(
                "UPDATE items SET jedi_box = ?2, defer_until = ?3, due_at = ?4, due_epoch_ms = ?5, start_at = ?6, updated_at = ?7 WHERE uid = ?1",
                params![uid, next_box, next_defer, next_due, next_due_ms, st_ovr, now],
            )?;
        } else {
            tx.execute(
                "UPDATE items SET jedi_box = ?2, defer_until = ?3, due_at = ?4, due_epoch_ms = ?5, updated_at = ?6 WHERE uid = ?1",
                params![uid, next_box, next_defer, next_due, next_due_ms, now],
            )?;
        }
        Self::rebuild_pending_reminders_for_item_tx(&tx, uid)?;
        Self::record_activity_conn(&tx, uid, "jedi_box_changed", Some(target_box))?;
        let mut payload = serde_json::json!({
            "jedi_box": next_box,
            "defer_until": next_defer,
            "due_at": next_due,
            "updated_at": now,
        });
        if let Some((ref target_list, ref target_name)) = moved_list_info {
            payload["list_uid"] = serde_json::json!(target_list);
            payload["list_name"] = serde_json::json!(target_name);
            payload["section_uid"] = serde_json::Value::Null;
            payload["section_name"] = serde_json::Value::Null;
        }
        if let Some(st_ovr) = next_start_override {
            payload["start_at"] = serde_json::json!(st_ovr);
        }
        Self::append_op_tx(&tx, &hlc, "item", uid, OpKind::Patch, &payload)?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn set_item_jedi_fields(
        &mut self,
        uid: &str,
        jedi_box: Option<Option<&str>>,
        is_green: Option<bool>,
        is_project: Option<bool>,
        defer_until: Option<Option<i64>>,
        repeat_mode: Option<&str>,
        mark_rephrased: bool,
    ) -> Result<Option<ItemDetailDto>> {
        let exists: bool = self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM items WHERE uid = ?1)", [uid], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            != 0;
        if !exists {
            return Ok(None);
        }
        let now = Utc::now().to_rfc3339();
        let now_ms = Utc::now().timestamp_millis();
        let mut payload = serde_json::Map::new();
        payload.insert("updated_at".into(), serde_json::json!(now));
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        if let Some(jb) = jedi_box {
            tx.execute("UPDATE items SET jedi_box = ?2 WHERE uid = ?1", params![uid, jb])?;
            payload.insert("jedi_box".into(), serde_json::json!(jb));
        }
        if let Some(ig) = is_green {
            tx.execute("UPDATE items SET is_green = ?2 WHERE uid = ?1", params![uid, if ig { 1 } else { 0 }])?;
            payload.insert("is_green".into(), serde_json::json!(ig));
        }
        if let Some(ip) = is_project {
            tx.execute("UPDATE items SET is_project = ?2 WHERE uid = ?1", params![uid, if ip { 1 } else { 0 }])?;
            payload.insert("is_project".into(), serde_json::json!(ip));
        }
        if let Some(du) = defer_until {
            tx.execute("UPDATE items SET defer_until = ?2 WHERE uid = ?1", params![uid, du])?;
            payload.insert("defer_until".into(), serde_json::json!(du));
        }
        if let Some(rm) = repeat_mode {
            let norm = if rm == "after_completion" { "after_completion" } else { "calendar" };
            tx.execute("UPDATE items SET repeat_mode = ?2 WHERE uid = ?1", params![uid, norm])?;
            payload.insert("repeat_mode".into(), serde_json::json!(norm));
        }
        if mark_rephrased {
            tx.execute("UPDATE items SET last_rephrased_at = ?2 WHERE uid = ?1", params![uid, now_ms])?;
            payload.insert("last_rephrased_at".into(), serde_json::json!(now_ms));
        }
        tx.execute("UPDATE items SET updated_at = ?2 WHERE uid = ?1", params![uid, now])?;
        Self::append_op_tx(&tx, &hlc, "item", uid, OpKind::Patch, &serde_json::Value::Object(payload))?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(uid)
    }

    pub fn update_list_jedi_meta(
        &mut self,
        list_uid: &str,
        list_role: Option<&str>,
        smart_list_visibility: Option<&str>,
        is_work_scope: Option<bool>,
    ) -> Result<bool> {
        let exists: bool = self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM lists WHERE uid = ?1)", [list_uid], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            != 0;
        if !exists {
            return Ok(false);
        }
        let mut payload = serde_json::Map::new();
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        if let Some(lr) = list_role {
            let norm = match lr {
                "incubator" | "waiting" | "people_agenda" => lr,
                _ => "standard",
            };
            tx.execute("UPDATE lists SET list_role = ?2 WHERE uid = ?1", params![list_uid, norm])?;
            payload.insert("list_role".into(), serde_json::json!(norm));
        }
        if let Some(sv) = smart_list_visibility {
            let norm = if sv == "hide" { "hide" } else { "all" };
            tx.execute("UPDATE lists SET smart_list_visibility = ?2 WHERE uid = ?1", params![list_uid, norm])?;
            payload.insert("smart_list_visibility".into(), serde_json::json!(norm));
        }
        if let Some(ws) = is_work_scope {
            tx.execute("UPDATE lists SET is_work_scope = ?2 WHERE uid = ?1", params![list_uid, if ws { 1 } else { 0 }])?;
            payload.insert("is_work_scope".into(), serde_json::json!(ws));
        }
        if !payload.is_empty() {
            Self::append_op_tx(&tx, &hlc, "list", list_uid, OpKind::Patch, &serde_json::Value::Object(payload))?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        Ok(true)
    }

    /// Reads local daily reflection row (kept local-only in Iteration 1 per Amendment #2).
    pub fn get_jedi_reflection(&self, day_key: &str) -> Result<JediDailyReflectionDto> {
        let key = if day_key.trim().is_empty() {
            crate::jedi::local_today_key(None)
        } else {
            day_key.trim().to_string()
        };
        let row = self
            .conn
            .query_row(
                "SELECT day_key, gratitude_yesterday, morning_freshness, subjective_minute_sec,
                        inbox_zero_reached, no_list_day, created_at, updated_at
                 FROM jedi_daily_reflections WHERE day_key = ?1",
                [&key],
                |r| {
                    Ok(JediDailyReflectionDto {
                        day_key: r.get(0)?,
                        gratitude_yesterday: r.get(1)?,
                        morning_freshness: r.get(2)?,
                        subjective_minute_sec: r.get(3)?,
                        inbox_zero_reached: r.get::<_, i64>(4)? != 0,
                        no_list_day: r.get::<_, i64>(5)? != 0,
                        created_at: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or(JediDailyReflectionDto {
            day_key: key,
            ..Default::default()
        }))
    }

    /// Returns recent local-only daily reflections ordered by `day_key DESC`.
    pub fn list_jedi_reflections(&self, limit: usize) -> Result<Vec<JediDailyReflectionDto>> {
        let eff_limit = limit.clamp(1, 90) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT day_key, gratitude_yesterday, morning_freshness, subjective_minute_sec,
                    inbox_zero_reached, no_list_day, created_at, updated_at
             FROM jedi_daily_reflections
             ORDER BY day_key DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([eff_limit], |r| {
                Ok(JediDailyReflectionDto {
                    day_key: r.get(0)?,
                    gratitude_yesterday: r.get(1)?,
                    morning_freshness: r.get(2)?,
                    subjective_minute_sec: r.get(3)?,
                    inbox_zero_reached: r.get::<_, i64>(4)? != 0,
                    no_list_day: r.get::<_, i64>(5)? != 0,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Persists daily reflection strictly locally (NO `op_log` emit in Iteration 1 per Amendment #2
    /// so older Android APKs never advance past unknown reflection ops before Iteration 2).
    pub fn save_jedi_reflection(&mut self, inp: &JediDailyReflectionDto) -> Result<JediDailyReflectionDto> {
        let key = if inp.day_key.trim().is_empty() {
            crate::jedi::local_today_key(None)
        } else {
            inp.day_key.trim().to_string()
        };
        let now_ms = Utc::now().timestamp_millis();
        let existing_created: Option<i64> = self
            .conn
            .query_row(
                "SELECT created_at FROM jedi_daily_reflections WHERE day_key = ?1",
                [&key],
                |r| r.get(0),
            )
            .optional()?;
        let created_at = existing_created.unwrap_or(now_ms);
        self.conn.execute(
            "INSERT INTO jedi_daily_reflections(day_key, gratitude_yesterday, morning_freshness, subjective_minute_sec, inbox_zero_reached, no_list_day, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(day_key) DO UPDATE SET
                gratitude_yesterday = excluded.gratitude_yesterday,
                morning_freshness = COALESCE(excluded.morning_freshness, jedi_daily_reflections.morning_freshness),
                subjective_minute_sec = COALESCE(excluded.subjective_minute_sec, jedi_daily_reflections.subjective_minute_sec),
                inbox_zero_reached = MAX(jedi_daily_reflections.inbox_zero_reached, excluded.inbox_zero_reached),
                no_list_day = excluded.no_list_day,
                updated_at = excluded.updated_at",
            params![
                key,
                inp.gratitude_yesterday.trim(),
                inp.morning_freshness,
                inp.subjective_minute_sec,
                if inp.inbox_zero_reached { 1 } else { 0 },
                if inp.no_list_day { 1 } else { 0 },
                created_at,
                now_ms
            ],
        )?;
        self.get_jedi_reflection(&key)
    }

    pub fn create_waiting_followup_task(
        &mut self,
        source_uid: &str,
        tz_name: Option<&str>,
    ) -> Result<ItemDetailDto> {
        let src = self
            .get_item_detail(source_uid)?
            .context("Исходная задача не найдена")?;
        let waiting_list_uid: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM lists WHERE list_role = 'waiting' ORDER BY COALESCE(sort_order, 0) ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let target_list = match waiting_list_uid {
            Some(u) => u,
            None => {
                let created = self.save_list_full(&ListSaveInputDto {
                    uid: None,
                    name: "Долги".into(),
                    icon: Some("⏳".into()),
                    color: Some("#F59E0B".into()),
                    kind: "task".into(),
                    view_mode: Some("list".into()),
                    folder_name: None,
                    smart_list_visibility: "all".into(),
                    list_role: "waiting".into(),
                    is_work_scope: false,
                })?;
                created.uid
            }
        };
        let today = crate::jedi::resolve_today_date(tz_name);
        // Next Tuesday or Friday
        let mut next_check = today + Duration::days(1);
        while !matches!(next_check.weekday(), chrono::Weekday::Tue | chrono::Weekday::Fri) {
            next_check += Duration::days(1);
        }
        let due_iso = crate::jedi::civil_to_utc_rfc3339(
            next_check,
            NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
            tz_name,
        );
        let created = self.upsert_item(UpsertItemInput {
            uid: None,
            kind: Some("task".into()),
            title: format!("Проверить ответ: {}", src.title),
            desc: None,
            content: Some(format!("Контроль по задаче: {}", src.title)),
            list_uid: target_list,
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: Some(due_iso.clone()),
            due_at: Some(due_iso),
            all_day: Some(true),
            timezone: tz_name.map(String::from),
            repeat_rrule: None,
            reminders: None,
        })?;
        Ok(created)
    }

    pub fn list_window_groups(&self) -> Result<Vec<WindowGroupDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, hotkey, sort_order, windows_json, created_at, updated_at
             FROM window_groups ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let raw_win: String = r.get(4)?;
                let windows: Vec<WindowGroupMemberDto> =
                    serde_json::from_str(&raw_win).unwrap_or_default();
                Ok(WindowGroupDto {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    hotkey: r.get(2)?,
                    sort_order: r.get(3)?,
                    windows,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_window_group(&self, id: &str) -> Result<Option<WindowGroupDto>> {
        self.conn
            .query_row(
                "SELECT id, name, hotkey, sort_order, windows_json, created_at, updated_at FROM window_groups WHERE id = ?1",
                [id],
                |r| {
                    let raw_win: String = r.get(4)?;
                    let windows: Vec<WindowGroupMemberDto> =
                        serde_json::from_str(&raw_win).unwrap_or_default();
                    Ok(WindowGroupDto {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        hotkey: r.get(2)?,
                        sort_order: r.get(3)?,
                        windows,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn save_window_group(&mut self, mut grp: WindowGroupDto) -> Result<WindowGroupDto> {
        let now = Utc::now().to_rfc3339();
        if grp.id.trim().is_empty() {
            grp.id = format!("wg_{}", Uuid::now_v7().simple());
        }
        if grp.name.trim().is_empty() {
            grp.name = "Группа окон".into();
        } else {
            grp.name = grp.name.trim().to_string();
        }
        grp.hotkey = grp.hotkey.trim().to_string();
        // Deduplicate members while preserving the latest geometry for each logical window.
        let mut deduped: Vec<WindowGroupMemberDto> = Vec::with_capacity(grp.windows.len());
        for m in grp.windows.into_iter() {
            let existing_pos = deduped.iter().position(|ex| {
                if m.kind == "ticklite" && ex.kind == "ticklite" {
                    ex.target_kind.as_deref().unwrap_or("main")
                        == m.target_kind.as_deref().unwrap_or("main")
                        && ex.target_id.as_deref().unwrap_or("main")
                            == m.target_id.as_deref().unwrap_or("main")
                } else if m.kind == "external" && ex.kind == "external" {
                    let same_hwnd = m.hwnd.is_some() && m.hwnd == ex.hwnd;
                    let m_exp = m.explorer_path.as_deref().map(str::trim).filter(|s| !s.is_empty());
                    let ex_exp = ex.explorer_path.as_deref().map(str::trim).filter(|s| !s.is_empty());
                    let same_exe_title = if m_exp.is_some() || ex_exp.is_some() {
                        match (m_exp, ex_exp) {
                            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                            _ => false,
                        }
                    } else {
                        match (m.exe_name.as_deref(), ex.exe_name.as_deref()) {
                            (Some(a), Some(b)) => {
                                a.eq_ignore_ascii_case(b)
                                    && !m.title.trim().is_empty()
                                    && m.title.trim().to_lowercase() == ex.title.trim().to_lowercase()
                            }
                            _ => false,
                        }
                    };
                    same_hwnd || same_exe_title
                } else {
                    false
                }
            });
            if let Some(idx) = existing_pos {
                deduped[idx] = m;
            } else {
                deduped.push(m);
            }
        }
        grp.windows = deduped;
        let existing_created: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT created_at, sort_order FROM window_groups WHERE id = ?1",
                [&grp.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match existing_created {
            Some((ca, so)) => {
                grp.created_at = ca;
                if grp.sort_order == 0 {
                    grp.sort_order = so;
                }
            }
            None => {
                grp.created_at = now.clone();
                if grp.sort_order == 0 {
                    let max_so: i64 = self
                        .conn
                        .query_row("SELECT COALESCE(MAX(sort_order), 0) FROM window_groups", [], |r| r.get(0))
                        .unwrap_or(0);
                    grp.sort_order = max_so + 100;
                }
            }
        }
        grp.updated_at = now;
        let win_json = serde_json::to_string(&grp.windows)?;
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO window_groups(id, name, hotkey, sort_order, windows_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                hotkey = excluded.hotkey,
                sort_order = excluded.sort_order,
                windows_json = excluded.windows_json,
                updated_at = excluded.updated_at",
            params![
                grp.id,
                grp.name,
                grp.hotkey,
                grp.sort_order,
                win_json,
                grp.created_at,
                grp.updated_at
            ],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "window_group",
            &grp.id,
            OpKind::Upsert,
            &serde_json::to_value(&grp)?,
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(grp)
    }

    pub fn reorder_window_groups(&mut self, ordered_ids: &[String]) -> Result<Vec<WindowGroupDto>> {
        let existing = self.list_window_groups()?;
        let mut by_id: HashMap<String, WindowGroupDto> = existing
            .into_iter()
            .map(|g| (g.id.clone(), g))
            .collect();
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let mut ordered: Vec<WindowGroupDto> = Vec::with_capacity(by_id.len());
        let mut seen = HashSet::new();
        for id in ordered_ids {
            if seen.insert(id.clone()) {
                if let Some(grp) = by_id.remove(id) {
                    ordered.push(grp);
                }
            }
        }
        let mut leftovers: Vec<WindowGroupDto> = by_id.into_values().collect();
        leftovers.sort_by(|a, b| a.sort_order.cmp(&b.sort_order).then_with(|| a.created_at.cmp(&b.created_at)));
        ordered.extend(leftovers);

        let tx = self.conn.transaction()?;
        let mut any_changed = false;
        for (idx, grp) in ordered.iter_mut().enumerate() {
            let next_so = ((idx as i64) + 1) * 100;
            if grp.sort_order != next_so {
                grp.sort_order = next_so;
                grp.updated_at = now.clone();
                tx.execute(
                    "UPDATE window_groups SET sort_order = ?2, updated_at = ?3 WHERE id = ?1",
                    params![grp.id, grp.sort_order, grp.updated_at],
                )?;
                Self::append_op_tx(
                    &tx,
                    &hlc,
                    "window_group",
                    &grp.id,
                    OpKind::Upsert,
                    &serde_json::to_value(&*grp)?,
                )?;
                any_changed = true;
            }
        }
        tx.commit()?;
        if any_changed {
            self.persist_hlc()?;
        }
        Ok(ordered)
    }

    pub fn delete_window_group(&mut self, id: &str) -> Result<bool> {
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        let changed = tx.execute("DELETE FROM window_groups WHERE id = ?1", [id])?;
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                "window_group",
                id,
                OpKind::Delete,
                &serde_json::json!({ "id": id }),
            )?;
        }
        tx.commit()?;
        if changed > 0 {
            self.persist_hlc()?;
        }
        Ok(changed > 0)
    }

    pub fn poll_due_reminders(&mut self) -> Result<Vec<DueReminderDto>> {
        let now_dt = Utc::now();
        let now = Self::fmt_utc_z(now_dt);
        let stale_cutoff = Self::fmt_utc_z(now_dt - Duration::hours(48));
        // Silently expire ancient pending reminders (>48h old) so waking a PC never floods stale alerts.
        let _ = self.conn.execute(
            "UPDATE reminder_queue SET status = 'expired'
             WHERE status = 'pending'
               AND REPLACE(COALESCE(snoozed_until, trigger_at), '+00:00', 'Z') < ?1",
            [&stale_cutoff],
        );
        let mut stmt = self.conn.prepare(
            "SELECT r.id, r.item_uid,
                    CASE WHEN c.title IS NOT NULL THEN '[Чек-лист] ' || c.title || ' — ' || i.title ELSE i.title END,
                    r.trigger_at,
                    COALESCE(NULLIF(TRIM(i.content), ''), NULLIF(TRIM(i.desc_text), '')),
                    COALESCE(i.list_name, (SELECT l2.name FROM lists l2 WHERE l2.uid = i.list_uid)),
                    i.priority,
                    i.due_at,
                    COALESCE(i.all_day, 0),
                    COALESCE(l.is_work_scope, 0)
             FROM reminder_queue r
             JOIN items i ON i.uid = r.item_uid
             LEFT JOIN lists l ON l.uid = i.list_uid
             LEFT JOIN checklist_items c ON c.item_uid = r.item_uid AND c.id = r.checklist_id
             WHERE r.status = 'pending'
               AND REPLACE(COALESCE(r.snoozed_until, r.trigger_at), '+00:00', 'Z') <= ?1
               AND REPLACE(COALESCE(r.snoozed_until, r.trigger_at), '+00:00', 'Z') >= ?2
               AND i.status = 'open'
               AND (r.checklist_id IS NULL OR (c.id IS NOT NULL AND c.completed = 0))
             ORDER BY REPLACE(COALESCE(r.snoozed_until, r.trigger_at), '+00:00', 'Z') ASC
             LIMIT 10",
        )?;
        let mut due = stmt
            .query_map(params![&now, &stale_cutoff], |r| {
                let raw_desc: Option<String> = r.get(4)?;
                let desc_preview = raw_desc.map(|s| {
                    let trimmed = s.trim();
                    if trimmed.chars().count() > 360 {
                        let cut: String = trimmed.chars().take(360).collect();
                        format!("{cut}…")
                    } else {
                        trimmed.to_string()
                    }
                });
                let prio_i: i32 = r.get(6)?;
                Ok(DueReminderDto {
                    id: r.get(0)?,
                    item_uid: r.get(1)?,
                    title: r.get(2)?,
                    trigger_at: r.get(3)?,
                    desc_preview,
                    list_name: r.get(5)?,
                    priority: int_to_priority(prio_i).to_string(),
                    due_at: r.get(7)?,
                    all_day: r.get::<_, i64>(8).unwrap_or(0) != 0,
                    is_work_scope: r.get::<_, i64>(9).unwrap_or(0) != 0,
                    checklist: Vec::new(),
                    subtasks: Vec::new(),
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);

        for d in &mut due {
            if let Ok(mut cs) = self.conn.prepare(
                "SELECT id, title, completed, sort_order, completed_at, reminder_at
                 FROM checklist_items
                 WHERE item_uid = ?1
                 ORDER BY sort_order ASC, id ASC
                 LIMIT 10",
            ) {
                if let Ok(rows) = cs.query_map([&d.item_uid], |r| {
                    Ok(ChecklistItem {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        completed: r.get::<_, i64>(2)? != 0,
                        sort_order: r.get(3)?,
                        completed_at: r.get(4)?,
                        reminder_at: r.get(5)?,
                    })
                }) {
                    d.checklist = rows.filter_map(|x| x.ok()).collect();
                }
            }

            let sub_sql = format!(
                "{ITEM_SUMMARY_SELECT} WHERE i.parent_uid = ?1 AND i.status != 'trashed' ORDER BY COALESCE(i.sort_order, 0) ASC, i.created_at ASC LIMIT 6"
            );
            if let Ok(mut ss) = self.conn.prepare(&sub_sql) {
                if let Ok(rows) = ss.query_map([&d.item_uid], map_item_summary_row) {
                    d.subtasks = rows.filter_map(|x| x.ok()).collect();
                }
            }

            self.conn.execute(
                "UPDATE reminder_queue SET status = 'fired' WHERE id = ?1",
                [d.id],
            )?;
        }
        Ok(due)
    }

    pub fn snooze_reminder(&mut self, id: i64, minutes: i64) -> Result<Option<(String, String)>> {
        let row: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT item_uid, checklist_id FROM reminder_queue WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((item_uid, checklist_id)) = row else {
            return Ok(None);
        };

        let mins = minutes.max(1);
        let next_dt = Utc::now() + Duration::minutes(mins);
        let next_iso = Self::fmt_utc_z(next_dt);

        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE reminder_queue SET status = 'pending', snoozed_until = ?2 WHERE id = ?1",
            params![id, next_iso],
        )?;
        // Never mutate items.due_at / start_at / checklist reminder_at on snooze:
        // pre-reminder offsets (e.g. -PT1H) would otherwise recompute trigger_at = now
        // and immediately re-fire another toast.
        if checklist_id.is_some() {
            Self::record_activity_conn(&tx, &item_uid, "snoozed", Some(&format!("Чек-лист +{mins} мин")))?;
        } else {
            Self::record_activity_conn(&tx, &item_uid, "snoozed", Some(&format!("+{mins} мин")))?;
        }
        tx.commit()?;
        Ok(Some((item_uid, next_iso)))
    }

    pub fn get_sync_config(&self) -> Result<SyncConfigDto> {
        let endpoint_url = self.get_setting("sync_endpoint")?.unwrap_or_default();
        let has_token = self.get_setting("sync_token")?.map(|s| !s.is_empty()).unwrap_or(false);
        let last_pulled_seq: i64 = self
            .get_setting("sync_last_seq")?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let pending_ops: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM op_log WHERE synced = 0", [], |r| r.get(0))?;
        let account_username = self
            .get_setting("sync_account_username")?
            .filter(|s| !s.trim().is_empty());
        let account_label = self
            .get_setting("sync_account_label")?
            .filter(|s| !s.trim().is_empty());
        let tenant_id = self
            .get_setting("sync_tenant_id")?
            .filter(|s| !s.trim().is_empty());
        Ok(SyncConfigDto {
            endpoint_url,
            device_id: self.device_id.clone(),
            has_token,
            last_pulled_seq,
            pending_ops,
            account_username,
            account_label,
            tenant_id,
        })
    }

    pub fn pending_ops(&self, limit: usize) -> Result<Vec<(i64, SyncOp)>> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, op_id, hlc_wall_ms, hlc_counter, device_id, entity_type, entity_uid, op_kind, payload_json
             FROM op_log WHERE synced = 0 ORDER BY seq ASC LIMIT ?1",
        )?;
        let rows = stmt
            .query_map([limit as i64], |r| {
                let kind_str: String = r.get(7)?;
                let op_kind = match kind_str.as_str() {
                    "delete" => OpKind::Delete,
                    "patch" => OpKind::Patch,
                    _ => OpKind::Upsert,
                };
                let payload_str: String = r.get(8)?;
                let payload_json = serde_json::from_str(&payload_str).unwrap_or(serde_json::Value::Null);
                Ok((
                    r.get::<_, i64>(0)?,
                    SyncOp {
                        op_id: r.get(1)?,
                        hlc: HlcTimestamp::new(r.get(2)?, r.get(3)?, r.get::<_, String>(4)?),
                        entity_type: r.get(5)?,
                        entity_uid: r.get(6)?,
                        op_kind,
                        payload_json,
                        payload_enc_v1: None,
                    },
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_ops_synced(&self, max_seq: i64) -> Result<()> {
        self.conn.execute("UPDATE op_log SET synced = 1 WHERE seq <= ?1", [max_seq])?;
        Ok(())
    }

    fn get_entity_hlc(&self, entity_type: &str, entity_uid: &str) -> Result<Option<String>> {
        let direct: Option<String> = self
            .conn
            .query_row(
                "SELECT hlc_lex FROM sync_entity_hlc WHERE entity_type = ?1 AND entity_uid = ?2",
                params![entity_type, entity_uid],
                |r| r.get(0),
            )
            .optional()?;
        if direct.is_some() {
            return Ok(direct);
        }
        let fallback: Option<String> = self
            .conn
            .query_row(
                "SELECT MAX(hlc_lex) FROM op_log WHERE entity_type = ?1 AND entity_uid = ?2",
                params![entity_type, entity_uid],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(fallback)
    }

    fn set_entity_hlc(&self, entity_type: &str, entity_uid: &str, hlc_lex: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync_entity_hlc(entity_type, entity_uid, hlc_lex)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(entity_type, entity_uid) DO UPDATE SET
                hlc_lex = excluded.hlc_lex
             WHERE excluded.hlc_lex >= sync_entity_hlc.hlc_lex",
            params![entity_type, entity_uid, hlc_lex],
        )?;
        Ok(())
    }

    const ALL_ITEM_FIELD_GROUPS: &'static [&'static str] = &[
        "core",
        "kind",
        "status",
        "schedule",
        "priority",
        "pinned",
        "location",
        "parent",
        "tags",
        "sort_order",
        "ai_protected",
        "progress",
        "jedi",
    ];

    fn item_field_groups_for_op(op_kind: OpKind, payload: &serde_json::Value) -> Vec<&'static str> {
        if op_kind == OpKind::Delete {
            if payload.get("hard_delete").and_then(|v| v.as_bool()) == Some(true) {
                return Self::ALL_ITEM_FIELD_GROUPS.to_vec();
            }
            return vec!["status"];
        }
        if op_kind == OpKind::Upsert || payload.get("title").is_some() {
            return Self::ALL_ITEM_FIELD_GROUPS.to_vec();
        }
        let mut groups = Vec::new();
        if payload.get("desc").is_some() || payload.get("content").is_some() {
            groups.push("core");
        }
        if payload.get("kind").is_some() {
            groups.push("kind");
        }
        if payload.get("status").is_some()
            || payload.get("completed_at").is_some()
            || payload.get("deleted_at").is_some()
        {
            groups.push("status");
        }
        if payload.get("due_at").is_some()
            || payload.get("start_at").is_some()
            || payload.get("all_day").is_some()
            || payload.get("timezone").is_some()
            || payload.get("repeat_rrule").is_some()
            || payload.get("reminders").is_some()
        {
            groups.push("schedule");
        }
        if payload.get("priority").is_some() {
            groups.push("priority");
        }
        if payload.get("pinned").is_some() {
            groups.push("pinned");
        }
        if payload.get("list_uid").is_some()
            || payload.get("section_uid").is_some()
            || payload.get("folder_uid").is_some()
        {
            groups.push("location");
        }
        if payload.get("parent_uid").is_some() {
            groups.push("parent");
        }
        if payload.get("tags").is_some() {
            groups.push("tags");
        }
        if payload.get("sort_order").is_some() {
            groups.push("sort_order");
        }
        if payload.get("ai_protected").is_some() {
            groups.push("ai_protected");
        }
        if payload.get("progress").is_some() {
            groups.push("progress");
        }
        if payload.get("jedi_box").is_some()
            || payload.get("is_green").is_some()
            || payload.get("is_project").is_some()
            || payload.get("defer_until").is_some()
            || payload.get("last_rephrased_at").is_some()
            || payload.get("repeat_mode").is_some()
        {
            groups.push("jedi");
        }
        groups
    }

    fn get_item_field_hlc_conn(
        conn: &Connection,
        item_uid: &str,
        group: &str,
    ) -> Result<Option<String>> {
        let direct: Option<String> = conn
            .query_row(
                "SELECT hlc_lex FROM sync_item_field_hlc WHERE item_uid = ?1 AND field_group = ?2",
                params![item_uid, group],
                |r| r.get(0),
            )
            .optional()?;
        if direct.is_some() {
            return Ok(direct);
        }
        // Fallback ONLY to legacy sync_entity_hlc (never MAX(op_log) which contaminates disjoint fields).
        let legacy: Option<String> = conn
            .query_row(
                "SELECT hlc_lex FROM sync_entity_hlc WHERE entity_type = 'item' AND entity_uid = ?1",
                [item_uid],
                |r| r.get(0),
            )
            .optional()?;
        Ok(legacy)
    }

    fn set_item_field_hlc_conn(
        conn: &Connection,
        item_uid: &str,
        group: &str,
        hlc_lex: &str,
    ) -> Result<()> {
        conn.execute(
            "INSERT INTO sync_item_field_hlc(item_uid, field_group, hlc_lex)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(item_uid, field_group) DO UPDATE SET
                hlc_lex = excluded.hlc_lex
             WHERE excluded.hlc_lex >= sync_item_field_hlc.hlc_lex",
            params![item_uid, group, hlc_lex],
        )?;
        Ok(())
    }

    pub fn apply_remote_ops(&mut self, ops: &[SyncOp]) -> Result<usize> {
        let mut applied = 0usize;
        let mut touched_item_uids: HashSet<String> = HashSet::new();
        let now_ms = Utc::now().timestamp_millis();
        for op in ops {
            self.hlc.receive(&op.hlc, now_ms);
            let remote_lex = op.hlc.to_lex_key();
            if op.entity_type == "item" {
                let exists: Option<String> = self
                    .conn
                    .query_row("SELECT updated_at FROM items WHERE uid = ?1", [&op.entity_uid], |r| r.get(0))
                    .optional()?;
                let can_apply = |conn: &Connection, group: &str| -> Result<bool> {
                    match Self::get_item_field_hlc_conn(conn, &op.entity_uid, group)? {
                        Some(ll) => Ok(remote_lex.as_str() >= ll.as_str()),
                        None => Ok(true),
                    }
                };
                if op.op_kind == OpKind::Delete {
                    let hard_delete = op
                        .payload_json
                        .get("hard_delete")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if hard_delete {
                        if exists.is_none() || can_apply(&self.conn, "status")? {
                            self.conn.execute("DELETE FROM checklist_items WHERE item_uid = ?1", [&op.entity_uid])?;
                            self.conn.execute("DELETE FROM item_tags WHERE item_uid = ?1", [&op.entity_uid])?;
                            self.conn.execute("DELETE FROM attachments WHERE item_uid = ?1", [&op.entity_uid])?;
                            self.conn.execute("DELETE FROM reminder_queue WHERE item_uid = ?1", [&op.entity_uid])?;
                            self.conn.execute("DELETE FROM items WHERE uid = ?1", [&op.entity_uid])?;
                            for g in Self::ALL_ITEM_FIELD_GROUPS {
                                Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, g, &remote_lex)?;
                            }
                            touched_item_uids.remove(&op.entity_uid);
                            applied += 1;
                        }
                    } else if exists.is_none() || can_apply(&self.conn, "status")? {
                        let del_at = op.payload_json.get("deleted_at").and_then(|v| v.as_str()).unwrap_or("");
                        self.conn.execute(
                            "UPDATE items SET status = 'trashed', deleted_at = ?2 WHERE uid = ?1",
                            params![op.entity_uid, del_at],
                        )?;
                        Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "status", &remote_lex)?;
                        touched_item_uids.insert(op.entity_uid.clone());
                        applied += 1;
                    }
                } else if let Some(title) = op.payload_json.get("title").and_then(|v| v.as_str()) {
                    let kind = op.payload_json.get("kind").and_then(|v| v.as_str()).unwrap_or("task");
                    let list_uid = op
                        .payload_json
                        .get("list_uid")
                        .and_then(|v| v.as_str())
                        .unwrap_or("inbox");
                    let status = op
                        .payload_json
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("open");
                    let prio_i = priority_to_int(
                        op.payload_json
                            .get("priority")
                            .and_then(|v| v.as_str())
                            .unwrap_or("none"),
                    );
                    let pinned = op.payload_json.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);
                    let content = op.payload_json.get("content").and_then(|v| v.as_str());
                    let desc = op.payload_json.get("desc").and_then(|v| v.as_str());
                    let list_name = op.payload_json.get("list_name").and_then(|v| v.as_str());
                    let section_uid = op.payload_json.get("section_uid").and_then(|v| v.as_str());
                    let section_name = op.payload_json.get("section_name").and_then(|v| v.as_str());
                    let has_folder_key = op.payload_json.as_object().is_some_and(|m| m.contains_key("folder_uid"));
                    let folder_uid = op.payload_json.get("folder_uid").and_then(|v| v.as_str());
                    let due_at = op.payload_json.get("due_at").and_then(|v| v.as_str());
                    let due_ms = due_at.and_then(parse_rfc3339_ms);
                    let start_at = op.payload_json.get("start_at").and_then(|v| v.as_str());
                    let all_day = op.payload_json.get("all_day").and_then(|v| v.as_bool()).unwrap_or(false);
                    let timezone = op.payload_json.get("timezone").and_then(|v| v.as_str());
                    let parent_uid = op.payload_json.get("parent_uid").and_then(|v| v.as_str());
                    let repeat_rrule = op.payload_json.get("repeat_rrule").and_then(|v| v.as_str());
                    let rem_vec: Vec<String> = op
                        .payload_json
                        .get("reminders")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    let rem_json = serde_json::to_string(&rem_vec).unwrap_or_else(|_| "[]".into());
                    let progress = op.payload_json.get("progress").and_then(|v| v.as_i64());
                    let focus_sessions = op.payload_json.get("focus_sessions").and_then(|v| v.as_i64()).unwrap_or(0);
                    let sort_order = op.payload_json.get("sort_order").and_then(|v| v.as_i64());
                    let created_at = op.payload_json.get("created_at").and_then(|v| v.as_str());
                    let completed_at = op.payload_json.get("completed_at").and_then(|v| v.as_str());
                    let deleted_at = op.payload_json.get("deleted_at").and_then(|v| v.as_str());
                    let ai_protected = op.payload_json.get("ai_protected").and_then(|v| v.as_bool()).unwrap_or(false);
                    let jedi_box = op.payload_json.get("jedi_box").and_then(|v| v.as_str());
                    let is_green = op.payload_json.get("is_green").and_then(|v| v.as_bool()).unwrap_or(false);
                    let is_project = op.payload_json.get("is_project").and_then(|v| v.as_bool()).unwrap_or(false);
                    let defer_until = op.payload_json.get("defer_until").and_then(|v| v.as_i64());
                    let last_rephrased_at = op.payload_json.get("last_rephrased_at").and_then(|v| v.as_i64());
                    let repeat_mode = op.payload_json.get("repeat_mode").and_then(|v| v.as_str()).unwrap_or("calendar");
                    let tags_vec: Vec<String> = op
                        .payload_json
                        .get("tags")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    let tags_json = serde_json::to_string(&tags_vec).unwrap_or_else(|_| "[]".into());
                    let tags_text = tags_vec.join(" ");
                    let updated_at = op
                        .payload_json
                        .get("updated_at")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if exists.is_none() {
                        // Tombstone guard: never let an older Upsert resurrect a hard-deleted or newer soft-deleted item.
                        if !can_apply(&self.conn, "status")? || !can_apply(&self.conn, "core")? {
                            continue;
                        }
                        let content_sha = op
                            .payload_json
                            .get("content_sha256")
                            .and_then(|v| v.as_str())
                            .map(str::to_string)
                            .or_else(|| content.map(|c| hex::encode(Sha256::digest(c.as_bytes()))));
                        self.conn.execute(
                            "INSERT INTO items(uid, source, source_id, kind, status, title, desc_text, content, content_sha256, list_uid, list_name, section_uid, section_name, parent_uid, priority, pinned, tags_text, tags_json, start_at, due_at, due_epoch_ms, all_day, timezone, repeat_rrule, reminders_json, progress, focus_sessions, sort_order, created_at, updated_at, completed_at, deleted_at, ai_protected, jedi_box, is_green, is_project, defer_until, last_rephrased_at, repeat_mode, folder_uid)
                             VALUES (?1, 'ticklite', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, ?36, ?37, ?38)",
                            params![
                                op.entity_uid, kind, status, title, desc, content, content_sha, list_uid, list_name,
                                section_uid, section_name, parent_uid,
                                prio_i, if pinned { 1 } else { 0 }, tags_text, tags_json,
                                start_at, due_at, due_ms, if all_day { 1 } else { 0 }, timezone, repeat_rrule,
                                rem_json, progress, focus_sessions, sort_order, created_at, updated_at,
                                completed_at, deleted_at, if ai_protected { 1 } else { 0 },
                                jedi_box, if is_green { 1 } else { 0 }, if is_project { 1 } else { 0 },
                                defer_until, last_rephrased_at, repeat_mode, folder_uid
                            ],
                        )?;
                        self.conn.execute("DELETE FROM item_tags WHERE item_uid = ?1", [&op.entity_uid])?;
                        for t in &tags_vec {
                            let tag_uid = t.to_lowercase();
                            self.conn.execute(
                                "INSERT OR IGNORE INTO tags(uid, name, label) VALUES (?1, ?1, ?2)",
                                params![tag_uid, t],
                            )?;
                            self.conn.execute(
                                "INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)",
                                params![op.entity_uid, tag_uid],
                            )?;
                        }
                        for g in Self::ALL_ITEM_FIELD_GROUPS {
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, g, &remote_lex)?;
                        }
                        touched_item_uids.insert(op.entity_uid.clone());
                        applied += 1;
                    } else {
                        let mut any_applied = false;
                        if can_apply(&self.conn, "core")? {
                            let content_sha = op
                                .payload_json
                                .get("content_sha256")
                                .and_then(|v| v.as_str())
                                .map(str::to_string)
                                .or_else(|| content.map(|c| hex::encode(Sha256::digest(c.as_bytes()))));
                            self.conn.execute(
                                "UPDATE items SET title = ?2, desc_text = ?3, content = ?4, content_sha256 = ?5 WHERE uid = ?1",
                                params![op.entity_uid, title, desc, content, content_sha],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "core", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "kind")? {
                            self.conn.execute(
                                "UPDATE items SET kind = ?2 WHERE uid = ?1",
                                params![op.entity_uid, kind],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "kind", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "status")? {
                            let prev_status: Option<String> = self
                                .conn
                                .query_row("SELECT status FROM items WHERE uid = ?1", [&op.entity_uid], |r| r.get(0))
                                .optional()?;
                            self.conn.execute(
                                "UPDATE items SET status = ?2, completed_at = ?3, deleted_at = ?4 WHERE uid = ?1",
                                params![op.entity_uid, status, completed_at, deleted_at],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "status", &remote_lex)?;
                            if prev_status.as_deref() != Some(status) {
                                touched_item_uids.insert(op.entity_uid.clone());
                            }
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "schedule")? {
                            let prev_sched: Option<(Option<String>, Option<String>, bool, Option<String>, Option<String>, String)> = self
                                .conn
                                .query_row(
                                    "SELECT start_at, due_at, all_day, timezone, repeat_rrule, COALESCE(reminders_json, '[]') FROM items WHERE uid = ?1",
                                    [&op.entity_uid],
                                    |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?, r.get(4)?, r.get(5)?)),
                                )
                                .optional()?;
                            let next_sched = (
                                start_at.map(str::to_string),
                                due_at.map(str::to_string),
                                all_day,
                                timezone.map(str::to_string),
                                repeat_rrule.map(str::to_string),
                                rem_json.clone(),
                            );
                            self.conn.execute(
                                "UPDATE items SET start_at = ?2, due_at = ?3, due_epoch_ms = ?4, all_day = ?5, timezone = ?6, repeat_rrule = ?7, reminders_json = ?8 WHERE uid = ?1",
                                params![op.entity_uid, start_at, due_at, due_ms, if all_day { 1 } else { 0 }, timezone, repeat_rrule, rem_json],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "schedule", &remote_lex)?;
                            if prev_sched.as_ref() != Some(&next_sched) {
                                touched_item_uids.insert(op.entity_uid.clone());
                            }
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "priority")? {
                            self.conn.execute(
                                "UPDATE items SET priority = ?2 WHERE uid = ?1",
                                params![op.entity_uid, prio_i],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "priority", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "pinned")? {
                            self.conn.execute(
                                "UPDATE items SET pinned = ?2 WHERE uid = ?1",
                                params![op.entity_uid, if pinned { 1 } else { 0 }],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "pinned", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "location")? {
                            if has_folder_key {
                                self.conn.execute(
                                    "UPDATE items SET list_uid = ?2, list_name = COALESCE(?3, (SELECT name FROM lists WHERE uid = ?2), list_name), section_uid = ?4, section_name = COALESCE(?5, section_name), folder_uid = ?6 WHERE uid = ?1",
                                    params![op.entity_uid, list_uid, list_name, section_uid, section_name, folder_uid],
                                )?;
                            } else {
                                self.conn.execute(
                                    "UPDATE items SET list_uid = ?2, list_name = COALESCE(?3, (SELECT name FROM lists WHERE uid = ?2), list_name), section_uid = ?4, section_name = COALESCE(?5, section_name) WHERE uid = ?1",
                                    params![op.entity_uid, list_uid, list_name, section_uid, section_name],
                                )?;
                            }
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "location", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "parent")? {
                            self.conn.execute(
                                "UPDATE items SET parent_uid = ?2 WHERE uid = ?1",
                                params![op.entity_uid, parent_uid],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "parent", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "tags")? {
                            self.conn.execute(
                                "UPDATE items SET tags_text = ?2, tags_json = ?3 WHERE uid = ?1",
                                params![op.entity_uid, tags_text, tags_json],
                            )?;
                            self.conn.execute("DELETE FROM item_tags WHERE item_uid = ?1", [&op.entity_uid])?;
                            for t in &tags_vec {
                                let tag_uid = t.to_lowercase();
                                self.conn.execute(
                                    "INSERT OR IGNORE INTO tags(uid, name, label) VALUES (?1, ?1, ?2)",
                                    params![tag_uid, t],
                                )?;
                                self.conn.execute(
                                    "INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)",
                                    params![op.entity_uid, tag_uid],
                                )?;
                            }
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "tags", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "sort_order")? {
                            self.conn.execute(
                                "UPDATE items SET sort_order = COALESCE(?2, sort_order) WHERE uid = ?1",
                                params![op.entity_uid, sort_order],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "sort_order", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "ai_protected")? {
                            self.conn.execute(
                                "UPDATE items SET ai_protected = ?2 WHERE uid = ?1",
                                params![op.entity_uid, if ai_protected { 1 } else { 0 }],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "ai_protected", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "progress")? {
                            self.conn.execute(
                                "UPDATE items SET progress = ?2 WHERE uid = ?1",
                                params![op.entity_uid, progress],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "progress", &remote_lex)?;
                            any_applied = true;
                        }
                        if can_apply(&self.conn, "jedi")? {
                            let has_jedi_keys = op.payload_json.get("jedi_box").is_some()
                                || op.payload_json.get("is_green").is_some()
                                || op.payload_json.get("is_project").is_some()
                                || op.payload_json.get("defer_until").is_some()
                                || op.payload_json.get("last_rephrased_at").is_some()
                                || op.payload_json.get("repeat_mode").is_some();
                            if has_jedi_keys {
                                self.conn.execute(
                                    "UPDATE items SET jedi_box = ?2, is_green = ?3, is_project = ?4, defer_until = ?5, last_rephrased_at = COALESCE(?6, last_rephrased_at), repeat_mode = ?7 WHERE uid = ?1",
                                    params![
                                        op.entity_uid, jedi_box, if is_green { 1 } else { 0 },
                                        if is_project { 1 } else { 0 }, defer_until, last_rephrased_at, repeat_mode
                                    ],
                                )?;
                                Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "jedi", &remote_lex)?;
                                any_applied = true;
                            }
                        }
                        // Always merge monotonic focus_sessions and created_at
                        self.conn.execute(
                            "UPDATE items SET focus_sessions = MAX(focus_sessions, ?2), created_at = COALESCE(created_at, ?3) WHERE uid = ?1",
                            params![op.entity_uid, focus_sessions, created_at],
                        )?;
                        if any_applied {
                            if !updated_at.is_empty() {
                                self.conn.execute(
                                    "UPDATE items SET updated_at = CASE WHEN ?2 >= COALESCE(updated_at, '') THEN ?2 ELSE updated_at END WHERE uid = ?1",
                                    params![op.entity_uid, updated_at],
                                )?;
                            }
                            applied += 1;
                        }
                    }
                } else if exists.is_some() {
                    let upd_at = op.payload_json.get("updated_at").and_then(|v| v.as_str());
                    let mut any_applied = false;
                    if let Some(status) = op.payload_json.get("status").and_then(|v| v.as_str()) {
                        if can_apply(&self.conn, "status")? {
                            let prev_status: Option<String> = self
                                .conn
                                .query_row("SELECT status FROM items WHERE uid = ?1", [&op.entity_uid], |r| r.get(0))
                                .optional()?;
                            let comp_v = op.payload_json.get("completed_at");
                            let del_v = op.payload_json.get("deleted_at");
                            if let Some(cv) = comp_v {
                                self.conn.execute(
                                    "UPDATE items SET status = ?2, completed_at = ?3 WHERE uid = ?1",
                                    params![op.entity_uid, status, cv.as_str()],
                                )?;
                            } else {
                                self.conn.execute(
                                    "UPDATE items SET status = ?2 WHERE uid = ?1",
                                    params![op.entity_uid, status],
                                )?;
                            }
                            if let Some(dv) = del_v {
                                self.conn.execute(
                                    "UPDATE items SET deleted_at = ?2 WHERE uid = ?1",
                                    params![op.entity_uid, dv.as_str()],
                                )?;
                            }
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "status", &remote_lex)?;
                            if prev_status.as_deref() != Some(status) {
                                touched_item_uids.insert(op.entity_uid.clone());
                            }
                            any_applied = true;
                        }
                    }
                    if let Some(prio) = op.payload_json.get("priority").and_then(|v| v.as_str()) {
                        if can_apply(&self.conn, "priority")? {
                            self.conn.execute(
                                "UPDATE items SET priority = ?2 WHERE uid = ?1",
                                params![op.entity_uid, priority_to_int(prio)],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "priority", &remote_lex)?;
                            any_applied = true;
                        }
                    }
                    let has_schedule_field = op.payload_json.get("due_at").is_some()
                        || op.payload_json.get("start_at").is_some()
                        || op.payload_json.get("all_day").is_some()
                        || op.payload_json.get("timezone").is_some()
                        || op.payload_json.get("repeat_rrule").is_some()
                        || op.payload_json.get("reminders").is_some();
                    if has_schedule_field && can_apply(&self.conn, "schedule")? {
                        let prev_sched: Option<(Option<String>, Option<String>, bool, Option<String>, Option<String>, String)> = self
                            .conn
                            .query_row(
                                "SELECT start_at, due_at, all_day, timezone, repeat_rrule, COALESCE(reminders_json, '[]') FROM items WHERE uid = ?1",
                                [&op.entity_uid],
                                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?, r.get(4)?, r.get(5)?)),
                            )
                            .optional()?;
                        if let Some(due_at) = op.payload_json.get("due_at").and_then(|v| v.as_str()) {
                            let due_ms = parse_rfc3339_ms(due_at);
                            let st_at = op.payload_json.get("start_at").and_then(|v| v.as_str()).unwrap_or(due_at);
                            self.conn.execute(
                                "UPDATE items SET due_at = ?2, due_epoch_ms = ?3, start_at = ?4 WHERE uid = ?1",
                                params![op.entity_uid, due_at, due_ms, st_at],
                            )?;
                            if let Some(ad) = op.payload_json.get("all_day").and_then(|v| v.as_bool()) {
                                self.conn.execute(
                                    "UPDATE items SET all_day = ?2 WHERE uid = ?1",
                                    params![op.entity_uid, if ad { 1 } else { 0 }],
                                )?;
                            }
                        } else if op.payload_json.get("due_at").map(|v| v.is_null()).unwrap_or(false) {
                            self.conn.execute(
                                "UPDATE items SET due_at = NULL, due_epoch_ms = NULL, start_at = NULL WHERE uid = ?1",
                                [&op.entity_uid],
                            )?;
                        } else {
                            if let Some(st_v) = op.payload_json.get("start_at") {
                                self.conn.execute(
                                    "UPDATE items SET start_at = ?2 WHERE uid = ?1",
                                    params![op.entity_uid, st_v.as_str()],
                                )?;
                            }
                            if let Some(ad) = op.payload_json.get("all_day").and_then(|v| v.as_bool()) {
                                self.conn.execute(
                                    "UPDATE items SET all_day = ?2 WHERE uid = ?1",
                                    params![op.entity_uid, if ad { 1 } else { 0 }],
                                )?;
                            }
                        }
                        if let Some(tz_v) = op.payload_json.get("timezone") {
                            self.conn.execute(
                                "UPDATE items SET timezone = ?2 WHERE uid = ?1",
                                params![op.entity_uid, tz_v.as_str()],
                            )?;
                        }
                        if let Some(rr_v) = op.payload_json.get("repeat_rrule") {
                            self.conn.execute(
                                "UPDATE items SET repeat_rrule = ?2 WHERE uid = ?1",
                                params![op.entity_uid, rr_v.as_str()],
                            )?;
                        }
                        if let Some(rem_v) = op.payload_json.get("reminders") {
                            if let Ok(rems) = serde_json::from_value::<Vec<String>>(rem_v.clone()) {
                                let rem_json = serde_json::to_string(&rems).unwrap_or_else(|_| "[]".into());
                                self.conn.execute(
                                    "UPDATE items SET reminders_json = ?2 WHERE uid = ?1",
                                    params![op.entity_uid, rem_json],
                                )?;
                            }
                        }
                        let after_sched: Option<(Option<String>, Option<String>, bool, Option<String>, Option<String>, String)> = self
                            .conn
                            .query_row(
                                "SELECT start_at, due_at, all_day, timezone, repeat_rrule, COALESCE(reminders_json, '[]') FROM items WHERE uid = ?1",
                                [&op.entity_uid],
                                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?, r.get(4)?, r.get(5)?)),
                            )
                            .optional()?;
                        Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "schedule", &remote_lex)?;
                        if prev_sched != after_sched {
                            touched_item_uids.insert(op.entity_uid.clone());
                        }
                        any_applied = true;
                    }
                    if let Some(pinned) = op.payload_json.get("pinned").and_then(|v| v.as_bool()) {
                        if can_apply(&self.conn, "pinned")? {
                            self.conn.execute(
                                "UPDATE items SET pinned = ?2 WHERE uid = ?1",
                                params![op.entity_uid, if pinned { 1 } else { 0 }],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "pinned", &remote_lex)?;
                            any_applied = true;
                        }
                    }
                    if let Some(ai_prot) = op.payload_json.get("ai_protected").and_then(|v| v.as_bool()) {
                        if can_apply(&self.conn, "ai_protected")? {
                            self.conn.execute(
                                "UPDATE items SET ai_protected = ?2 WHERE uid = ?1",
                                params![op.entity_uid, if ai_prot { 1 } else { 0 }],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "ai_protected", &remote_lex)?;
                            any_applied = true;
                        }
                    }
                    if let Some(kind) = op.payload_json.get("kind").and_then(|v| v.as_str()) {
                        if can_apply(&self.conn, "kind")? {
                            self.conn.execute(
                                "UPDATE items SET kind = ?2 WHERE uid = ?1",
                                params![op.entity_uid, kind],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "kind", &remote_lex)?;
                            any_applied = true;
                        }
                    }
                    let has_location = op.payload_json.get("list_uid").is_some()
                        || op.payload_json.get("section_uid").is_some()
                        || op.payload_json.as_object().is_some_and(|m| m.contains_key("folder_uid"));
                    if has_location && can_apply(&self.conn, "location")? {
                        if let Some(list_uid) = op.payload_json.get("list_uid").and_then(|v| v.as_str()) {
                            self.conn.execute(
                                "UPDATE items SET list_uid = ?2, list_name = COALESCE((SELECT name FROM lists WHERE uid = ?2), list_name) WHERE uid = ?1",
                                params![op.entity_uid, list_uid],
                            )?;
                        }
                        if let Some(sec_v) = op.payload_json.get("section_uid") {
                            self.conn.execute(
                                "UPDATE items SET section_uid = ?2 WHERE uid = ?1",
                                params![op.entity_uid, sec_v.as_str()],
                            )?;
                        }
                        if op.payload_json.as_object().is_some_and(|m| m.contains_key("folder_uid")) {
                            let f_uid = op.payload_json.get("folder_uid").and_then(|v| v.as_str());
                            self.conn.execute(
                                "UPDATE items SET folder_uid = ?2 WHERE uid = ?1",
                                params![op.entity_uid, f_uid],
                            )?;
                        }
                        Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "location", &remote_lex)?;
                        any_applied = true;
                    }
                    if let Some(parent_v) = op.payload_json.get("parent_uid") {
                        if can_apply(&self.conn, "parent")? {
                            let p_uid = parent_v.as_str();
                            self.conn.execute(
                                "UPDATE items SET parent_uid = ?2 WHERE uid = ?1",
                                params![op.entity_uid, p_uid],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "parent", &remote_lex)?;
                            any_applied = true;
                        }
                    }
                    if let Some(so) = op.payload_json.get("sort_order").and_then(|v| v.as_i64()) {
                        if can_apply(&self.conn, "sort_order")? {
                            self.conn.execute(
                                "UPDATE items SET sort_order = ?2 WHERE uid = ?1",
                                params![op.entity_uid, so],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "sort_order", &remote_lex)?;
                            any_applied = true;
                        }
                    }
                    if let Some(prog_v) = op.payload_json.get("progress") {
                        if can_apply(&self.conn, "progress")? {
                            self.conn.execute(
                                "UPDATE items SET progress = ?2 WHERE uid = ?1",
                                params![op.entity_uid, prog_v.as_i64()],
                            )?;
                            Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "progress", &remote_lex)?;
                            any_applied = true;
                        }
                    }
                    let has_jedi_patch = op.payload_json.get("jedi_box").is_some()
                        || op.payload_json.get("is_green").is_some()
                        || op.payload_json.get("is_project").is_some()
                        || op.payload_json.get("defer_until").is_some()
                        || op.payload_json.get("last_rephrased_at").is_some()
                        || op.payload_json.get("repeat_mode").is_some();
                    if has_jedi_patch && can_apply(&self.conn, "jedi")? {
                        if let Some(jb_v) = op.payload_json.get("jedi_box") {
                            self.conn.execute(
                                "UPDATE items SET jedi_box = ?2 WHERE uid = ?1",
                                params![op.entity_uid, jb_v.as_str()],
                            )?;
                        }
                        if let Some(ig) = op.payload_json.get("is_green").and_then(|v| v.as_bool()) {
                            self.conn.execute(
                                "UPDATE items SET is_green = ?2 WHERE uid = ?1",
                                params![op.entity_uid, if ig { 1 } else { 0 }],
                            )?;
                        }
                        if let Some(ip) = op.payload_json.get("is_project").and_then(|v| v.as_bool()) {
                            self.conn.execute(
                                "UPDATE items SET is_project = ?2 WHERE uid = ?1",
                                params![op.entity_uid, if ip { 1 } else { 0 }],
                            )?;
                        }
                        if let Some(du_v) = op.payload_json.get("defer_until") {
                            self.conn.execute(
                                "UPDATE items SET defer_until = ?2 WHERE uid = ?1",
                                params![op.entity_uid, du_v.as_i64()],
                            )?;
                        }
                        if let Some(lr_v) = op.payload_json.get("last_rephrased_at").and_then(|v| v.as_i64()) {
                            self.conn.execute(
                                "UPDATE items SET last_rephrased_at = ?2 WHERE uid = ?1",
                                params![op.entity_uid, lr_v],
                            )?;
                        }
                        if let Some(rm) = op.payload_json.get("repeat_mode").and_then(|v| v.as_str()) {
                            self.conn.execute(
                                "UPDATE items SET repeat_mode = ?2 WHERE uid = ?1",
                                params![op.entity_uid, rm],
                            )?;
                        }
                        Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "jedi", &remote_lex)?;
                        any_applied = true;
                    }
                    if let Some(tags_arr) = op.payload_json.get("tags") {
                        if can_apply(&self.conn, "tags")? {
                            if let Ok(tags_vec) = serde_json::from_value::<Vec<String>>(tags_arr.clone()) {
                                let tags_json = serde_json::to_string(&tags_vec).unwrap_or_else(|_| "[]".into());
                                let tags_text = tags_vec.join(" ");
                                self.conn.execute(
                                    "UPDATE items SET tags_json = ?2, tags_text = ?3 WHERE uid = ?1",
                                    params![op.entity_uid, tags_json, tags_text],
                                )?;
                                self.conn.execute("DELETE FROM item_tags WHERE item_uid = ?1", [&op.entity_uid])?;
                                for t in &tags_vec {
                                    let tag_uid = t.to_lowercase();
                                    self.conn.execute(
                                        "INSERT OR IGNORE INTO tags(uid, name, label) VALUES (?1, ?1, ?2)",
                                        params![tag_uid, t],
                                    )?;
                                    self.conn.execute(
                                        "INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)",
                                        params![op.entity_uid, tag_uid],
                                    )?;
                                }
                                Self::set_item_field_hlc_conn(&self.conn, &op.entity_uid, "tags", &remote_lex)?;
                                any_applied = true;
                            }
                        }
                    }
                    if any_applied {
                        if let Some(u) = upd_at {
                            self.conn.execute(
                                "UPDATE items SET updated_at = CASE WHEN ?2 >= COALESCE(updated_at, '') THEN ?2 ELSE updated_at END WHERE uid = ?1",
                                params![op.entity_uid, u],
                            )?;
                        }
                        applied += 1;
                    }
                }
            } else if op.entity_type == "list" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM lists WHERE uid = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let Some(name) = op.payload_json.get("name").and_then(|v| v.as_str()) {
                    let kind = op.payload_json.get("kind").and_then(|v| v.as_str()).unwrap_or("task");
                    let color = op.payload_json.get("color").and_then(|v| v.as_str());
                    let view_mode = op.payload_json.get("view_mode").and_then(|v| v.as_str());
                    let archived = op.payload_json.get("archived").and_then(|v| v.as_bool()).unwrap_or(false);
                    let sort_order = op.payload_json.get("sort_order").and_then(|v| v.as_i64());
                    let icon = op.payload_json.get("icon").and_then(|v| v.as_str());
                    let folder_name = op.payload_json.get("folder_name").and_then(|v| v.as_str());
                    let smart_vis = op.payload_json.get("smart_list_visibility").and_then(|v| v.as_str()).unwrap_or("all");
                    let ai_prot = op.payload_json.get("ai_protected").and_then(|v| v.as_bool()).unwrap_or(false);
                    let list_role = op.payload_json.get("list_role").and_then(|v| v.as_str()).unwrap_or("standard");
                    let is_work_scope = op.payload_json.get("is_work_scope").and_then(|v| v.as_bool()).unwrap_or(false);
                    self.conn.execute(
                        "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order, icon, folder_name, smart_list_visibility, ai_protected, list_role, is_work_scope)
                         VALUES (?1, 'ticklite', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                         ON CONFLICT(uid) DO UPDATE SET
                            name=excluded.name, kind=excluded.kind, color=excluded.color,
                            view_mode=excluded.view_mode, archived=excluded.archived, sort_order=excluded.sort_order,
                            icon=excluded.icon, folder_name=excluded.folder_name,
                            smart_list_visibility=excluded.smart_list_visibility, ai_protected=excluded.ai_protected,
                            list_role=excluded.list_role, is_work_scope=excluded.is_work_scope",
                        params![
                            op.entity_uid, name, kind, color, view_mode,
                            if archived { 1 } else { 0 }, sort_order, icon, folder_name, smart_vis,
                            if ai_prot { 1 } else { 0 }, list_role, if is_work_scope { 1 } else { 0 }
                        ],
                    )?;
                    applied += 1;
                } else {
                    let mut list_patched = false;
                    if let Some(ai_prot) = op.payload_json.get("ai_protected").and_then(|v| v.as_bool()) {
                        self.conn.execute(
                            "UPDATE lists SET ai_protected = ?2 WHERE uid = ?1",
                            params![op.entity_uid, if ai_prot { 1 } else { 0 }],
                        )?;
                        list_patched = true;
                    }
                    if let Some(lr) = op.payload_json.get("list_role").and_then(|v| v.as_str()) {
                        self.conn.execute(
                            "UPDATE lists SET list_role = ?2 WHERE uid = ?1",
                            params![op.entity_uid, lr],
                        )?;
                        list_patched = true;
                    }
                    if let Some(sv) = op.payload_json.get("smart_list_visibility").and_then(|v| v.as_str()) {
                        self.conn.execute(
                            "UPDATE lists SET smart_list_visibility = ?2 WHERE uid = ?1",
                            params![op.entity_uid, sv],
                        )?;
                        list_patched = true;
                    }
                    if let Some(ws) = op.payload_json.get("is_work_scope").and_then(|v| v.as_bool()) {
                        self.conn.execute(
                            "UPDATE lists SET is_work_scope = ?2 WHERE uid = ?1",
                            params![op.entity_uid, if ws { 1 } else { 0 }],
                        )?;
                        list_patched = true;
                    }
                    if list_patched {
                        applied += 1;
                    }
                }
            } else if op.entity_type == "section" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM sections WHERE uid = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let (Some(list_uid), Some(name)) = (
                    op.payload_json.get("list_uid").and_then(|v| v.as_str()),
                    op.payload_json.get("name").and_then(|v| v.as_str()),
                ) {
                    let sort_order = op.payload_json.get("sort_order").and_then(|v| v.as_i64());
                    self.conn.execute(
                        "INSERT INTO sections(uid, list_uid, name, sort_order) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(uid) DO UPDATE SET list_uid=excluded.list_uid, name=excluded.name, sort_order=excluded.sort_order",
                        params![op.entity_uid, list_uid, name, sort_order],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "tag" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM tags WHERE uid = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let (Some(name), Some(label)) = (
                    op.payload_json.get("name").and_then(|v| v.as_str()),
                    op.payload_json.get("label").and_then(|v| v.as_str()),
                ) {
                    let parent_uid = op.payload_json.get("parent_uid").and_then(|v| v.as_str());
                    let color = op.payload_json.get("color").and_then(|v| v.as_str());
                    let sort_order = op.payload_json.get("sort_order").and_then(|v| v.as_i64());
                    let pinned = op.payload_json.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);
                    let ai_prot = op.payload_json.get("ai_protected").and_then(|v| v.as_bool()).unwrap_or(false);
                    self.conn.execute(
                        "INSERT INTO tags(uid, name, label, parent_uid, color, sort_order, pinned, ai_protected)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT(uid) DO UPDATE SET name=excluded.name, label=excluded.label, parent_uid=excluded.parent_uid, color=excluded.color, sort_order=excluded.sort_order, pinned=excluded.pinned, ai_protected=excluded.ai_protected",
                        params![op.entity_uid, name, label, parent_uid, color, sort_order, if pinned { 1 } else { 0 }, if ai_prot { 1 } else { 0 }],
                    )?;
                    applied += 1;
                } else {
                    if let Some(pinned) = op.payload_json.get("pinned").and_then(|v| v.as_bool()) {
                        self.conn.execute(
                            "UPDATE tags SET pinned = ?2 WHERE uid = ?1",
                            params![op.entity_uid, if pinned { 1 } else { 0 }],
                        )?;
                        applied += 1;
                    }
                    if let Some(ai_prot) = op.payload_json.get("ai_protected").and_then(|v| v.as_bool()) {
                        self.conn.execute(
                            "UPDATE tags SET ai_protected = ?2 WHERE uid = ?1",
                            params![op.entity_uid, if ai_prot { 1 } else { 0 }],
                        )?;
                        applied += 1;
                    }
                }
            } else if op.entity_type == "checklist_replace" {
                if let Some(arr) = op.payload_json.get("items").and_then(|v| v.as_array()) {
                    let prev_chk_rem: Vec<(String, bool, Option<String>)> = {
                        let mut stmt = self.conn.prepare(
                            "SELECT id, completed, reminder_at FROM checklist_items WHERE item_uid = ?1 ORDER BY id ASC",
                        )?;
                        let rows = stmt
                            .query_map([&op.entity_uid], |r| {
                                Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?))
                            })?
                            .collect::<std::result::Result<Vec<_>, _>>()?;
                        rows
                    };
                    let mut parsed_items: Vec<ChecklistItem> = Vec::with_capacity(arr.len());
                    for val in arr {
                        if let Ok(c) = serde_json::from_value::<ChecklistItem>(val.clone()) {
                            parsed_items.push(c);
                        }
                    }
                    let mut next_chk_rem: Vec<(String, bool, Option<String>)> = parsed_items
                        .iter()
                        .map(|c| (c.id.clone(), c.completed, c.reminder_at.clone()))
                        .collect();
                    next_chk_rem.sort_by(|a, b| a.0.cmp(&b.0));

                    self.conn.execute("DELETE FROM checklist_items WHERE item_uid = ?1", [&op.entity_uid])?;
                    for c in parsed_items {
                        self.conn.execute(
                            "INSERT INTO checklist_items(id, item_uid, title, completed, sort_order, completed_at, reminder_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                            params![c.id, op.entity_uid, c.title, if c.completed { 1 } else { 0 }, c.sort_order, c.completed_at, c.reminder_at],
                        )?;
                    }
                    if prev_chk_rem != next_chk_rem {
                        touched_item_uids.insert(op.entity_uid.clone());
                    }
                    applied += 1;
                }
            } else if op.entity_type == "checklist_item" {
                if op.op_kind == OpKind::Delete {
                    if let Some(item_uid) = op.payload_json.get("item_uid").and_then(|v| v.as_str()) {
                        let had_rem: Option<Option<String>> = self
                            .conn
                            .query_row(
                                "SELECT reminder_at FROM checklist_items WHERE item_uid = ?1 AND id = ?2",
                                params![item_uid, op.entity_uid],
                                |r| r.get(0),
                            )
                            .optional()?;
                        self.conn.execute(
                            "DELETE FROM checklist_items WHERE item_uid = ?1 AND id = ?2",
                            params![item_uid, op.entity_uid],
                        )?;
                        if had_rem.flatten().is_some() {
                            touched_item_uids.insert(item_uid.to_string());
                        }
                        applied += 1;
                    }
                } else if let (Some(item_uid), Some(title)) = (
                    op.payload_json.get("item_uid").and_then(|v| v.as_str()),
                    op.payload_json.get("title").and_then(|v| v.as_str()),
                ) {
                    let completed = op.payload_json.get("completed").and_then(|v| v.as_bool()).unwrap_or(false);
                    let sort_order = op
                        .payload_json
                        .get("sort_order")
                        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok())))
                        .unwrap_or(0);
                    let completed_at = op.payload_json.get("completed_at").and_then(|v| v.as_str());
                    let reminder_at = op.payload_json.get("reminder_at").and_then(|v| v.as_str());
                    let prev_chk: Option<(bool, Option<String>)> = self
                        .conn
                        .query_row(
                            "SELECT completed, reminder_at FROM checklist_items WHERE item_uid = ?1 AND id = ?2",
                            params![item_uid, op.entity_uid],
                            |r| Ok((r.get::<_, i64>(0)? != 0, r.get(1)?)),
                        )
                        .optional()?;
                    self.conn.execute(
                        "INSERT INTO checklist_items(id, item_uid, title, completed, sort_order, completed_at, reminder_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(item_uid, id) DO UPDATE SET title=excluded.title, completed=excluded.completed, sort_order=excluded.sort_order, completed_at=excluded.completed_at, reminder_at=excluded.reminder_at",
                        params![op.entity_uid, item_uid, title, if completed { 1 } else { 0 }, sort_order, completed_at, reminder_at],
                    )?;
                    let rem_changed = prev_chk.as_ref().map(|(c, r)| *c != completed || r.as_deref() != reminder_at).unwrap_or(reminder_at.is_some());
                    if rem_changed {
                        touched_item_uids.insert(item_uid.to_string());
                    }
                    applied += 1;
                }
            } else if op.entity_type == "attachment" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM attachments WHERE id = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let (Some(item_uid), Some(file_type)) = (
                    op.payload_json.get("item_uid").and_then(|v| v.as_str()),
                    op.payload_json.get("file_type").and_then(|v| v.as_str()),
                ) {
                    let file_name = op.payload_json.get("file_name").and_then(|v| v.as_str());
                    let size_bytes = op.payload_json.get("size_bytes").and_then(|v| v.as_i64());
                    let sha256 = op.payload_json.get("sha256").and_then(|v| v.as_str());
                    let vault_rel_path = op.payload_json.get("vault_rel_path").and_then(|v| v.as_str());
                    self.conn.execute(
                        "INSERT OR IGNORE INTO attachments(id, item_uid, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available)
                         VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, 0)",
                        params![op.entity_uid, item_uid, file_name, file_type, size_bytes, sha256, vault_rel_path],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "habit_section" {
                if let Some(name) = op.payload_json.get("name").and_then(|v| v.as_str()) {
                    let raw_name = op.payload_json.get("raw_name").and_then(|v| v.as_str());
                    let sort_order = op.payload_json.get("sort_order").and_then(|v| v.as_i64());
                    self.conn.execute(
                        "INSERT INTO habit_sections(uid, raw_name, name, sort_order) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(uid) DO UPDATE SET raw_name=excluded.raw_name, name=excluded.name, sort_order=excluded.sort_order",
                        params![op.entity_uid, raw_name, name, sort_order],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "habit" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM habit_checkins WHERE habit_uid = ?1", [&op.entity_uid])?;
                    self.conn.execute("DELETE FROM habit_journal WHERE habit_uid = ?1", [&op.entity_uid])?;
                    self.conn.execute("DELETE FROM habits WHERE uid = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let Some(name) = op.payload_json.get("name").and_then(|v| v.as_str()) {
                    let section_uid = op.payload_json.get("section_uid").and_then(|v| v.as_str());
                    let habit_type = op.payload_json.get("habit_type").and_then(|v| v.as_str());
                    let goal = op.payload_json.get("goal").and_then(|v| v.as_f64()).unwrap_or(1.0);
                    let step = op.payload_json.get("step").and_then(|v| v.as_f64()).unwrap_or(1.0);
                    let unit = op.payload_json.get("unit").and_then(|v| v.as_str());
                    let repeat_rrule = op.payload_json.get("repeat_rrule").and_then(|v| v.as_str());
                    let rems: Vec<String> = op
                        .payload_json
                        .get("reminders")
                        .and_then(|v| serde_json::from_value(v.clone()).ok())
                        .unwrap_or_default();
                    let rem_json = serde_json::to_string(&rems).unwrap_or_else(|_| "[]".into());
                    let status = op.payload_json.get("status").and_then(|v| v.as_str()).unwrap_or("active");
                    let encouragement = op.payload_json.get("encouragement").and_then(|v| v.as_str());
                    let created_at = op.payload_json.get("created_at").and_then(|v| v.as_str());
                    let icon = op.payload_json.get("icon").and_then(|v| v.as_str());
                    let color = op.payload_json.get("color").and_then(|v| v.as_str());
                    let start_date = op.payload_json.get("start_date").and_then(|v| v.as_str());
                    let target_days = op.payload_json.get("target_days").and_then(|v| v.as_i64());
                    let auto_journal = op.payload_json.get("auto_journal").and_then(|v| v.as_bool()).unwrap_or(false);
                    let jedi_kind = op.payload_json.get("jedi_kind").and_then(|v| v.as_str()).unwrap_or("practice");
                    let input_mode = op.payload_json.get("input_mode").and_then(|v| v.as_str()).unwrap_or("boolean");
                    self.conn.execute(
                        "INSERT INTO habits(uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, status, encouragement, created_at, icon, color, start_date, target_days, auto_journal, jedi_kind, input_mode)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
                         ON CONFLICT(uid) DO UPDATE SET name=excluded.name, section_uid=excluded.section_uid, habit_type=excluded.habit_type, goal=excluded.goal, step=excluded.step, unit=excluded.unit, repeat_rrule=excluded.repeat_rrule, reminders_json=excluded.reminders_json, status=excluded.status, encouragement=excluded.encouragement, icon=excluded.icon, color=excluded.color, start_date=excluded.start_date, target_days=excluded.target_days, auto_journal=excluded.auto_journal, jedi_kind=excluded.jedi_kind, input_mode=excluded.input_mode",
                        params![
                            op.entity_uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule,
                            rem_json, status, encouragement, created_at, icon, color, start_date, target_days,
                            if auto_journal { 1 } else { 0 }, jedi_kind, input_mode
                        ],
                    )?;
                    applied += 1;
                } else if let Some(status) = op.payload_json.get("status").and_then(|v| v.as_str()) {
                    let arch = op.payload_json.get("archived_at").and_then(|v| v.as_str());
                    self.conn.execute(
                        "UPDATE habits SET status = ?2, archived_at = ?3 WHERE uid = ?1",
                        params![op.entity_uid, status, arch],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "habit_journal" {
                if let (Some(habit_uid), Some(stamp), Some(note)) = (
                    op.payload_json.get("habit_uid").and_then(|v| v.as_str()),
                    op.payload_json.get("stamp").and_then(|v| v.as_i64()),
                    op.payload_json.get("note").and_then(|v| v.as_str()),
                ) {
                    let mood = op.payload_json.get("mood").and_then(|v| v.as_str());
                    let created_at = op.payload_json.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
                    let updated_at = op.payload_json.get("updated_at").and_then(|v| v.as_str()).unwrap_or(created_at);
                    self.conn.execute(
                        "INSERT INTO habit_journal(uid, habit_uid, stamp, mood, note, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(uid) DO UPDATE SET mood=excluded.mood, note=excluded.note, updated_at=excluded.updated_at",
                        params![op.entity_uid, habit_uid, stamp, mood, note, created_at, updated_at],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "custom_filter" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM custom_filters WHERE id = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let Ok(f) = serde_json::from_value::<CustomFilterDto>(op.payload_json.clone()) {
                    self.conn.execute(
                        "INSERT INTO custom_filters(id, name, color, list_uids_json, tags_json, priorities_json, date_scope, only_with_attachments, kind)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                         ON CONFLICT(id) DO UPDATE SET name=excluded.name, color=excluded.color, list_uids_json=excluded.list_uids_json, tags_json=excluded.tags_json, priorities_json=excluded.priorities_json, date_scope=excluded.date_scope, only_with_attachments=excluded.only_with_attachments, kind=excluded.kind",
                        params![f.id, f.name, f.color, serde_json::to_string(&f.list_uids)?, serde_json::to_string(&f.tags)?, serde_json::to_string(&f.priorities)?, f.date_scope, if f.only_with_attachments { 1 } else { 0 }, f.kind],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "task_template" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM task_templates WHERE id = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let Ok(t) = serde_json::from_value::<TaskTemplateDto>(op.payload_json.clone()) {
                    self.conn.execute(
                        "INSERT INTO task_templates(id, title, content, priority, tags_json, checklist_json, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT(id) DO UPDATE SET title=excluded.title, content=excluded.content, priority=excluded.priority, tags_json=excluded.tags_json, checklist_json=excluded.checklist_json, updated_at=excluded.updated_at",
                        params![t.id, t.title, t.content, t.priority, serde_json::to_string(&t.tags)?, serde_json::to_string(&t.checklist)?, t.created_at, t.updated_at],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "window_group" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM window_groups WHERE id = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let Ok(wg) = serde_json::from_value::<WindowGroupDto>(op.payload_json.clone()) {
                    self.conn.execute(
                        "INSERT INTO window_groups(id, name, hotkey, sort_order, windows_json, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(id) DO UPDATE SET name=excluded.name, hotkey=excluded.hotkey, sort_order=excluded.sort_order, windows_json=excluded.windows_json, updated_at=excluded.updated_at",
                        params![wg.id, wg.name, wg.hotkey, wg.sort_order, serde_json::to_string(&wg.windows)?, wg.created_at, wg.updated_at],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "agent_run" {
                let local_lex = self.get_entity_hlc("agent_run", &op.entity_uid)?;
                let should_apply_hlc = match local_lex.as_deref() {
                    Some(ll) => remote_lex.as_str() >= ll,
                    None => true,
                };
                if should_apply_hlc {
                    if op.op_kind == OpKind::Delete {
                        self.conn.execute("DELETE FROM agent_runs WHERE id = ?1", [&op.entity_uid])?;
                        self.conn.execute("DELETE FROM agent_run_snapshots WHERE run_id = ?1", [&op.entity_uid])?;
                        self.set_entity_hlc("agent_run", &op.entity_uid, &remote_lex)?;
                        applied += 1;
                    } else if let (Some(provider), Some(model_id), Some(prompt)) = (
                        op.payload_json.get("provider").and_then(|v| v.as_str()),
                        op.payload_json.get("model_id").and_then(|v| v.as_str()),
                        op.payload_json.get("prompt").and_then(|v| v.as_str()),
                    ) {
                        let session_id = op.payload_json.get("session_id").and_then(|v| v.as_str());
                        let summary = op.payload_json.get("summary").and_then(|v| v.as_str()).unwrap_or("");
                        let status = op.payload_json.get("status").and_then(|v| v.as_str()).unwrap_or("proposed");
                        let ops_applied = op.payload_json.get("ops_applied").and_then(|v| v.as_i64()).unwrap_or(0);
                        let ops_blocked = op.payload_json.get("ops_blocked").and_then(|v| v.as_i64()).unwrap_or(0);
                        let created_at = op.payload_json.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
                        let rolled_back_at = op.payload_json.get("rolled_back_at").and_then(|v| v.as_str());
                        let diff_json = op.payload_json.get("diff_json").and_then(|v| v.as_str());
                        let scope = op.payload_json.get("scope").and_then(|v| v.as_str()).unwrap_or("all");
                        let scope_id = op.payload_json.get("scope_id").and_then(|v| v.as_str());
                        let changeset_json = op.payload_json.get("changeset_json").and_then(|v| v.as_str());
                        let est_input_tokens = op.payload_json.get("est_input_tokens").and_then(|v| v.as_i64()).unwrap_or(0);
                        let source_device = op.payload_json.get("source_device").and_then(|v| v.as_str());
                        let updated_at = op.payload_json.get("updated_at").and_then(|v| v.as_str());
                        self.conn.execute(
                            "INSERT INTO agent_runs(
                                id, provider, model_id, session_id, prompt, summary, status,
                                ops_applied, ops_blocked, created_at, rolled_back_at, diff_json,
                                scope, scope_id, changeset_json, est_input_tokens, source_device, updated_at
                             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                             ON CONFLICT(id) DO UPDATE SET
                                provider = excluded.provider,
                                model_id = excluded.model_id,
                                session_id = excluded.session_id,
                                prompt = excluded.prompt,
                                summary = excluded.summary,
                                status = excluded.status,
                                ops_applied = excluded.ops_applied,
                                ops_blocked = excluded.ops_blocked,
                                rolled_back_at = excluded.rolled_back_at,
                                diff_json = COALESCE(excluded.diff_json, agent_runs.diff_json),
                                scope = excluded.scope,
                                scope_id = excluded.scope_id,
                                changeset_json = COALESCE(excluded.changeset_json, agent_runs.changeset_json),
                                est_input_tokens = excluded.est_input_tokens,
                                source_device = COALESCE(excluded.source_device, agent_runs.source_device),
                                updated_at = excluded.updated_at",
                            params![
                                op.entity_uid, provider, model_id, session_id, prompt, summary, status,
                                ops_applied, ops_blocked, created_at, rolled_back_at, diff_json,
                                scope, scope_id, changeset_json, est_input_tokens, source_device, updated_at
                            ],
                        )?;
                        self.set_entity_hlc("agent_run", &op.entity_uid, &remote_lex)?;
                        applied += 1;
                    }
                }
            } else if op.entity_type == "stats_report" {
                if let Ok(rep) = serde_json::from_value::<StatsReportDto>(op.payload_json.clone()) {
                    self.conn.execute(
                        "INSERT INTO stats_reports(id, period_key, scope, title, summary_json, markdown, created_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(id) DO UPDATE SET period_key=excluded.period_key, scope=excluded.scope, title=excluded.title, summary_json=excluded.summary_json, markdown=excluded.markdown",
                        params![rep.id, rep.period_key, rep.scope, rep.title, rep.summary_json, rep.markdown, rep.created_at],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "focus_baseline" {
                if let (Some(cnt), Some(mins)) = (
                    op.payload_json.get("total_count").and_then(|v| v.as_i64()),
                    op.payload_json.get("total_minutes").and_then(|v| v.as_i64()),
                ) {
                    self.conn.execute(
                        "UPDATE focus_stats_baseline SET total_count = ?1, total_minutes = ?2 WHERE id = 1",
                        params![cnt, mins],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "habit_checkin" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM habit_checkins WHERE uid = ?1", [&op.entity_uid])?;
                    if let Some(h_uid) = op.payload_json.get("habit_uid").and_then(|v| v.as_str()) {
                        self.conn.execute(
                            "UPDATE habits SET total_checkins = (SELECT COUNT(*) FROM habit_checkins WHERE habit_uid = ?1) WHERE uid = ?1",
                            [h_uid],
                        )?;
                    }
                    applied += 1;
                } else if let (Some(habit_uid), Some(stamp)) = (
                    op.payload_json.get("habit_uid").and_then(|v| v.as_str()),
                    op.payload_json.get("stamp").and_then(|v| v.as_i64()),
                ) {
                    let value = op.payload_json.get("value").and_then(|v| v.as_f64()).unwrap_or(1.0);
                    let goal = op.payload_json.get("goal").and_then(|v| v.as_f64()).unwrap_or(1.0);
                    let status = op.payload_json.get("status").and_then(|v| v.as_i64()).unwrap_or(2);
                    let checkin_at = op.payload_json.get("checkin_at").and_then(|v| v.as_str());
                    let op_at = op.payload_json.get("op_at").and_then(|v| v.as_str());
                    self.conn.execute(
                        "INSERT INTO habit_checkins(uid, habit_uid, stamp, value, goal, status, checkin_at, op_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT(uid) DO UPDATE SET value=excluded.value, status=excluded.status, op_at=excluded.op_at",
                        params![op.entity_uid, habit_uid, stamp, value, goal, status, checkin_at, op_at],
                    )?;
                    self.conn.execute(
                        "UPDATE habits SET total_checkins = (SELECT COUNT(*) FROM habit_checkins WHERE habit_uid = ?1) WHERE uid = ?1",
                        [habit_uid],
                    )?;
                    applied += 1;
                }
            } else if op.entity_type == "app_setting" {
                if let (Some(key), Some(value)) = (
                    op.payload_json.get("key").and_then(|v| v.as_str()),
                    op.payload_json.get("value").and_then(|v| v.as_str()),
                ) {
                    if !is_local_only_setting_key(key) {
                        if key == "app_prefs_v1" {
                            if let Ok(mut incoming) = serde_json::from_str::<AppPrefsDto>(value) {
                                let local_prefs = self.get_app_prefs().unwrap_or_default();
                                merge_incoming_app_prefs_preserving_secrets(&local_prefs, &mut incoming);
                                if let Ok(merged) = serde_json::to_string(&incoming) {
                                    let _ = self.set_setting(key, &merged);
                                }
                            }
                        } else {
                            let _ = self.set_setting(key, value);
                        }
                        applied += 1;
                    }
                }
            } else if op.entity_type == "focus_config" {
                if let Ok(cfg_str) = serde_json::to_string(&op.payload_json) {
                    let _ = self.set_setting("focus_config", &cfg_str);
                    applied += 1;
                }
            } else if op.entity_type == "focus_session" {
                if op.op_kind == OpKind::Delete {
                    self.conn.execute("DELETE FROM focus_sessions_log WHERE id = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let (Some(started_at), Some(ended_at), Some(duration_sec), Some(mode)) = (
                    op.payload_json.get("started_at").and_then(|v| v.as_str()),
                    op.payload_json.get("ended_at").and_then(|v| v.as_str()),
                    op.payload_json.get("duration_sec").and_then(|v| v.as_i64()),
                    op.payload_json.get("mode").and_then(|v| v.as_str()),
                ) {
                    let item_uid = op.payload_json.get("item_uid").and_then(|v| v.as_str());
                    let inserted = self.conn.execute(
                        "INSERT OR IGNORE INTO focus_sessions_log(id, item_uid, started_at, ended_at, duration_sec, mode, completed)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
                        params![op.entity_uid, item_uid, started_at, ended_at, duration_sec, mode],
                    )?;
                    if inserted > 0 {
                        if let Some(uid) = item_uid {
                            self.conn.execute(
                                "UPDATE items SET focus_sessions = focus_sessions + 1 WHERE uid = ?1",
                                [uid],
                            )?;
                        }
                    }
                    applied += 1;
                }
            } else if op.entity_type == "focus_runtime" {
                let local_lex = self.get_entity_hlc("focus_runtime", "singleton")?;
                let is_newer = local_lex
                    .as_deref()
                    .map(|ll| remote_lex.as_str() >= ll)
                    .unwrap_or(true);
                if is_newer {
                    if let Ok(raw) = serde_json::to_string(&op.payload_json) {
                        let _ = self.set_setting("focus_runtime_remote_v1", &raw);
                        let _ = self.set_entity_hlc("focus_runtime", "singleton", &remote_lex);
                        applied += 1;
                    }
                }
            } else if op.entity_type == "note_folder" {
                if op.op_kind == OpKind::Delete {
                    let parent_opt: Option<String> = self
                        .conn
                        .query_row("SELECT parent_uid FROM note_folders WHERE uid = ?1", [&op.entity_uid], |r| r.get(0))
                        .optional()?
                        .flatten();
                    self.conn.execute(
                        "UPDATE note_folders SET parent_uid = ?2 WHERE parent_uid = ?1",
                        params![op.entity_uid, parent_opt.as_deref()],
                    )?;
                    self.conn.execute(
                        "UPDATE items SET folder_uid = ?2 WHERE folder_uid = ?1",
                        params![op.entity_uid, parent_opt.as_deref()],
                    )?;
                    self.conn.execute("DELETE FROM note_folders WHERE uid = ?1", [&op.entity_uid])?;
                    applied += 1;
                } else if let (Some(list_uid), Some(name)) = (
                    op.payload_json.get("list_uid").and_then(|v| v.as_str()),
                    op.payload_json.get("name").and_then(|v| v.as_str()),
                ) {
                    let parent_uid = op.payload_json.get("parent_uid").and_then(|v| v.as_str());
                    let sort_order = op
                        .payload_json
                        .get("sort_order")
                        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok())))
                        .unwrap_or(0);
                    let created_at = op.payload_json.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
                    let updated_at = op.payload_json.get("updated_at").and_then(|v| v.as_str()).unwrap_or("");
                    self.conn.execute(
                        "INSERT INTO note_folders(uid, list_uid, parent_uid, name, sort_order, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                         ON CONFLICT(uid) DO UPDATE SET
                            list_uid = excluded.list_uid,
                            parent_uid = excluded.parent_uid,
                            name = excluded.name,
                            sort_order = excluded.sort_order,
                            updated_at = excluded.updated_at",
                        params![op.entity_uid, list_uid, parent_uid, name, sort_order, created_at, updated_at],
                    )?;
                    applied += 1;
                }
            }
        }
        for item_uid in touched_item_uids {
            let _ = Self::rebuild_pending_reminders_for_item_tx(&self.conn, &item_uid);
        }
        self.persist_hlc()?;
        Ok(applied)
    }

    pub fn export_sync_snapshot_gz(&self) -> Result<(Vec<u8>, SyncSnapshotStats)> {
        Self::export_sync_snapshot_conn(&self.conn, 0)
    }

    /// Exports a consistent snapshot AND reads local `sync_last_seq` atomically in one read transaction (BL-158).
    pub fn export_sync_snapshot_gz_with_seq(&mut self) -> Result<(Vec<u8>, SyncSnapshotStats, i64)> {
        let tx = self.conn.transaction()?;
        let base_seq: i64 = tx
            .query_row(
                "SELECT value FROM app_settings WHERE key = 'sync_last_seq'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(0)
            .max(0);
        let (gz_bytes, mut stats) = Self::export_sync_snapshot_conn(&tx, base_seq)?;
        tx.commit()?;
        stats.server_seq = base_seq;
        Ok((gz_bytes, stats, base_seq))
    }

    fn export_sync_snapshot_conn(conn: &Connection, server_seq: i64) -> Result<(Vec<u8>, SyncSnapshotStats)> {
        #[derive(Serialize, Deserialize)]
        struct SnapshotFocusLog {
            id: String,
            item_uid: Option<String>,
            started_at: String,
            ended_at: String,
            duration_sec: i64,
            mode: String,
        }
        #[derive(Serialize, Deserialize)]
        struct SyncSnapshotBundle {
            version: u32,
            lists: Vec<ListRecord>,
            sections: Vec<SectionRecord>,
            tags: Vec<TagRecord>,
            items: Vec<ItemRecord>,
            habit_sections: Vec<HabitSectionRecord>,
            habits: Vec<HabitRecord>,
            habit_checkins: Vec<HabitCheckinRecord>,
            focus_baseline: (i64, i64),
            focus_sessions: Vec<SnapshotFocusLog>,
            app_settings: Vec<(String, String)>,
            #[serde(default)]
            habit_journal: Vec<HabitJournalEntryDto>,
            #[serde(default)]
            custom_filters: Vec<CustomFilterDto>,
            #[serde(default)]
            task_templates: Vec<TaskTemplateDto>,
            #[serde(default)]
            window_groups: Vec<WindowGroupDto>,
            #[serde(default)]
            stats_reports: Vec<StatsReportDto>,
            #[serde(default)]
            agent_runs: Vec<serde_json::Value>,
            #[serde(default)]
            note_folders: Vec<NoteFolderDto>,
        }

        let lists: Vec<ListRecord> = {
            let mut s = conn.prepare(
                "SELECT uid, source, source_id, name, kind, color, view_mode, archived, sort_order,
                        icon, folder_name, COALESCE(smart_list_visibility, 'all'), COALESCE(ai_protected, 0),
                        COALESCE(list_role, 'standard'), COALESCE(is_work_scope, 0)
                 FROM lists",
            )?;
            let x = s.query_map([], |r| {
                Ok(ListRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    source: r.get(1)?,
                    source_id: r.get(2)?,
                    name: r.get(3)?,
                    kind: r.get(4)?,
                    color: r.get(5)?,
                    view_mode: r.get(6)?,
                    archived: r.get::<_, i64>(7)? != 0,
                    sort_order: r.get(8)?,
                    icon: r.get(9)?,
                    folder_name: r.get(10)?,
                    smart_list_visibility: r.get::<_, String>(11).unwrap_or_else(|_| "all".into()),
                    ai_protected: r.get::<_, i64>(12).unwrap_or(0) != 0,
                    list_role: r.get::<_, String>(13).unwrap_or_else(|_| "standard".into()),
                    is_work_scope: r.get::<_, i64>(14).unwrap_or(0) != 0,
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let sections: Vec<SectionRecord> = {
            let mut s = conn.prepare("SELECT uid, list_uid, name, sort_order FROM sections")?;
            let x = s.query_map([], |r| {
                Ok(SectionRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    list_uid: r.get(1)?,
                    name: r.get(2)?,
                    sort_order: r.get(3)?,
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let tags: Vec<TagRecord> = {
            let mut s = conn.prepare("SELECT uid, name, label, parent_uid, color, sort_order, pinned, COALESCE(ai_protected, 0) FROM tags")?;
            let x = s.query_map([], |r| {
                Ok(TagRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    name: r.get(1)?,
                    label: r.get(2)?,
                    parent_uid: r.get(3)?,
                    color: r.get(4)?,
                    sort_order: r.get(5)?,
                    pinned: r.get::<_, i64>(6)? != 0,
                    ai_protected: r.get::<_, i64>(7).unwrap_or(0) != 0,
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let mut chk_map: HashMap<String, Vec<ChecklistItem>> = HashMap::new();
        {
            let mut s = conn.prepare("SELECT item_uid, id, title, completed, sort_order, completed_at, reminder_at FROM checklist_items ORDER BY sort_order ASC")?;
            let rows = s.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    ChecklistItem {
                        id: r.get(1)?,
                        title: r.get(2)?,
                        completed: r.get::<_, i64>(3)? != 0,
                        sort_order: r.get(4)?,
                        completed_at: r.get(5)?,
                        reminder_at: r.get(6)?,
                    },
                ))
            })?;
            for row in rows {
                let (i_uid, c) = row?;
                chk_map.entry(i_uid).or_default().push(c);
            }
        }
        let checklist_count: usize = chk_map.values().map(|v| v.len()).sum();

        let mut att_map: HashMap<String, Vec<AttachmentRef>> = HashMap::new();
        {
            let mut s = conn.prepare("SELECT item_uid, id, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available FROM attachments")?;
            let rows = s.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    AttachmentRef {
                        id: r.get(1)?,
                        ref_id: r.get(2)?,
                        file_name: r.get(3)?,
                        file_type: r.get(4)?,
                        size_bytes: r.get(5)?,
                        sha256: r.get(6)?,
                        vault_rel_path: r.get(7)?,
                        available: r.get::<_, i64>(8)? != 0,
                    },
                ))
            })?;
            for row in rows {
                let (i_uid, a) = row?;
                att_map.entry(i_uid).or_default().push(a);
            }
        }

        let mut items: Vec<ItemRecord> = {
            let mut s = conn.prepare(
                "SELECT uid, source, source_id, kind, status, title, desc_text, content, content_sha256,
                        list_uid, list_name, section_uid, section_name, parent_uid, children_uids_json,
                        priority, pinned, tags_json, start_at, due_at, all_day, timezone,
                        repeat_rrule, reminders_json, progress, focus_sessions, sort_order,
                        created_at, updated_at, completed_at, deleted_at, vault_rel_path, COALESCE(ai_protected, 0),
                        jedi_box, COALESCE(is_green, 0), COALESCE(is_project, 0), defer_until, last_rephrased_at, COALESCE(repeat_mode, 'calendar'),
                        folder_uid
                 FROM items",
            )?;
            let x = s.query_map([], |r| {
                let uid: String = r.get(0)?;
                let children_raw: String = r.get(14)?;
                let tags_raw: String = r.get(17)?;
                let rem_raw: String = r.get(23)?;
                let prio_i: i32 = r.get(15)?;
                Ok(ItemRecord {
                    schema_version: 2,
                    uid,
                    source: r.get(1)?,
                    source_id: r.get(2)?,
                    kind: r.get(3)?,
                    status: r.get(4)?,
                    title: r.get(5)?,
                    desc: r.get(6)?,
                    content: r.get(7)?,
                    content_sha256: r.get(8)?,
                    list_uid: r.get(9)?,
                    list_name: r.get(10)?,
                    section_uid: r.get(11)?,
                    section_name: r.get(12)?,
                    parent_uid: r.get(13)?,
                    children_uids: serde_json::from_str(&children_raw).unwrap_or_default(),
                    priority: int_to_priority(prio_i).to_string(),
                    pinned: r.get::<_, i64>(16)? != 0,
                    tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                    start_at: r.get(18)?,
                    due_at: r.get(19)?,
                    all_day: r.get::<_, i64>(20)? != 0,
                    timezone: r.get(21)?,
                    repeat_rrule: r.get(22)?,
                    reminders: serde_json::from_str(&rem_raw).unwrap_or_default(),
                    progress: r.get(24)?,
                    focus_sessions: r.get(25)?,
                    sort_order: r.get(26)?,
                    created_at: r.get(27)?,
                    updated_at: r.get(28)?,
                    completed_at: r.get(29)?,
                    deleted_at: r.get(30)?,
                    vault_rel_path: r.get(31)?,
                    checklist: Vec::new(),
                    attachments: Vec::new(),
                    ai_protected: r.get::<_, i64>(32).unwrap_or(0) != 0,
                    jedi_box: r.get(33).unwrap_or(None),
                    is_green: r.get::<_, i64>(34).unwrap_or(0) != 0,
                    is_project: r.get::<_, i64>(35).unwrap_or(0) != 0,
                    defer_until: r.get(36).unwrap_or(None),
                    last_rephrased_at: r.get(37).unwrap_or(None),
                    repeat_mode: r.get::<_, String>(38).unwrap_or_else(|_| "calendar".into()),
                    folder_uid: r.get(39).unwrap_or(None),
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        for it in &mut items {
            if let Some(c) = chk_map.remove(&it.uid) {
                it.checklist = c;
            }
            if let Some(a) = att_map.remove(&it.uid) {
                it.attachments = a;
            }
        }

        let habit_sections: Vec<HabitSectionRecord> = {
            let mut s = conn.prepare("SELECT uid, raw_name, name, sort_order FROM habit_sections")?;
            let x = s.query_map([], |r| {
                Ok(HabitSectionRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    raw_name: r.get(1)?,
                    name: r.get(2)?,
                    sort_order: r.get(3)?,
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let habits: Vec<HabitRecord> = {
            let mut s = conn.prepare(
                "SELECT uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, total_checkins, status, encouragement, created_at, archived_at,
                        icon, color, start_date, target_days, COALESCE(auto_journal, 0),
                        COALESCE(jedi_kind, 'practice'), COALESCE(input_mode, 'boolean')
                 FROM habits",
            )?;
            let x = s.query_map([], |r| {
                let rem_raw: String = r.get(8)?;
                Ok(HabitRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    name: r.get(1)?,
                    section_uid: r.get(2)?,
                    habit_type: r.get(3)?,
                    goal: r.get(4)?,
                    step: r.get(5)?,
                    unit: r.get(6)?,
                    repeat_rrule: r.get(7)?,
                    reminders: serde_json::from_str(&rem_raw).unwrap_or_default(),
                    total_checkins: r.get(9)?,
                    status: r.get(10)?,
                    encouragement: r.get(11)?,
                    created_at: r.get(12)?,
                    archived_at: r.get(13)?,
                    icon: r.get(14)?,
                    color: r.get(15)?,
                    start_date: r.get(16)?,
                    target_days: r.get(17)?,
                    auto_journal: r.get::<_, i64>(18).unwrap_or(0) != 0,
                    jedi_kind: r.get::<_, String>(19).unwrap_or_else(|_| "practice".into()),
                    input_mode: r.get::<_, String>(20).unwrap_or_else(|_| "boolean".into()),
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let habit_checkins: Vec<HabitCheckinRecord> = {
            let mut s = conn.prepare("SELECT uid, habit_uid, stamp, value, goal, status, checkin_at, op_at FROM habit_checkins")?;
            let x = s.query_map([], |r| {
                Ok(HabitCheckinRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    habit_uid: r.get(1)?,
                    stamp: r.get(2)?,
                    value: r.get(3)?,
                    goal: r.get(4)?,
                    status: r.get(5)?,
                    checkin_at: r.get(6)?,
                    op_at: r.get(7)?,
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let focus_baseline: (i64, i64) = conn
            .query_row("SELECT total_count, total_minutes FROM focus_stats_baseline WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap_or((0, 0));

        let focus_sessions: Vec<SnapshotFocusLog> = {
            let mut s = conn.prepare("SELECT id, item_uid, started_at, ended_at, duration_sec, mode FROM focus_sessions_log WHERE completed = 1")?;
            let x = s.query_map([], |r| {
                Ok(SnapshotFocusLog {
                    id: r.get(0)?,
                    item_uid: r.get(1)?,
                    started_at: r.get(2)?,
                    ended_at: r.get(3)?,
                    duration_sec: r.get(4)?,
                    mode: r.get(5)?,
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let app_settings: Vec<(String, String)> = {
            let mut s = conn.prepare("SELECT key, value FROM app_settings")?;
            let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.filter_map(|res| {
                res.ok()
                    .filter(|(k, _)| !is_local_only_setting_key(k.as_str()))
                    .map(|(k, v)| {
                        if k == "app_prefs_v1" {
                            if let Ok(mut prefs) = serde_json::from_str::<AppPrefsDto>(&v) {
                                prefs.mcp.bearer_token.clear();
                                prefs.ai.api_key.clear();
                                if let Ok(clean_v) = serde_json::to_string(&prefs) {
                                    return (k, clean_v);
                                }
                            }
                        }
                        (k, v)
                    })
            }).collect()
        };

        let stats = SyncSnapshotStats {
            lists: lists.len(),
            sections: sections.len(),
            tags: tags.len(),
            items: items.len(),
            checklist_items: checklist_count,
            habits: habits.len(),
            habit_checkins: habit_checkins.len(),
            focus_sessions: focus_sessions.len(),
            compressed_bytes: 0,
            server_seq,
        };

        let habit_journal: Vec<HabitJournalEntryDto> = {
            let mut s = conn.prepare("SELECT uid, habit_uid, stamp, mood, note, created_at, updated_at FROM habit_journal")?;
            let x = s.query_map([], |r| {
                Ok(HabitJournalEntryDto {
                    uid: r.get(0)?,
                    habit_uid: r.get(1)?,
                    stamp: r.get(2)?,
                    mood: r.get(3)?,
                    note: r.get(4)?,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        let custom_filters: Vec<CustomFilterDto> = {
            let mut s = conn.prepare(
                "SELECT id, name, color, list_uids_json, tags_json, priorities_json, date_scope, only_with_attachments, kind
                 FROM custom_filters ORDER BY name ASC",
            )?;
            let x = s
                .query_map([], |r| {
                    Ok(CustomFilterDto {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        color: r.get(2)?,
                        list_uids: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                        tags: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                        priorities: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                        date_scope: r.get(6)?,
                        only_with_attachments: r.get::<_, i64>(7)? != 0,
                        kind: r.get(8)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        let task_templates: Vec<TaskTemplateDto> = {
            let mut s = conn.prepare(
                "SELECT id, title, content, priority, tags_json, checklist_json, created_at, updated_at
                 FROM task_templates ORDER BY updated_at DESC",
            )?;
            let x = s
                .query_map([], |r| {
                    let tags_raw: String = r.get(4)?;
                    let chk_raw: String = r.get(5)?;
                    Ok(TaskTemplateDto {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        content: r.get(2)?,
                        priority: r.get(3)?,
                        tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                        checklist: serde_json::from_str(&chk_raw).unwrap_or_default(),
                        created_at: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        let window_groups: Vec<WindowGroupDto> = {
            let mut s = conn.prepare(
                "SELECT id, name, hotkey, sort_order, windows_json, created_at, updated_at
                 FROM window_groups ORDER BY sort_order ASC, name ASC",
            )?;
            let x = s
                .query_map([], |r| {
                    let raw_win: String = r.get(4)?;
                    let windows = serde_json::from_str(&raw_win).unwrap_or_default();
                    Ok(WindowGroupDto {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        hotkey: r.get(2)?,
                        sort_order: r.get(3)?,
                        windows,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        let stats_reports: Vec<StatsReportDto> = {
            let mut s = conn.prepare(
                "SELECT id, period_key, scope, title, summary_json, markdown, created_at
                 FROM stats_reports ORDER BY created_at DESC LIMIT 200",
            )?;
            let x = s
                .query_map([], |r| {
                    Ok(StatsReportDto {
                        id: r.get(0)?,
                        period_key: r.get(1)?,
                        scope: r.get(2)?,
                        title: r.get(3)?,
                        summary_json: r.get(4)?,
                        markdown: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        let snap_ai_lim: i64 = conn
            .query_row("SELECT value FROM app_settings WHERE key = 'app_prefs_v1'", [], |r| r.get::<_, String>(0))
            .optional()?
            .and_then(|raw| serde_json::from_str::<AppPrefsDto>(&raw).ok())
            .map(|p| p.ai.history_limit)
            .unwrap_or(20)
            .clamp(5, 50) as i64;
        let agent_runs: Vec<serde_json::Value> = {
            let mut s = conn.prepare(
                "SELECT id, provider, model_id, session_id, prompt, summary, status,
                        ops_applied, ops_blocked, created_at, rolled_back_at, diff_json,
                        COALESCE(scope, 'all'), scope_id, changeset_json,
                        COALESCE(est_input_tokens, 0), source_device, updated_at
                 FROM agent_runs
                 ORDER BY created_at DESC, rowid DESC
                 LIMIT ?1",
            )?;
            let x = s
                .query_map([snap_ai_lim], |r| {
                    Ok(serde_json::json!({
                        "id": r.get::<_, String>(0)?,
                        "provider": r.get::<_, String>(1)?,
                        "model_id": r.get::<_, String>(2)?,
                        "session_id": r.get::<_, Option<String>>(3)?,
                        "prompt": r.get::<_, String>(4)?,
                        "summary": r.get::<_, String>(5)?,
                        "status": r.get::<_, String>(6)?,
                        "ops_applied": r.get::<_, i64>(7)?,
                        "ops_blocked": r.get::<_, i64>(8)?,
                        "created_at": r.get::<_, String>(9)?,
                        "rolled_back_at": r.get::<_, Option<String>>(10)?,
                        "diff_json": r.get::<_, Option<String>>(11)?,
                        "scope": r.get::<_, String>(12)?,
                        "scope_id": r.get::<_, Option<String>>(13)?,
                        "changeset_json": r.get::<_, Option<String>>(14)?,
                        "est_input_tokens": r.get::<_, i64>(15)?,
                        "source_device": r.get::<_, Option<String>>(16)?,
                        "updated_at": r.get::<_, Option<String>>(17)?,
                    }))
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let note_folders: Vec<NoteFolderDto> = {
            let mut s = conn.prepare(
                "SELECT uid, list_uid, parent_uid, name, sort_order, created_at, updated_at
                 FROM note_folders ORDER BY list_uid ASC, COALESCE(parent_uid, '') ASC, sort_order ASC, name ASC",
            )?;
            let x = s
                .query_map([], |r| {
                    Ok(NoteFolderDto {
                        uid: r.get(0)?,
                        list_uid: r.get(1)?,
                        parent_uid: r.get(2)?,
                        name: r.get(3)?,
                        sort_order: r.get::<_, Option<i64>>(4)?.map(|v| v.to_string()),
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        deleted_at: None,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };

        let bundle = SyncSnapshotBundle {
            version: 2,
            lists,
            sections,
            tags,
            items,
            habit_sections,
            habits,
            habit_checkins,
            focus_baseline,
            focus_sessions,
            app_settings,
            habit_journal,
            custom_filters,
            task_templates,
            window_groups,
            stats_reports,
            agent_runs,
            note_folders,
        };

        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        serde_json::to_writer(&mut enc, &bundle)?;
        let gz_bytes = enc.finish()?;
        let mut final_stats = stats;
        final_stats.compressed_bytes = gz_bytes.len();
        Ok((gz_bytes, final_stats))
    }

    pub fn import_sync_snapshot_gz(&mut self, gz_bytes: &[u8]) -> Result<SyncSnapshotStats> {
        #[derive(Deserialize)]
        struct SnapshotFocusLog {
            id: String,
            item_uid: Option<String>,
            started_at: String,
            ended_at: String,
            duration_sec: i64,
            mode: String,
        }
        #[derive(Deserialize)]
        struct SyncSnapshotBundle {
            #[allow(dead_code)]
            version: u32,
            lists: Vec<ListRecord>,
            sections: Vec<SectionRecord>,
            tags: Vec<TagRecord>,
            items: Vec<ItemRecord>,
            habit_sections: Vec<HabitSectionRecord>,
            habits: Vec<HabitRecord>,
            habit_checkins: Vec<HabitCheckinRecord>,
            focus_baseline: (i64, i64),
            focus_sessions: Vec<SnapshotFocusLog>,
            #[serde(default)]
            app_settings: Vec<(String, String)>,
            #[serde(default)]
            habit_journal: Vec<HabitJournalEntryDto>,
            #[serde(default)]
            custom_filters: Vec<CustomFilterDto>,
            #[serde(default)]
            task_templates: Vec<TaskTemplateDto>,
            #[serde(default)]
            window_groups: Vec<WindowGroupDto>,
            #[serde(default)]
            stats_reports: Vec<StatsReportDto>,
            #[serde(default)]
            agent_runs: Vec<serde_json::Value>,
            #[serde(default)]
            note_folders: Vec<NoteFolderDto>,
        }

        let mut dec = GzDecoder::new(gz_bytes);
        let mut raw = Vec::new();
        dec.read_to_end(&mut raw).context("decompressing snapshot")?;
        let bundle: SyncSnapshotBundle = serde_json::from_slice(&raw).context("parsing snapshot JSON")?;

        let local_prefs_before = self.get_app_prefs().unwrap_or_default();
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "DELETE FROM checklist_items;
             DELETE FROM item_tags;
             DELETE FROM attachments;
             DELETE FROM items;
             DELETE FROM note_folders;
             DELETE FROM sections;
             DELETE FROM tags;
             DELETE FROM lists;
             DELETE FROM habit_journal;
             DELETE FROM habit_checkins;
             DELETE FROM habits;
             DELETE FROM habit_sections;
             DELETE FROM focus_sessions_log;
             DELETE FROM custom_filters;
             DELETE FROM task_templates;
             DELETE FROM window_groups;
             DELETE FROM stats_reports;
             DELETE FROM sync_item_field_hlc;
             DELETE FROM sync_entity_hlc;
             DELETE FROM op_log;",
        )?;

        {
            let mut stmt_list = tx.prepare_cached(
                "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order, icon, folder_name, smart_list_visibility, ai_protected, list_role, is_work_scope) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            )?;
            for l in &bundle.lists {
                stmt_list.execute(params![
                    l.uid, l.source, l.source_id, l.name, l.kind, l.color, l.view_mode,
                    if l.archived { 1 } else { 0 }, l.sort_order, l.icon, l.folder_name,
                    l.smart_list_visibility, if l.ai_protected { 1 } else { 0 },
                    l.list_role, if l.is_work_scope { 1 } else { 0 }
                ])?;
            }

            let mut stmt_sec = tx.prepare_cached(
                "INSERT INTO sections(uid, list_uid, name, sort_order) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for s in &bundle.sections {
                stmt_sec.execute(params![s.uid, s.list_uid, s.name, s.sort_order])?;
            }

            let mut stmt_tag = tx.prepare_cached(
                "INSERT INTO tags(uid, name, label, parent_uid, color, sort_order, pinned, ai_protected) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for t in &bundle.tags {
                stmt_tag.execute(params![t.uid, t.name, t.label, t.parent_uid, t.color, t.sort_order, if t.pinned { 1 } else { 0 }, if t.ai_protected { 1 } else { 0 }])?;
            }

            let mut stmt_item = tx.prepare_cached(
                "INSERT INTO items(
                    uid, source, source_id, kind, status, title, desc_text, content, content_sha256,
                    list_uid, list_name, section_uid, section_name, parent_uid, children_uids_json,
                    priority, pinned, tags_text, tags_json, start_at, due_at, due_epoch_ms, all_day, timezone,
                    repeat_rrule, reminders_json, progress, focus_sessions, sort_order,
                    created_at, updated_at, completed_at, deleted_at, vault_rel_path, ai_protected,
                    jedi_box, is_green, is_project, defer_until, last_rephrased_at, repeat_mode, folder_uid
                 ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                    ?10, ?11, ?12, ?13, ?14, ?15,
                    ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24,
                    ?25, ?26, ?27, ?28, ?29,
                    ?30, ?31, ?32, ?33, ?34, ?35,
                    ?36, ?37, ?38, ?39, ?40, ?41, ?42
                 )",
            )?;
            let mut stmt_chk = tx.prepare_cached(
                "INSERT INTO checklist_items(id, item_uid, title, completed, sort_order, completed_at, reminder_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            let mut stmt_itag = tx.prepare_cached(
                "INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)",
            )?;
            let mut stmt_att = tx.prepare_cached(
                "INSERT INTO attachments(id, item_uid, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;

            for it in &bundle.items {
                let children_json = serde_json::to_string(&it.children_uids)?;
                let tags_json = serde_json::to_string(&it.tags)?;
                let tags_text = it.tags.join(" ");
                let rem_json = serde_json::to_string(&it.reminders)?;
                let prio_int = priority_to_int(&it.priority);
                let due_ms = it.due_at.as_deref().and_then(parse_rfc3339_ms);
                stmt_item.execute(params![
                    it.uid, it.source, it.source_id, it.kind, it.status, it.title, it.desc, it.content, it.content_sha256,
                    it.list_uid, it.list_name, it.section_uid, it.section_name, it.parent_uid, children_json,
                    prio_int, if it.pinned { 1 } else { 0 }, tags_text, tags_json, it.start_at, it.due_at, due_ms,
                    if it.all_day { 1 } else { 0 }, it.timezone, it.repeat_rrule, rem_json, it.progress,
                    it.focus_sessions, it.sort_order, it.created_at, it.updated_at, it.completed_at, it.deleted_at, it.vault_rel_path,
                    if it.ai_protected { 1 } else { 0 },
                    it.jedi_box, if it.is_green { 1 } else { 0 }, if it.is_project { 1 } else { 0 },
                    it.defer_until, it.last_rephrased_at, it.repeat_mode, it.folder_uid
                ])?;
                for c in &it.checklist {
                    stmt_chk.execute(params![c.id, it.uid, c.title, if c.completed { 1 } else { 0 }, c.sort_order, c.completed_at, c.reminder_at])?;
                }
                for tg in &it.tags {
                    stmt_itag.execute(params![it.uid, tg.to_lowercase()])?;
                }
                for a in &it.attachments {
                    stmt_att.execute(params![a.id, it.uid, a.ref_id, a.file_name, a.file_type, a.size_bytes, a.sha256, a.vault_rel_path, if a.available { 1 } else { 0 }])?;
                }
            }

            let mut stmt_hsec = tx.prepare_cached("INSERT INTO habit_sections(uid, raw_name, name, sort_order) VALUES (?1, ?2, ?3, ?4)")?;
            for hs in &bundle.habit_sections {
                stmt_hsec.execute(params![hs.uid, hs.raw_name, hs.name, hs.sort_order])?;
            }

            let mut stmt_hab = tx.prepare_cached(
                "INSERT INTO habits(uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, total_checkins, status, encouragement, created_at, archived_at, icon, color, start_date, target_days, auto_journal, jedi_kind, input_mode)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
            )?;
            for h in &bundle.habits {
                let rem_json = serde_json::to_string(&h.reminders)?;
                stmt_hab.execute(params![
                    h.uid, h.name, h.section_uid, h.habit_type, h.goal, h.step, h.unit,
                    h.repeat_rrule, rem_json, h.total_checkins, h.status, h.encouragement, h.created_at, h.archived_at,
                    h.icon, h.color, h.start_date, h.target_days, if h.auto_journal { 1 } else { 0 },
                    h.jedi_kind, h.input_mode
                ])?;
            }

            let mut stmt_hchk = tx.prepare_cached(
                "INSERT INTO habit_checkins(uid, habit_uid, stamp, value, goal, status, checkin_at, op_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for hc in &bundle.habit_checkins {
                stmt_hchk.execute(params![hc.uid, hc.habit_uid, hc.stamp, hc.value, hc.goal, hc.status, hc.checkin_at, hc.op_at])?;
            }

            let mut stmt_hj = tx.prepare_cached(
                "INSERT INTO habit_journal(uid, habit_uid, stamp, mood, note, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for hj in &bundle.habit_journal {
                stmt_hj.execute(params![hj.uid, hj.habit_uid, hj.stamp, hj.mood, hj.note, hj.created_at, hj.updated_at])?;
            }

            let mut stmt_flt = tx.prepare_cached(
                "INSERT INTO custom_filters(id, name, color, list_uids_json, tags_json, priorities_json, date_scope, only_with_attachments, kind) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for flt in &bundle.custom_filters {
                stmt_flt.execute(params![
                    flt.id, flt.name, flt.color,
                    serde_json::to_string(&flt.list_uids)?,
                    serde_json::to_string(&flt.tags)?,
                    serde_json::to_string(&flt.priorities)?,
                    flt.date_scope, if flt.only_with_attachments { 1 } else { 0 }, flt.kind
                ])?;
            }

            let mut stmt_tpl = tx.prepare_cached(
                "INSERT INTO task_templates(id, title, content, priority, tags_json, checklist_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?;
            for tpl in &bundle.task_templates {
                stmt_tpl.execute(params![
                    tpl.id, tpl.title, tpl.content, tpl.priority,
                    serde_json::to_string(&tpl.tags)?, serde_json::to_string(&tpl.checklist)?,
                    tpl.created_at, tpl.updated_at
                ])?;
            }

            let mut stmt_wg = tx.prepare_cached(
                "INSERT INTO window_groups(id, name, hotkey, sort_order, windows_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for wg in &bundle.window_groups {
                stmt_wg.execute(params![wg.id, wg.name, wg.hotkey, wg.sort_order, serde_json::to_string(&wg.windows)?, wg.created_at, wg.updated_at])?;
            }

            let mut stmt_rep = tx.prepare_cached(
                "INSERT INTO stats_reports(id, period_key, scope, title, summary_json, markdown, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for rep in &bundle.stats_reports {
                stmt_rep.execute(params![rep.id, rep.period_key, rep.scope, rep.title, rep.summary_json, rep.markdown, rep.created_at])?;
            }

            if !bundle.agent_runs.is_empty() {
                let mut stmt_ar = tx.prepare_cached(
                    "INSERT INTO agent_runs(
                        id, provider, model_id, session_id, prompt, summary, status,
                        ops_applied, ops_blocked, created_at, rolled_back_at, diff_json,
                        scope, scope_id, changeset_json, est_input_tokens, source_device, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                     ON CONFLICT(id) DO UPDATE SET
                        provider = excluded.provider,
                        model_id = excluded.model_id,
                        session_id = excluded.session_id,
                        prompt = excluded.prompt,
                        summary = excluded.summary,
                        status = excluded.status,
                        ops_applied = excluded.ops_applied,
                        ops_blocked = excluded.ops_blocked,
                        rolled_back_at = excluded.rolled_back_at,
                        diff_json = COALESCE(excluded.diff_json, agent_runs.diff_json),
                        scope = excluded.scope,
                        scope_id = excluded.scope_id,
                        changeset_json = COALESCE(excluded.changeset_json, agent_runs.changeset_json),
                        est_input_tokens = excluded.est_input_tokens,
                        source_device = COALESCE(excluded.source_device, agent_runs.source_device),
                        updated_at = excluded.updated_at",
                )?;
                for ar in &bundle.agent_runs {
                    let (Some(id), Some(provider), Some(model_id), Some(prompt)) = (
                        ar.get("id").and_then(|v| v.as_str()),
                        ar.get("provider").and_then(|v| v.as_str()),
                        ar.get("model_id").and_then(|v| v.as_str()),
                        ar.get("prompt").and_then(|v| v.as_str()),
                    ) else { continue };
                    stmt_ar.execute(params![
                        id,
                        provider,
                        model_id,
                        ar.get("session_id").and_then(|v| v.as_str()),
                        prompt,
                        ar.get("summary").and_then(|v| v.as_str()).unwrap_or(""),
                        ar.get("status").and_then(|v| v.as_str()).unwrap_or("proposed"),
                        ar.get("ops_applied").and_then(|v| v.as_i64()).unwrap_or(0),
                        ar.get("ops_blocked").and_then(|v| v.as_i64()).unwrap_or(0),
                        ar.get("created_at").and_then(|v| v.as_str()).unwrap_or(""),
                        ar.get("rolled_back_at").and_then(|v| v.as_str()),
                        ar.get("diff_json").and_then(|v| v.as_str()),
                        ar.get("scope").and_then(|v| v.as_str()).unwrap_or("all"),
                        ar.get("scope_id").and_then(|v| v.as_str()),
                        ar.get("changeset_json").and_then(|v| v.as_str()),
                        ar.get("est_input_tokens").and_then(|v| v.as_i64()).unwrap_or(0),
                        ar.get("source_device").and_then(|v| v.as_str()),
                        ar.get("updated_at").and_then(|v| v.as_str()),
                    ])?;
                }
            }

            let mut stmt_flog = tx.prepare_cached(
                "INSERT INTO focus_sessions_log(id, item_uid, started_at, ended_at, duration_sec, mode, completed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
            )?;
            for fl in &bundle.focus_sessions {
                stmt_flog.execute(params![fl.id, fl.item_uid, fl.started_at, fl.ended_at, fl.duration_sec, fl.mode])?;
            }

            let mut stmt_nf = tx.prepare_cached(
                "INSERT INTO note_folders(uid, list_uid, parent_uid, name, sort_order, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for nf in &bundle.note_folders {
                let so: i64 = nf.sort_order.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0);
                stmt_nf.execute(params![nf.uid, nf.list_uid, nf.parent_uid, nf.name, so, nf.created_at.as_deref().unwrap_or(""), nf.updated_at.as_deref().unwrap_or("")])?;
            }
        }

        tx.execute(
            "UPDATE focus_stats_baseline SET total_count = ?1, total_minutes = ?2 WHERE id = 1",
            params![bundle.focus_baseline.0, bundle.focus_baseline.1],
        )?;
        for (k, v) in &bundle.app_settings {
            if !is_local_only_setting_key(k.as_str()) {
                let final_val = if k == "app_prefs_v1" {
                    match serde_json::from_str::<AppPrefsDto>(v) {
                        Ok(mut incoming) => {
                            merge_incoming_app_prefs_preserving_secrets(&local_prefs_before, &mut incoming);
                            serde_json::to_string(&incoming).unwrap_or_else(|_| v.clone())
                        }
                        Err(_) => continue,
                    }
                } else {
                    v.clone()
                };
                tx.execute(
                    "INSERT INTO app_settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![k, final_val],
                )?;
            }
        }
        Self::rebuild_all_pending_reminders_tx(&tx)?;
        tx.execute("INSERT INTO items_fts(items_fts) VALUES('rebuild')", [])?;
        Self::deduplicate_inbox_conn(&tx)?;
        tx.commit()?;

        let checklist_items: usize = bundle.items.iter().map(|i| i.checklist.len()).sum();
        Ok(SyncSnapshotStats {
            lists: bundle.lists.len(),
            sections: bundle.sections.len(),
            tags: bundle.tags.len(),
            items: bundle.items.len(),
            checklist_items,
            habits: bundle.habits.len(),
            habit_checkins: bundle.habit_checkins.len(),
            focus_sessions: bundle.focus_sessions.len(),
            compressed_bytes: gz_bytes.len(),
            server_seq: 0,
        })
    }

    /// Canonical UTC ISO-8601 format ending in `Z` (`YYYY-MM-DDTHH:MM:SSZ`) so SQLite string
    /// comparisons match Kotlin `ReminderScheduler.UTC_ISO_FMT` reliably.
    fn fmt_utc_z(dt: DateTime<Utc>) -> String {
        dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    }

    /// Pure transactional reminder queue rebuild for a single item (task-level + uncompleted checklist items).
    /// Intentionally emits NO `op_log` entries — safe inside local mutations and remote sync replay.
    /// Preserves already-handled (`fired`/`dismissed`) occurrences within the 5-min window and active `snoozed_until` rows (BL-161).
    fn rebuild_pending_reminders_for_item_tx(tx: &Connection, item_uid: &str) -> Result<()> {
        let now_z = Self::fmt_utc_z(Utc::now());
        let mut active_snoozes: HashMap<(Option<String>, String), String> = HashMap::new();
        {
            let mut stmt = tx.prepare(
                "SELECT checklist_id, trigger_at, snoozed_until FROM reminder_queue
                 WHERE item_uid = ?1 AND status = 'pending' AND snoozed_until IS NOT NULL AND snoozed_until > ?2",
            )?;
            let rows = stmt.query_map(params![item_uid, &now_z], |r| {
                Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?;
            for row in rows {
                let (cid, trig, snz) = row?;
                active_snoozes.insert((cid, trig), snz);
            }
        }
        let mut handled: HashSet<(Option<String>, String)> = HashSet::new();
        {
            let mut stmt = tx.prepare(
                "SELECT checklist_id, trigger_at FROM reminder_queue
                 WHERE item_uid = ?1 AND (status = 'fired' OR (status = 'dismissed' AND trigger_at <= ?2))",
            )?;
            let rows = stmt.query_map(params![item_uid, &now_z], |r| {
                Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (cid, trig) = row?;
                handled.insert((cid, trig));
            }
        }
        tx.execute(
            "DELETE FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending'",
            [item_uid],
        )?;
        let item_row: Option<(String, Option<String>, Option<String>, bool, Option<String>, String)> = tx
            .query_row(
                "SELECT status, start_at, due_at, all_day, timezone, COALESCE(reminders_json, '[]') FROM items WHERE uid = ?1",
                [item_uid],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get::<_, i64>(3)? != 0,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;
        let Some((status, start_at_opt, due_at_opt, all_day, tz_opt, rem_json)) = item_row else {
            return Ok(());
        };
        if status != "open" {
            return Ok(());
        }
        let mut emitted_snoozes: HashSet<(Option<String>, String)> = HashSet::new();
        let cutoff = Utc::now() - Duration::minutes(5);
        // Anchor reminders to start_at when a valid start_at is present (duration blocks); otherwise fall back to due_at.
        let anchor_dt = start_at_opt
            .as_deref()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .or_else(|| {
                due_at_opt
                    .as_deref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            });
        if let Some(anchor) = anchor_dt {
            let tz = parse_tz(tz_opt.as_deref().or(Some("Europe/Moscow")));
            let rems: Vec<String> = serde_json::from_str(&rem_json).unwrap_or_default();
            for tr in rems {
                if let Some(fire_dt) = crate::recurrence::compute_reminder_fire_time(
                    &tr,
                    anchor.with_timezone(&Utc),
                    all_day,
                    tz,
                ) {
                    if fire_dt > cutoff {
                        let trig_z = Self::fmt_utc_z(fire_dt);
                        let key = (None, trig_z.clone());
                        if handled.contains(&key) {
                            continue;
                        }
                        let snz = active_snoozes.get(&key).map(String::as_str);
                        if snz.is_some() {
                            emitted_snoozes.insert(key);
                        }
                        tx.execute(
                            "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, snoozed_until, status) VALUES (?1, NULL, ?2, ?3, 'pending')",
                            params![item_uid, trig_z, snz],
                        )?;
                    }
                }
            }
        }
        let mut stmt = tx.prepare(
            "SELECT id, reminder_at FROM checklist_items WHERE item_uid = ?1 AND completed = 0 AND reminder_at IS NOT NULL",
        )?;
        let chk_rows: Vec<(String, String)> = stmt
            .query_map([item_uid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);
        for (cid, iso) in chk_rows {
            let trimmed = iso.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                let utc_dt = dt.with_timezone(&Utc);
                if utc_dt > cutoff {
                    let trig_z = Self::fmt_utc_z(utc_dt);
                    let key = (Some(cid.clone()), trig_z.clone());
                    if handled.contains(&key) {
                        continue;
                    }
                    let snz = active_snoozes.get(&key).map(String::as_str);
                    if snz.is_some() {
                        emitted_snoozes.insert(key);
                    }
                    tx.execute(
                        "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, snoozed_until, status) VALUES (?1, ?2, ?3, ?4, 'pending')",
                        params![item_uid, cid, trig_z, snz],
                    )?;
                }
            }
        }
        // Preserve any active snooze rows whose original trigger_at is older than the 5-min cutoff
        for ((cid, trig), snz) in &active_snoozes {
            let key = (cid.clone(), trig.clone());
            if !emitted_snoozes.contains(&key) && !handled.contains(&key) {
                tx.execute(
                    "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, snoozed_until, status) VALUES (?1, ?2, ?3, ?4, 'pending')",
                    params![item_uid, cid.as_deref(), trig, snz],
                )?;
            }
        }
        Ok(())
    }

    fn rebuild_all_pending_reminders_tx(tx: &Connection) -> Result<()> {
        // Delete pending rows ONLY for non-open items so active future snoozed_until rows
        // on open items survive per-item rebuild (BL-198 / BL-161).
        tx.execute(
            "DELETE FROM reminder_queue WHERE status = 'pending' AND item_uid NOT IN (SELECT uid FROM items WHERE status = 'open')",
            [],
        )?;
        let mut stmt = tx.prepare("SELECT uid FROM items WHERE status = 'open'")?;
        let open_uids: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);
        for uid in open_uids {
            Self::rebuild_pending_reminders_for_item_tx(tx, &uid)?;
        }
        Ok(())
    }

    pub fn append_op_tx(
        tx: &Connection,
        hlc: &HlcTimestamp,
        entity_type: &str,
        entity_uid: &str,
        op_kind: OpKind,
        payload_json: &serde_json::Value,
    ) -> Result<()> {
        let op_id = Uuid::now_v7().simple().to_string();
        let kind_str = match op_kind {
            OpKind::Upsert => "upsert",
            OpKind::Delete => "delete",
            OpKind::Patch => "patch",
        };
        let hlc_lex = hlc.to_lex_key();
        tx.execute(
            "INSERT INTO op_log(op_id, hlc_lex, hlc_wall_ms, hlc_counter, device_id, entity_type, entity_uid, op_kind, payload_json, synced)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0)",
            params![
                op_id,
                hlc_lex,
                hlc.wall_ms,
                hlc.counter,
                hlc.device_id,
                entity_type,
                entity_uid,
                kind_str,
                serde_json::to_string(payload_json)?,
            ],
        )?;
        if entity_type == "item" {
            for group in Self::item_field_groups_for_op(op_kind, payload_json) {
                Self::set_item_field_hlc_conn(tx, entity_uid, group, &hlc_lex)?;
            }
            if op_kind == OpKind::Upsert {
                tx.execute(
                    "INSERT INTO sync_entity_hlc(entity_type, entity_uid, hlc_lex)
                     VALUES (?1, ?2, ?3)
                     ON CONFLICT(entity_type, entity_uid) DO UPDATE SET
                        hlc_lex = excluded.hlc_lex
                     WHERE excluded.hlc_lex >= sync_entity_hlc.hlc_lex",
                    params![entity_type, entity_uid, hlc_lex],
                )?;
            }
        } else {
            tx.execute(
                "INSERT INTO sync_entity_hlc(entity_type, entity_uid, hlc_lex)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(entity_type, entity_uid) DO UPDATE SET
                    hlc_lex = excluded.hlc_lex
                 WHERE excluded.hlc_lex >= sync_entity_hlc.hlc_lex",
                params![entity_type, entity_uid, hlc_lex],
            )?;
        }
        Ok(())
    }

    /// Creates a consistent, standalone, WAL-free SQLite backup using `VACUUM INTO` and verifies `PRAGMA integrity_check` (BL-163).
    pub fn backup_to_file(&self, dest: impl AsRef<Path>) -> Result<()> {
        let dest = dest.as_ref();
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let tmp_name = format!(
            "{}.tmp.{}.db",
            dest.file_name().and_then(|s| s.to_str()).unwrap_or("backup"),
            Uuid::now_v7().simple()
        );
        let tmp_path = dest
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(tmp_name);
        if tmp_path.exists() {
            let _ = std::fs::remove_file(&tmp_path);
        }
        let tmp_str = tmp_path
            .to_str()
            .context("backup temp path is not valid UTF-8")?;
        if let Err(e) = self.conn.execute("VACUUM INTO ?1", [tmp_str]) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e).context("VACUUM INTO backup failed");
        }
        // Verify backup integrity before promoting
        let check_res: std::result::Result<String, _> = rusqlite::Connection::open_with_flags(
            &tmp_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .and_then(|c| c.query_row("PRAGMA integrity_check", [], |r| r.get(0)));
        match check_res {
            Ok(msg) if msg.eq_ignore_ascii_case("ok") => {}
            Ok(msg) => {
                let _ = std::fs::remove_file(&tmp_path);
                anyhow::bail!("SQLite backup integrity_check failed: {msg}");
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(e).context("failed to verify SQLite backup integrity");
            }
        }
        if dest.exists() {
            let bak = dest.with_extension(format!("bak.old.{}", Uuid::now_v7().simple()));
            if let Err(e) = std::fs::rename(dest, &bak) {
                let _ = std::fs::remove_file(&tmp_path);
                return Err(e).context("cannot move previous backup aside");
            }
            if let Err(e) = std::fs::rename(&tmp_path, dest) {
                let _ = std::fs::rename(&bak, dest);
                let _ = std::fs::remove_file(&tmp_path);
                return Err(e).context("failed to promote SQLite backup");
            }
            let _ = std::fs::remove_file(&bak);
        } else if let Err(e) = std::fs::rename(&tmp_path, dest) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e).context("failed to promote SQLite backup");
        }
        Ok(())
    }

    pub fn record_activity_conn(
        conn: &Connection,
        item_uid: &str,
        action: &str,
        detail: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO item_activity(item_uid, action, detail, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![item_uid, action, detail, now],
        )?;
        Ok(())
    }

    pub fn list_item_activity(&self, item_uid: &str, limit: i64) -> Result<Vec<ItemActivityDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, item_uid, action, detail, created_at
             FROM item_activity WHERE item_uid = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![item_uid, limit], |r| {
                Ok(ItemActivityDto {
                    id: r.get(0)?,
                    item_uid: r.get(1)?,
                    action: r.get(2)?,
                    detail: r.get(3)?,
                    created_at: r.get(4)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn set_checklist_reminder(
        &mut self,
        item_uid: &str,
        checklist_id: &str,
        reminder_at: Option<&str>,
    ) -> Result<Option<ItemDetailDto>> {
        let clean = reminder_at.map(str::trim).filter(|s| !s.is_empty());
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE checklist_items SET reminder_at = ?3 WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, checklist_id, clean],
        )?;
        tx.execute(
            "DELETE FROM reminder_queue WHERE item_uid = ?1 AND checklist_id = ?2 AND status = 'pending'",
            params![item_uid, checklist_id],
        )?;
        if let Some(iso) = clean {
            if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
                let utc_dt = dt.with_timezone(&Utc);
                if utc_dt > Utc::now() - Duration::minutes(5) {
                    tx.execute(
                        "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, status) VALUES (?1, ?2, ?3, 'pending')",
                        params![item_uid, checklist_id, Self::fmt_utc_z(utc_dt)],
                    )?;
                }
            }
        }
        Self::record_activity_conn(&tx, item_uid, "checklist_reminder", clean)?;
        if let Ok((title, completed, sort_order, completed_at)) = tx.query_row(
            "SELECT title, completed, sort_order, completed_at FROM checklist_items WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, checklist_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, i64>(2)?, r.get::<_, Option<String>>(3)?)),
        ) {
            Self::append_op_tx(
                &tx,
                &hlc,
                "checklist_item",
                checklist_id,
                OpKind::Upsert,
                &serde_json::json!({
                    "id": checklist_id,
                    "item_uid": item_uid,
                    "title": title,
                    "completed": completed,
                    "sort_order": sort_order,
                    "completed_at": completed_at,
                    "reminder_at": clean,
                }),
            )?;
        }
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(item_uid)
    }

    pub fn list_task_templates(&self) -> Result<Vec<TaskTemplateDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, content, priority, tags_json, checklist_json, created_at, updated_at
             FROM task_templates ORDER BY updated_at DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let tags_raw: String = r.get(4)?;
                let chk_raw: String = r.get(5)?;
                Ok(TaskTemplateDto {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    content: r.get(2)?,
                    priority: r.get(3)?,
                    tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                    checklist: serde_json::from_str(&chk_raw).unwrap_or_default(),
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn save_task_template(
        &mut self,
        id: Option<&str>,
        title: &str,
        content: Option<&str>,
        priority: &str,
        tags: Vec<String>,
        checklist: Vec<String>,
    ) -> Result<TaskTemplateDto> {
        let tid = id
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| Uuid::now_v7().simple().to_string());
        let now = Utc::now().to_rfc3339();
        let existing_created: Option<String> = self
            .conn
            .query_row("SELECT created_at FROM task_templates WHERE id = ?1", [&tid], |r| r.get(0))
            .optional()?;
        let created_at = existing_created.unwrap_or_else(|| now.clone());
        let tags_json = serde_json::to_string(&tags)?;
        let chk_json = serde_json::to_string(&checklist)?;
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO task_templates(id, title, content, priority, tags_json, checklist_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title, content = excluded.content, priority = excluded.priority,
               tags_json = excluded.tags_json, checklist_json = excluded.checklist_json, updated_at = excluded.updated_at",
            params![tid, title.trim(), content, priority, tags_json, chk_json, created_at, now],
        )?;
        let dto = TaskTemplateDto {
            id: tid.clone(),
            title: title.trim().to_string(),
            content: content.map(|s| s.to_string()),
            priority: priority.to_string(),
            tags,
            checklist,
            created_at,
            updated_at: now,
        };
        Self::append_op_tx(
            &tx,
            &hlc,
            "task_template",
            &tid,
            OpKind::Upsert,
            &serde_json::to_value(&dto)?,
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(dto)
    }

    pub fn create_template_from_item(
        &mut self,
        item_uid: &str,
        template_title: Option<&str>,
    ) -> Result<Option<TaskTemplateDto>> {
        let Some(det) = self.get_item_detail(item_uid)? else {
            return Ok(None);
        };
        let title = template_title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&det.title);
        let checklist: Vec<String> = det.checklist.into_iter().map(|c| c.title).collect();
        let tpl = self.save_task_template(
            None,
            title,
            det.content.as_deref().or(det.desc.as_deref()),
            &det.priority,
            det.tags,
            checklist,
        )?;
        Ok(Some(tpl))
    }

    pub fn delete_task_template(&mut self, id: &str) -> Result<bool> {
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let changed = tx.execute("DELETE FROM task_templates WHERE id = ?1", [id])?;
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                "task_template",
                id,
                OpKind::Delete,
                &serde_json::json!({ "id": id }),
            )?;
        }
        tx.commit()?;
        if changed > 0 {
            self.persist_hlc()?;
        }
        Ok(changed > 0)
    }

    pub fn instantiate_template(
        &mut self,
        template_id: &str,
        list_uid: Option<&str>,
    ) -> Result<Option<ItemDetailDto>> {
        let tpl_opt: Option<TaskTemplateDto> = self
            .conn
            .query_row(
                "SELECT id, title, content, priority, tags_json, checklist_json, created_at, updated_at
                 FROM task_templates WHERE id = ?1",
                [template_id],
                |r| {
                    let tags_raw: String = r.get(4)?;
                    let chk_raw: String = r.get(5)?;
                    Ok(TaskTemplateDto {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        content: r.get(2)?,
                        priority: r.get(3)?,
                        tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                        checklist: serde_json::from_str(&chk_raw).unwrap_or_default(),
                        created_at: r.get(6)?,
                        updated_at: r.get(7)?,
                    })
                },
            )
            .optional()?;
        let Some(tpl) = tpl_opt else {
            return Ok(None);
        };
        let target_list = match list_uid.filter(|s| !s.trim().is_empty()) {
            Some(l) => l.to_string(),
            None => self.default_inbox_uid()?,
        };
        let created = self.upsert_item(UpsertItemInput {
            uid: None,
            kind: Some("task".into()),
            title: tpl.title,
            desc: None,
            content: tpl.content,
            list_uid: target_list,
            section_uid: None,
            parent_uid: None,
            priority: Some(tpl.priority),
            pinned: Some(false),
            tags: tpl.tags,
            start_at: None,
            due_at: None,
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })?;
        for c_title in &tpl.checklist {
            let _ = self.add_checklist_item(&created.uid, c_title)?;
        }
        self.get_item_detail(&created.uid)
    }

    pub fn list_custom_filters(&self) -> Result<Vec<CustomFilterDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, color, list_uids_json, tags_json, priorities_json, date_scope, only_with_attachments, kind
             FROM custom_filters ORDER BY name ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(CustomFilterDto {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                    list_uids: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(),
                    tags: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                    priorities: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(),
                    date_scope: r.get(6)?,
                    only_with_attachments: r.get::<_, i64>(7)? != 0,
                    kind: r.get(8)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn save_custom_filter(&mut self, mut f: CustomFilterDto) -> Result<CustomFilterDto> {
        if f.id.trim().is_empty() {
            f.id = format!("flt_{}", Uuid::now_v7().simple());
        }
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        tx.execute(
            "INSERT INTO custom_filters(id, name, color, list_uids_json, tags_json, priorities_json, date_scope, only_with_attachments, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name, color = excluded.color, list_uids_json = excluded.list_uids_json,
               tags_json = excluded.tags_json, priorities_json = excluded.priorities_json,
               date_scope = excluded.date_scope, only_with_attachments = excluded.only_with_attachments,
               kind = excluded.kind",
            params![
                f.id,
                f.name.trim(),
                f.color,
                serde_json::to_string(&f.list_uids)?,
                serde_json::to_string(&f.tags)?,
                serde_json::to_string(&f.priorities)?,
                f.date_scope,
                if f.only_with_attachments { 1 } else { 0 },
                f.kind,
            ],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "custom_filter",
            &f.id,
            OpKind::Upsert,
            &serde_json::to_value(&f)?,
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(f)
    }

    pub fn delete_custom_filter(&mut self, id: &str) -> Result<bool> {
        let hlc = self.next_hlc();
        let tx = self.conn.savepoint()?;
        let changed = tx.execute("DELETE FROM custom_filters WHERE id = ?1", [id])?;
        if changed > 0 {
            Self::append_op_tx(
                &tx,
                &hlc,
                "custom_filter",
                id,
                OpKind::Delete,
                &serde_json::json!({ "id": id }),
            )?;
        }
        tx.commit()?;
        if changed > 0 {
            self.persist_hlc()?;
        }
        Ok(changed > 0)
    }

    pub fn query_custom_filter(
        &self,
        filter_id: &str,
        limit: i64,
        offset: i64,
        tz_name: Option<&str>,
    ) -> Result<Vec<ItemSummaryDto>> {
        let Some(flt) = self
            .list_custom_filters()?
            .into_iter()
            .find(|f| f.id == filter_id)
        else {
            return Ok(Vec::new());
        };
        let tz = parse_tz(tz_name.or(Some("Europe/Moscow")));
        let local_today = Utc::now().with_timezone(&tz).date_naive();
        let now_ms = Utc::now().timestamp_millis();
        let today_start_ms =
            from_civil_in_tz(local_today, NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz)
                .timestamp_millis();
        let tomorrow_start_ms =
            from_civil_in_tz(local_today + Duration::days(1), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz)
                .timestamp_millis();
        let day8_start_ms =
            from_civil_in_tz(local_today + Duration::days(8), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz)
                .timestamp_millis();

        let sql = format!(
            "{ITEM_SUMMARY_SELECT} WHERE i.status = 'open'
             ORDER BY i.pinned DESC, i.priority DESC, COALESCE(i.due_epoch_ms, 9223372036854775807) ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let candidates = stmt
            .query_map([], map_item_summary_row)?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let flt_tags_lc: Vec<String> = flt.tags.iter().map(|t| t.to_lowercase()).collect();
        let filtered: Vec<ItemSummaryDto> = candidates
            .into_iter()
            .filter(|it| {
                if !flt.list_uids.is_empty() && !flt.list_uids.iter().any(|l| l == &it.list_uid) {
                    return false;
                }
                if !flt.priorities.is_empty() && !flt.priorities.iter().any(|p| p == &it.priority) {
                    return false;
                }
                if !flt_tags_lc.is_empty()
                    && !it
                        .tags
                        .iter()
                        .any(|t| flt_tags_lc.contains(&t.to_lowercase()))
                {
                    return false;
                }
                if flt.only_with_attachments && it.attachment_count == 0 {
                    return false;
                }
                if flt.kind != "all" && it.kind != flt.kind {
                    return false;
                }
                let due_ms = it.due_at.as_deref().and_then(parse_rfc3339_ms);
                match flt.date_scope.as_str() {
                    "today" => matches!(due_ms, Some(ms) if ms < tomorrow_start_ms),
                    "overdue" => matches!(due_ms, Some(ms) if ms < today_start_ms.min(now_ms)),
                    "next7" => matches!(due_ms, Some(ms) if ms < day8_start_ms),
                    "nodate" => due_ms.is_none(),
                    _ => true,
                }
            })
            .skip(offset.max(0) as usize)
            .take(limit.max(1) as usize)
            .collect();
        Ok(filtered)
    }

    pub fn search_advanced(&self, q: &AdvancedSearchQuery) -> Result<SearchResponseDto> {
        let t0 = Instant::now();
        let has_filters = q.list_uid.is_some()
            || q.tag.is_some()
            || q.priority.is_some()
            || q.has_attachments
            || q.date_scope.is_some();

        let tokens: Vec<String> = q
            .query
            .split_whitespace()
            .filter_map(|w| {
                let clean: String = w
                    .chars()
                    .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                    .collect();
                if clean.is_empty() {
                    None
                } else {
                    Some(format!("\"{clean}\"*"))
                }
            })
            .collect();

        if tokens.is_empty() && !has_filters {
            return Ok(SearchResponseDto {
                items: Vec::new(),
                elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            });
        }

        let mut clauses: Vec<String> = Vec::new();
        if q.include_completed {
            clauses.push("i.status != 'trashed'".into());
        } else {
            clauses.push("i.status = 'open'".into());
        }
        if let Some(ref lu) = q.list_uid {
            let esc = lu.replace('\'', "''");
            clauses.push(format!("i.list_uid = '{esc}'"));
        }
        if let Some(ref prio) = q.priority {
            clauses.push(format!("i.priority = {}", priority_to_int(prio)));
        }
        if let Some(ref tg) = q.tag {
            let esc = tg.to_lowercase().replace('\'', "''");
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM item_tags it WHERE it.item_uid = i.uid AND it.tag_uid = '{esc}')"
            ));
        }
        if q.has_attachments {
            clauses.push("EXISTS (SELECT 1 FROM attachments a WHERE a.item_uid = i.uid)".into());
        }
        if let Some(ref ds) = q.date_scope {
            let tz = parse_tz(Some("Europe/Moscow"));
            let local_today = Utc::now().with_timezone(&tz).date_naive();
            let tomorrow_ms =
                from_civil_in_tz(local_today + Duration::days(1), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz)
                    .timestamp_millis();
            let day8_ms =
                from_civil_in_tz(local_today + Duration::days(8), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz)
                    .timestamp_millis();
            match ds.as_str() {
                "today" => clauses.push(format!("i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < {tomorrow_ms}")),
                "next7" => clauses.push(format!("i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < {day8_ms}")),
                "nodate" => clauses.push("i.due_at IS NULL".into()),
                _ => {}
            }
        }
        let where_extra = clauses.join(" AND ");

        let items = if !tokens.is_empty() {
            let match_expr = tokens.join(" AND ");
            let sql = format!(
                "SELECT i.uid, i.title,
                        snippet(items_fts, -1, '[', ']', '…', 12) AS snip,
                        i.status, i.kind, i.list_uid,
                        COALESCE(i.list_name, (SELECT name FROM lists l WHERE l.uid = i.list_uid)),
                        i.due_at, i.priority, i.pinned, i.tags_json, i.parent_uid, i.all_day,
                        i.completed_at, i.created_at,
                        (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid) AS chk_total,
                        (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid AND c.completed = 1) AS chk_done,
                        (SELECT COUNT(*) FROM items sub WHERE sub.parent_uid = i.uid AND sub.status != 'trashed') AS sub_total,
                        (SELECT COUNT(*) FROM items sub WHERE sub.parent_uid = i.uid AND sub.status = 'completed') AS sub_done,
                        (SELECT COUNT(*) FROM attachments a WHERE a.item_uid = i.uid) AS att_cnt
                 FROM items_fts
                 JOIN items i ON i.rowid = items_fts.rowid
                 WHERE items_fts MATCH ?1 AND {where_extra}
                 ORDER BY bm25(items_fts, 0.0, 10.0, 4.0, 2.0, 6.0) ASC
                 LIMIT ?2"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let mapped = stmt
                .query_map(params![match_expr, q.limit.clamp(1, 200) as i64], |r| {
                    let snip: String = r.get::<_, Option<String>>(2)?.unwrap_or_default();
                    let prio_i: i32 = r.get(8)?;
                    let tags_raw: String = r.get(10)?;
                    Ok(SearchResultItem {
                        uid: r.get(0)?,
                        title: r.get(1)?,
                        snippet: snip,
                        status: r.get(3)?,
                        kind: r.get(4)?,
                        list_uid: r.get(5)?,
                        list_name: r.get(6)?,
                        due_at: r.get(7)?,
                        priority: int_to_priority(prio_i).to_string(),
                        pinned: r.get::<_, i64>(9).unwrap_or(0) != 0,
                        tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                        parent_uid: r.get(11)?,
                        all_day: r.get::<_, i64>(12).unwrap_or(0) != 0,
                        completed_at: r.get(13)?,
                        created_at: r.get(14)?,
                        checklist_total: r.get(15).unwrap_or(0),
                        checklist_done: r.get(16).unwrap_or(0),
                        subtask_total: r.get(17).unwrap_or(0),
                        subtask_done: r.get(18).unwrap_or(0),
                        attachment_count: r.get(19).unwrap_or(0),
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            mapped
        } else {
            let sql = format!(
                "SELECT i.uid, i.title, COALESCE(i.desc_text, ''),
                        i.status, i.kind, i.list_uid,
                        COALESCE(i.list_name, (SELECT name FROM lists l WHERE l.uid = i.list_uid)),
                        i.due_at, i.priority, i.pinned, i.tags_json, i.parent_uid, i.all_day,
                        i.completed_at, i.created_at,
                        (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid) AS chk_total,
                        (SELECT COUNT(*) FROM checklist_items c WHERE c.item_uid = i.uid AND c.completed = 1) AS chk_done,
                        (SELECT COUNT(*) FROM items sub WHERE sub.parent_uid = i.uid AND sub.status != 'trashed') AS sub_total,
                        (SELECT COUNT(*) FROM items sub WHERE sub.parent_uid = i.uid AND sub.status = 'completed') AS sub_done,
                        (SELECT COUNT(*) FROM attachments a WHERE a.item_uid = i.uid) AS att_cnt
                 FROM items i
                 WHERE {where_extra}
                 ORDER BY i.pinned DESC, i.updated_at DESC
                 LIMIT ?1"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let mapped = stmt
                .query_map([q.limit.clamp(1, 200) as i64], |r| {
                    let prio_i: i32 = r.get(8)?;
                    let tags_raw: String = r.get(10)?;
                    Ok(SearchResultItem {
                        uid: r.get(0)?,
                        title: r.get(1)?,
                        snippet: r.get(2)?,
                        status: r.get(3)?,
                        kind: r.get(4)?,
                        list_uid: r.get(5)?,
                        list_name: r.get(6)?,
                        due_at: r.get(7)?,
                        priority: int_to_priority(prio_i).to_string(),
                        pinned: r.get::<_, i64>(9).unwrap_or(0) != 0,
                        tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                        parent_uid: r.get(11)?,
                        all_day: r.get::<_, i64>(12).unwrap_or(0) != 0,
                        completed_at: r.get(13)?,
                        created_at: r.get(14)?,
                        checklist_total: r.get(15).unwrap_or(0),
                        checklist_done: r.get(16).unwrap_or(0),
                        subtask_total: r.get(17).unwrap_or(0),
                        subtask_done: r.get(18).unwrap_or(0),
                        attachment_count: r.get(19).unwrap_or(0),
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            mapped
        };

        Ok(SearchResponseDto {
            items,
            elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        })
    }

    pub fn get_attachment_file_info(
        &self,
        item_uid: &str,
        att_id: &str,
    ) -> Result<Option<AttachmentRef>> {
        self.conn
            .query_row(
                "SELECT id, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available
                 FROM attachments WHERE item_uid = ?1 AND id = ?2",
                params![item_uid, att_id],
                |r| {
                    Ok(AttachmentRef {
                        id: r.get(0)?,
                        ref_id: r.get(1)?,
                        file_name: r.get(2)?,
                        file_type: r.get(3)?,
                        size_bytes: r.get(4)?,
                        sha256: r.get(5)?,
                        vault_rel_path: r.get(6)?,
                        available: r.get::<_, i64>(7)? != 0,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn mark_attachment_available(
        &self,
        item_uid: &str,
        att_id: &str,
        vault_rel_path: &str,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE attachments SET vault_rel_path = ?3, available = 1 WHERE item_uid = ?1 AND id = ?2",
            params![item_uid, att_id, vault_rel_path],
        )?;
        Ok(())
    }

    pub fn list_integrations(&self) -> Result<Vec<IntegrationConnectionDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, provider, account_label, mode, ics_url, client_id, client_secret,
                    access_token, sync_list_uid, default_tags_json, gmail_label, enabled,
                    last_sync_at, last_error
             FROM integration_connections ORDER BY provider ASC, account_label ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let sec: Option<String> = r.get(6)?;
                let tok: Option<String> = r.get(7)?;
                let tags_raw: String = r.get(9)?;
                Ok(IntegrationConnectionDto {
                    id: r.get(0)?,
                    provider: r.get(1)?,
                    account_label: r.get(2)?,
                    mode: r.get(3)?,
                    ics_url: r.get(4)?,
                    client_id: r.get(5)?,
                    has_secret: sec.as_deref().map(|s| !s.is_empty()).unwrap_or(false),
                    has_tokens: tok.as_deref().map(|s| !s.is_empty()).unwrap_or(false),
                    sync_list_uid: r.get(8)?,
                    default_tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                    gmail_label: r.get(10)?,
                    enabled: r.get::<_, i64>(11)? != 0,
                    last_sync_at: r.get(12)?,
                    last_error: r.get(13)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_integration_secret(&self, id: &str) -> Result<Option<IntegrationSecretRow>> {
        self.conn
            .query_row(
                "SELECT id, provider, account_label, mode, ics_url, client_id, client_secret,
                        access_token, refresh_token, expires_at_epoch, sync_list_uid,
                        default_tags_json, gmail_label, enabled
                 FROM integration_connections WHERE id = ?1",
                [id],
                |r| {
                    let tags_raw: String = r.get(11)?;
                    Ok(IntegrationSecretRow {
                        id: r.get(0)?,
                        provider: r.get(1)?,
                        account_label: r.get(2)?,
                        mode: r.get(3)?,
                        ics_url: r.get(4)?,
                        client_id: r.get(5)?,
                        client_secret: r.get(6)?,
                        access_token: r.get(7)?,
                        refresh_token: r.get(8)?,
                        expires_at_epoch: r.get(9)?,
                        sync_list_uid: r.get(10)?,
                        default_tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                        gmail_label: r.get(12)?,
                        enabled: r.get::<_, i64>(13)? != 0,
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn save_integration_connection(
        &self,
        inp: SaveIntegrationInput,
    ) -> Result<IntegrationConnectionDto> {
        let id = inp
            .id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("int_{}", Uuid::now_v7().simple()));
        let tags_json = serde_json::to_string(&inp.default_tags)?;
        let existing_secret: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT client_secret FROM integration_connections WHERE id = ?1",
                [&id],
                |r| r.get(0),
            )
            .optional()?;
        let final_secret = match inp.client_secret.filter(|s| !s.trim().is_empty()) {
            Some(s) => Some(s),
            None => existing_secret.flatten(),
        };
        self.conn.execute(
            "INSERT INTO integration_connections(
                id, provider, account_label, mode, ics_url, client_id, client_secret,
                sync_list_uid, default_tags_json, gmail_label, enabled
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                provider = excluded.provider,
                account_label = excluded.account_label,
                mode = excluded.mode,
                ics_url = excluded.ics_url,
                client_id = excluded.client_id,
                client_secret = excluded.client_secret,
                sync_list_uid = excluded.sync_list_uid,
                default_tags_json = excluded.default_tags_json,
                gmail_label = excluded.gmail_label,
                enabled = excluded.enabled",
            params![
                id,
                inp.provider,
                inp.account_label.trim(),
                inp.mode,
                inp.ics_url,
                inp.client_id,
                final_secret,
                inp.sync_list_uid,
                tags_json,
                inp.gmail_label,
                if inp.enabled { 1 } else { 0 }
            ],
        )?;
        self.list_integrations()?
            .into_iter()
            .find(|x| x.id == id)
            .context("integration disappeared after save")
    }

    pub fn delete_integration_connection(&self, id: &str) -> Result<bool> {
        self.conn.execute(
            "DELETE FROM external_calendar_events WHERE connection_id = ?1",
            [id],
        )?;
        let changed = self
            .conn
            .execute("DELETE FROM integration_connections WHERE id = ?1", [id])?;
        Ok(changed > 0)
    }

    pub fn save_integration_tokens(
        &self,
        id: &str,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_at_epoch: Option<i64>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE integration_connections
             SET access_token = ?2,
                 refresh_token = COALESCE(?3, refresh_token),
                 expires_at_epoch = ?4,
                 last_error = NULL
             WHERE id = ?1",
            params![id, access_token, refresh_token, expires_at_epoch],
        )?;
        Ok(())
    }

    pub fn save_integration_sync_status(&self, id: &str, err: Option<&str>) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        if let Some(e) = err {
            self.conn.execute(
                "UPDATE integration_connections SET last_error = ?2 WHERE id = ?1",
                params![id, e],
            )?;
        } else {
            self.conn.execute(
                "UPDATE integration_connections SET last_sync_at = ?2, last_error = NULL WHERE id = ?1",
                params![id, now],
            )?;
        }
        Ok(())
    }

    pub fn replace_external_events(
        &mut self,
        connection_id: &str,
        events: &[ExternalCalendarEventDto],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM external_calendar_events WHERE connection_id = ?1",
            [connection_id],
        )?;
        let mut stmt = tx.prepare_cached(
            "INSERT INTO external_calendar_events(id, connection_id, provider, external_uid, title, start_at, end_at, all_day, location, color)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for ev in events {
            stmt.execute(params![
                ev.id,
                ev.connection_id,
                ev.provider,
                ev.external_uid,
                ev.title,
                ev.start_at,
                ev.end_at,
                if ev.all_day { 1 } else { 0 },
                ev.location,
                ev.color
            ])?;
        }
        drop(stmt);
        tx.commit()?;
        Ok(())
    }

    pub fn list_external_calendar_events(
        &self,
        start_epoch_ms: Option<i64>,
        end_epoch_ms: Option<i64>,
    ) -> Result<Vec<ExternalCalendarEventDto>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.id, e.connection_id, e.provider, e.external_uid, e.title, e.start_at, e.end_at, e.all_day, e.location, e.color
             FROM external_calendar_events e
             JOIN integration_connections c ON c.id = e.connection_id
             WHERE c.enabled = 1
             ORDER BY e.start_at ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ExternalCalendarEventDto {
                    id: r.get(0)?,
                    connection_id: r.get(1)?,
                    provider: r.get(2)?,
                    external_uid: r.get(3)?,
                    title: r.get(4)?,
                    start_at: r.get(5)?,
                    end_at: r.get(6)?,
                    all_day: r.get::<_, i64>(7)? != 0,
                    location: r.get(8)?,
                    color: r.get(9)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok(rows
            .into_iter()
            .filter(|ev| {
                let Some(ms) = parse_rfc3339_ms(&ev.start_at) else {
                    return true;
                };
                if let Some(s) = start_epoch_ms {
                    if ms < s {
                        return false;
                    }
                }
                if let Some(e) = end_epoch_ms {
                    if ms >= e {
                        return false;
                    }
                }
                true
            })
            .collect())
    }

    pub fn upsert_imported_task_by_source(
        &mut self,
        source: &str,
        source_id: &str,
        mut input: UpsertItemInput,
    ) -> Result<(ItemDetailDto, bool)> {
        let existing_uid: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM items WHERE source = ?1 AND source_id = ?2 LIMIT 1",
                params![source, source_id],
                |r| r.get(0),
            )
            .optional()?;
        let created = existing_uid.is_none();
        if let Some(uid) = existing_uid {
            if let Ok(Some(existing)) = self.get_item_detail(&uid) {
                // Preserve TickLite-owned fields when syncing updates for an already linked task.
                input.uid = Some(uid);
                if input.kind.is_none() || input.kind.as_deref() == Some("task") {
                    input.kind = Some(existing.kind);
                }
                if input.priority.is_none() || input.priority.as_deref() == Some("none") {
                    input.priority = Some(existing.priority);
                }
                if input.pinned.is_none() || input.pinned == Some(false) {
                    input.pinned = Some(existing.pinned);
                }
                if input.repeat_rrule.is_none() {
                    input.repeat_rrule = existing.repeat_rrule;
                }
                if input.reminders.is_none() {
                    input.reminders = Some(existing.reminders);
                }
                if input.section_uid.is_none() {
                    input.section_uid = existing.section_uid;
                }
                if input.parent_uid.is_none() {
                    input.parent_uid = existing.parent_uid;
                }
                if !existing.tags.is_empty() {
                    let mut merged_tags = existing.tags;
                    for t in input.tags {
                        if !merged_tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                            merged_tags.push(t);
                        }
                    }
                    input.tags = merged_tags;
                }
                if !existing.list_uid.is_empty() {
                    input.list_uid = existing.list_uid;
                }
            } else {
                input.uid = Some(uid);
            }
        }
        let det = self.upsert_item(input)?;
        self.conn.execute(
            "UPDATE items SET source = ?2, source_id = ?3 WHERE uid = ?1",
            params![det.uid, source, source_id],
        )?;
        Ok((det, created))
    }

    pub fn list_open_dated_items_in_list(
        &self,
        list_uid: &str,
    ) -> Result<Vec<(String, String, Option<String>, Option<String>, Option<String>, bool, Option<String>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT uid, title, content, start_at, due_at, all_day, source_id
             FROM items
             WHERE status = 'open' AND list_uid = ?1 AND due_at IS NOT NULL",
        )?;
        let rows = stmt
            .query_map([list_uid], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get::<_, i64>(5)? != 0,
                    r.get(6)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn link_item_source(&self, uid: &str, source: &str, source_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE items SET source = ?2, source_id = ?3 WHERE uid = ?1",
            params![uid, source, source_id],
        )?;
        Ok(())
    }

    /// Exports portable TickLite settings into a versioned JSON envelope (`BL-017`).
    /// Secrets (`telegram_prefs.bot_token`, `sync_config.token`, `mcp.bearer_token`) are stripped
    /// by default unless `include_secrets = true`.
    pub fn export_settings_bundle(&self, include_secrets: bool) -> Result<SettingsBundleDto> {
        let mut sections = std::collections::BTreeMap::new();

        let mut app_prefs = self.get_app_prefs()?;
        if !include_secrets {
            app_prefs.mcp.bearer_token.clear();
            app_prefs.ai.api_key.clear();
        }
        sections.insert("app_prefs".to_string(), serde_json::to_value(&app_prefs)?);

        // View prefs across all view keys (`view_prefs:*`)
        let mut view_prefs_map = serde_json::Map::new();
        {
            let mut s = self.conn.prepare(
                "SELECT key, value FROM app_settings WHERE key LIKE 'view_prefs:%'",
            )?;
            let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for r in rows {
                let (k, v) = r?;
                let short_k = k.trim_start_matches("view_prefs:").to_string();
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&v) {
                    view_prefs_map.insert(short_k, val);
                }
            }
        }
        sections.insert("view_prefs".to_string(), serde_json::Value::Object(view_prefs_map));
        sections.insert("date_presets".to_string(), serde_json::to_value(self.get_date_presets()?)?);
        sections.insert("custom_filters".to_string(), serde_json::to_value(self.list_custom_filters()?)?);
        sections.insert("task_templates".to_string(), serde_json::to_value(self.list_task_templates()?)?);
        sections.insert("focus_config".to_string(), serde_json::to_value(self.load_focus_config()?)?);
        sections.insert("window_groups".to_string(), serde_json::to_value(self.list_window_groups()?)?);

        let mut tg = self.get_telegram_prefs()?;
        if !include_secrets {
            tg.bot_token.clear();
        }
        sections.insert("telegram_prefs".to_string(), serde_json::to_value(&tg)?);

        let endpoint_url = self.get_setting("sync_endpoint")?.unwrap_or_default();
        let sync_tok = if include_secrets {
            self.get_setting("sync_token")?.unwrap_or_default()
        } else {
            String::new()
        };
        sections.insert(
            "sync_config".to_string(),
            serde_json::json!({
                "endpoint_url": endpoint_url,
                "token": sync_tok,
            }),
        );

        Ok(SettingsBundleDto {
            format: "ticklite-settings".into(),
            schema_version: 1,
            app_version: env!("CARGO_PKG_VERSION").into(),
            exported_at: Utc::now().to_rfc3339(),
            includes_secrets: include_secrets,
            sections,
        })
    }

    pub fn preview_settings_bundle(&self, raw_json: &str) -> Result<SettingsImportReportDto> {
        self.process_settings_bundle(raw_json, false, false)
    }

    pub fn import_settings_bundle(
        &mut self,
        raw_json: &str,
        apply_secrets: bool,
    ) -> Result<SettingsImportReportDto> {
        self.process_settings_bundle_mut(raw_json, apply_secrets)
    }

    fn parse_bundle_sections(
        raw_json: &str,
    ) -> Result<(u32, Option<String>, serde_json::Map<String, serde_json::Value>)> {
        let root: serde_json::Value =
            serde_json::from_str(raw_json).context("Файл настроек не является корректным JSON")?;
        let obj = root
            .as_object()
            .context("Ожидался JSON-объект файла настроек")?;
        let schema_version = obj
            .get("schema_version")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;
        let app_version = obj
            .get("app_version")
            .and_then(|v| v.as_str())
            .map(String::from);
        let sections = if let Some(sec) = obj.get("sections").and_then(|v| v.as_object()) {
            sec.clone()
        } else {
            // Backward/flat-compatibility: accept root object directly if `sections` absent
            obj.clone()
        };
        Ok((schema_version, app_version, sections))
    }

    fn collect_unknown_keys(
        prefix: &str,
        incoming: &serde_json::Value,
        default_val: &serde_json::Value,
        out: &mut Vec<String>,
    ) {
        if let (Some(in_obj), Some(def_obj)) = (incoming.as_object(), default_val.as_object()) {
            for (k, v) in in_obj {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                if let Some(def_child) = def_obj.get(k) {
                    if v.is_object() && def_child.is_object() && k != "smart_list_visibility" && k != "event_templates" {
                        Self::collect_unknown_keys(&path, v, def_child, out);
                    }
                } else {
                    out.push(path);
                }
            }
        }
    }

    fn merge_json_over(base: &mut serde_json::Value, patch: &serde_json::Value) {
        match (base, patch) {
            (serde_json::Value::Object(b), serde_json::Value::Object(p)) => {
                for (k, v) in p {
                    if let Some(existing) = b.get_mut(k) {
                        Self::merge_json_over(existing, v);
                    } else {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
            (b, p) => {
                if !p.is_null() {
                    *b = p.clone();
                }
            }
        }
    }

    fn process_settings_bundle(
        &self,
        raw_json: &str,
        apply_secrets: bool,
        _dry: bool,
    ) -> Result<SettingsImportReportDto> {
        let (schema_version, app_version, sections) = Self::parse_bundle_sections(raw_json)?;
        let mut report = SettingsImportReportDto {
            schema_version,
            app_version,
            secrets_applied: apply_secrets,
            ..Default::default()
        };

        for (sec_name, sec_val) in &sections {
            match sec_name.as_str() {
                "app_prefs" => {
                    report.applied_sections.push(sec_name.clone());
                    let def_json = serde_json::to_value(AppPrefsDto::default())?;
                    Self::collect_unknown_keys("app_prefs", sec_val, &def_json, &mut report.ignored_keys);
                    if sec_val
                        .get("mcp")
                        .and_then(|m| m.get("bearer_token"))
                        .and_then(|v| v.as_str())
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                        || sec_val
                            .get("ai")
                            .and_then(|a| a.get("api_key"))
                            .and_then(|v| v.as_str())
                            .map(|s| !s.trim().is_empty())
                            .unwrap_or(false)
                    {
                        report.secrets_detected = true;
                    }
                }
                "view_prefs" => {
                    report.applied_sections.push(sec_name.clone());
                    let cnt = sec_val.as_object().map(|m| m.len()).unwrap_or(0);
                    report.counts.insert("view_prefs".into(), cnt);
                }
                "date_presets" => {
                    report.applied_sections.push(sec_name.clone());
                    let cnt = sec_val.as_array().map(|a| a.len()).unwrap_or(0);
                    report.counts.insert("date_presets".into(), cnt);
                }
                "custom_filters" => {
                    report.applied_sections.push(sec_name.clone());
                    let cnt = sec_val.as_array().map(|a| a.len()).unwrap_or(0);
                    report.counts.insert("custom_filters".into(), cnt);
                }
                "task_templates" => {
                    report.applied_sections.push(sec_name.clone());
                    let cnt = sec_val.as_array().map(|a| a.len()).unwrap_or(0);
                    report.counts.insert("task_templates".into(), cnt);
                }
                "focus_config" => {
                    report.applied_sections.push(sec_name.clone());
                    let def_json = serde_json::to_value(FocusConfig::default())?;
                    Self::collect_unknown_keys("focus_config", sec_val, &def_json, &mut report.ignored_keys);
                }
                "window_groups" => {
                    report.applied_sections.push(sec_name.clone());
                    let cnt = sec_val.as_array().map(|a| a.len()).unwrap_or(0);
                    report.counts.insert("window_groups".into(), cnt);
                }
                "telegram_prefs" => {
                    report.applied_sections.push(sec_name.clone());
                    let def_json = serde_json::to_value(TelegramPrefsDto::default())?;
                    Self::collect_unknown_keys("telegram_prefs", sec_val, &def_json, &mut report.ignored_keys);
                    if sec_val
                        .get("bot_token")
                        .and_then(|v| v.as_str())
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                    {
                        report.secrets_detected = true;
                    }
                }
                "sync_config" => {
                    report.applied_sections.push(sec_name.clone());
                    if sec_val
                        .get("token")
                        .and_then(|v| v.as_str())
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                    {
                        report.secrets_detected = true;
                    }
                }
                "format" | "schema_version" | "app_version" | "exported_at" | "includes_secrets" => {}
                other => {
                    report.ignored_sections.push(other.to_string());
                }
            }
        }
        Ok(report)
    }

    fn process_settings_bundle_mut(
        &mut self,
        raw_json: &str,
        apply_secrets: bool,
    ) -> Result<SettingsImportReportDto> {
        let mut report = self.process_settings_bundle(raw_json, apply_secrets, false)?;
        let (_sv, _av, sections) = Self::parse_bundle_sections(raw_json)?;

        if let Some(sec_val) = sections.get("app_prefs") {
            let local_prefs = self.get_app_prefs()?;
            let mut merged = serde_json::to_value(&local_prefs)?;
            Self::merge_json_over(&mut merged, sec_val);
            let mut next: AppPrefsDto = serde_json::from_value(merged).unwrap_or_default();
            if !apply_secrets {
                next.mcp.bearer_token = local_prefs.mcp.bearer_token;
                next.ai.api_key = local_prefs.ai.api_key;
            }
            self.save_app_prefs(&next)?;
        }

        if let Some(vp_obj) = sections.get("view_prefs").and_then(|v| v.as_object()) {
            let mut cnt = 0usize;
            for (k, v) in vp_obj {
                let mut merged = serde_json::to_value(ViewPrefsDto::default_for(k))?;
                Self::merge_json_over(&mut merged, v);
                if let Ok(vp) = serde_json::from_value::<ViewPrefsDto>(merged) {
                    self.set_view_prefs(k, &vp)?;
                    cnt += 1;
                }
            }
            report.counts.insert("view_prefs".into(), cnt);
        }

        if let Some(arr) = sections.get("date_presets").and_then(|v| v.as_array()) {
            let mut parsed = Vec::new();
            for item in arr {
                if let Ok(p) = serde_json::from_value::<DatePresetDto>(item.clone()) {
                    parsed.push(p);
                }
            }
            if !parsed.is_empty() {
                report.counts.insert("date_presets".into(), parsed.len());
                self.save_date_presets(&parsed)?;
            }
        }

        if let Some(arr) = sections.get("custom_filters").and_then(|v| v.as_array()) {
            let mut cnt = 0usize;
            for item in arr {
                if let Ok(flt) = serde_json::from_value::<CustomFilterDto>(item.clone()) {
                    self.save_custom_filter(flt)?;
                    cnt += 1;
                }
            }
            report.counts.insert("custom_filters".into(), cnt);
        }

        if let Some(arr) = sections.get("task_templates").and_then(|v| v.as_array()) {
            let mut cnt = 0usize;
            for item in arr {
                if let Ok(tpl) = serde_json::from_value::<TaskTemplateDto>(item.clone()) {
                    self.save_task_template(
                        Some(&tpl.id),
                        &tpl.title,
                        tpl.content.as_deref(),
                        &tpl.priority,
                        tpl.tags,
                        tpl.checklist,
                    )?;
                    cnt += 1;
                }
            }
            report.counts.insert("task_templates".into(), cnt);
        }

        if let Some(fc_val) = sections.get("focus_config") {
            let local_fc = self.load_focus_config()?;
            let mut merged = serde_json::to_value(&local_fc)?;
            Self::merge_json_over(&mut merged, fc_val);
            let next_fc: FocusConfig = serde_json::from_value(merged).unwrap_or_default();
            self.save_focus_config(&next_fc)?;
        }

        if let Some(arr) = sections.get("window_groups").and_then(|v| v.as_array()) {
            let mut cnt = 0usize;
            for item in arr {
                if let Ok(wg) = serde_json::from_value::<WindowGroupDto>(item.clone()) {
                    self.save_window_group(wg)?;
                    cnt += 1;
                }
            }
            report.counts.insert("window_groups".into(), cnt);
        }

        if let Some(tg_val) = sections.get("telegram_prefs") {
            let local_tg = self.get_telegram_prefs()?;
            let mut merged = serde_json::to_value(&local_tg)?;
            Self::merge_json_over(&mut merged, tg_val);
            let mut next_tg: TelegramPrefsDto = serde_json::from_value(merged).unwrap_or_default();
            if !apply_secrets {
                next_tg.bot_token = local_tg.bot_token;
            }
            self.save_telegram_prefs(&next_tg)?;
        }

        if let Some(sc_val) = sections.get("sync_config").and_then(|v| v.as_object()) {
            if let Some(ep) = sc_val.get("endpoint_url").and_then(|v| v.as_str()) {
                if !ep.trim().is_empty() {
                    self.set_setting("sync_endpoint", ep.trim())?;
                }
            }
            if apply_secrets {
                if let Some(tok) = sc_val.get("token").and_then(|v| v.as_str()) {
                    if !tok.trim().is_empty() {
                        self.set_setting("sync_token", tok.trim())?;
                    }
                }
            }
        }

        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_excludes_notes_and_separates_cancelled() {
        let mut db = Database::open_in_memory("test-dev").unwrap();
        db.ensure_default_inbox().unwrap();
        db.conn()
            .execute(
                "INSERT INTO lists(uid, name, kind) VALUES ('notes_list', 'NOTES', 'note')",
                [],
            )
            .unwrap();

        let past_due = "2025-05-01T12:00:00Z".to_string();
        db.upsert_item(UpsertItemInput {
            uid: Some("t1".into()),
            kind: Some("task".into()),
            title: "Task overdue".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: Some(past_due.clone()),
            all_day: Some(true),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();

        // Note inside a task list
        db.upsert_item(UpsertItemInput {
            uid: Some("n1".into()),
            kind: Some("note".into()),
            title: "Note in inbox".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: Some(past_due.clone()),
            all_day: Some(true),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();

        // Task inside a note-kind list
        db.upsert_item(UpsertItemInput {
            uid: Some("n2".into()),
            kind: Some("task".into()),
            title: "Item in NOTES list".into(),
            desc: None,
            content: None,
            list_uid: "notes_list".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: Some(past_due),
            all_day: Some(true),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();

        // Cancelled task
        db.upsert_item(UpsertItemInput {
            uid: Some("c1".into()),
            kind: Some("task".into()),
            title: "Wont do task".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        db.conn()
            .execute("UPDATE items SET status = 'cancelled' WHERE uid = 'c1'", [])
            .unwrap();

        let counts = db.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        assert_eq!(counts.today, 1);
        assert_eq!(counts.notes, 2);
        assert_eq!(counts.cancelled, 1);
        assert_eq!(counts.completed, 0);

        let today_items = db
            .query_smart_view(&SmartView::Today, 50, 0, Some("Europe/Moscow"))
            .unwrap();
        assert_eq!(today_items.len(), 1);
        assert_eq!(today_items[0].uid, "t1");
    }

    #[test]
    fn inbox_deduplication_merges_synthetic_inbox() {
        let mut db = Database::open_in_memory("test-dev").unwrap();
        db.ensure_default_inbox().unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("local1".into()),
            kind: None,
            title: "Local item".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();

        db.conn()
            .execute(
                "INSERT INTO lists(uid, name, kind, sort_order) VALUES ('inbox112702157', 'Входящие (Inbox)', 'task', -9000000000000000)",
                [],
            )
            .unwrap();
        Database::deduplicate_inbox_conn(db.conn()).unwrap();

        let counts = db.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        assert_eq!(counts.lists.len(), 1);
        assert_eq!(counts.lists[0].uid, "inbox112702157");
        assert_eq!(counts.inbox, 1);
    }

    #[test]
    fn subtasks_duplicate_markdown_pins_search_focus_calendar() {
        let mut db = Database::open_in_memory("test-dev").unwrap();
        db.ensure_default_inbox().unwrap();
        let parent = db
            .upsert_item(UpsertItemInput {
                uid: Some("p1".into()),
                kind: Some("task".into()),
                title: "Parent task".into(),
                desc: Some("Overview line".into()),
                content: Some("## Steps\n\n- Check spec".into()),
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: Some(false),
                tags: vec!["Проект".into()],
                start_at: Some("2026-12-17T09:00:00Z".into()),
                due_at: Some("2026-12-17T10:00:00Z".into()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();

        let _sub = db.create_subtask(&parent.uid, "Sub 1").unwrap();
        let dup = db.duplicate_item(&parent.uid).unwrap().unwrap();
        assert!(dup.title.contains("(копия)"));
        assert_eq!(dup.subtasks.len(), 1);

        let md = db.format_item_markdown(&parent.uid).unwrap();
        assert!(md.contains("# Parent task"));
        assert!(md.contains("## Подзадачи"));
        assert!(md.contains("- [ ] Sub 1"));

        let list_md = db
            .format_view_markdown(&SmartView::Inbox, "Входящие", Some("Europe/Moscow"))
            .unwrap();
        assert!(list_md.contains("Parent task"));

        // Pinned tag
        let pinned_now = db.toggle_tag_pin("проект").unwrap();
        assert!(pinned_now);
        let counts = db.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        assert!(counts.tags.iter().any(|t| t.uid == "проект" && t.pinned));

        // Search history
        db.add_search_history("qwen").unwrap();
        db.add_search_history("seo").unwrap();
        assert_eq!(db.get_search_history(10).unwrap().len(), 2);
        db.clear_search_history().unwrap();
        assert_eq!(db.get_search_history(10).unwrap().len(), 0);

        // Focus config & manual record
        let mut fcfg = db.load_focus_config().unwrap();
        fcfg.pomo_minutes = 30;
        fcfg.sync_across_devices = true;
        db.save_focus_config(&fcfg).unwrap();
        assert_eq!(db.load_focus_config().unwrap().pomo_minutes, 30);

        let log = db
            .add_manual_focus_record(
                Some(&parent.uid),
                "2026-12-17T08:00:00Z",
                "2026-12-17T08:25:00Z",
                "pomo",
            )
            .unwrap();
        assert_eq!(log.duration_sec, 1500);
        assert_eq!(db.list_focus_log(10).unwrap().len(), 1);

        // Calendar range
        let start_ms = DateTime::parse_from_rfc3339("2026-12-17T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let end_ms = DateTime::parse_from_rfc3339("2026-12-18T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let cal = db.query_calendar_range(start_ms, end_ms, false).unwrap();
        assert!(cal.iter().any(|i| i.uid == "p1"));
    }

    #[test]
    fn migrates_legacy_v010_schema_without_due_epoch_ms() {
        let tmp = std::env::temp_dir().join(format!("ticklite_legacy_mig_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        {
            let conn = Connection::open(&tmp).unwrap();
            conn.execute_batch(
                "
                CREATE TABLE lists (uid TEXT PRIMARY KEY, source TEXT NOT NULL DEFAULT 'ticklite', source_id TEXT NOT NULL DEFAULT '', name TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'task', color TEXT, view_mode TEXT, archived INTEGER NOT NULL DEFAULT 0, sort_order INTEGER);
                CREATE TABLE tags (uid TEXT PRIMARY KEY, name TEXT NOT NULL, label TEXT NOT NULL, parent_uid TEXT, color TEXT, sort_order INTEGER);
                CREATE TABLE items (uid TEXT PRIMARY KEY, source TEXT NOT NULL DEFAULT 'ticklite', source_id TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'task', status TEXT NOT NULL DEFAULT 'open', title TEXT NOT NULL, desc_text TEXT, content TEXT, content_sha256 TEXT, list_uid TEXT NOT NULL, list_name TEXT, section_uid TEXT, section_name TEXT, parent_uid TEXT, children_uids_json TEXT NOT NULL DEFAULT '[]', priority INTEGER NOT NULL DEFAULT 0, pinned INTEGER NOT NULL DEFAULT 0, tags_text TEXT NOT NULL DEFAULT '', tags_json TEXT NOT NULL DEFAULT '[]', start_at TEXT, due_at TEXT, all_day INTEGER NOT NULL DEFAULT 0, timezone TEXT, repeat_rrule TEXT, reminders_json TEXT NOT NULL DEFAULT '[]', progress INTEGER, focus_sessions INTEGER NOT NULL DEFAULT 0, sort_order INTEGER, created_at TEXT, updated_at TEXT, completed_at TEXT, deleted_at TEXT, vault_rel_path TEXT);
                INSERT INTO lists(uid, name, kind) VALUES ('inbox1', 'Inbox', 'task');
                INSERT INTO tags(uid, name, label) VALUES ('work', 'work', 'Work');
                INSERT INTO items(uid, title, list_uid, due_at) VALUES ('old1', 'Old task', 'inbox1', '2026-12-17T09:00:00Z');
                ",
            )
            .unwrap();
        }
        let db = Database::open(&tmp, "mig-test").unwrap();
        let counts = db.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        assert_eq!(counts.today, 1);
        drop(db);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn recursive_tag_counts_and_snapshot_gz_roundtrip() {
        let mut src = Database::open_in_memory("pc-src").unwrap();
        src.ensure_default_inbox().unwrap();
        src.conn()
            .execute_batch(
                "INSERT INTO lists(uid, name, kind) VALUES ('l_bio', 'Быть в тонусе', 'task');
                 INSERT INTO tags(uid, name, label, parent_uid) VALUES ('health', 'health', 'Health', NULL);
                 INSERT INTO tags(uid, name, label, parent_uid) VALUES ('supps', 'supps', 'БАДы', 'health');
                 INSERT INTO tags(uid, name, label, parent_uid) VALUES ('bio', 'bio', 'Биохакинг', 'health');
                 INSERT INTO habit_sections(uid, name) VALUES ('hs1', 'День');
                 INSERT INTO habits(uid, name, section_uid, goal, status) VALUES ('h1', 'Вода', 'hs1', 1.0, 'active');",
            )
            .unwrap();

        let item1 = src
            .upsert_item(UpsertItemInput {
                uid: Some("i_sup".into()),
                kind: None,
                title: "Магний + триптофан".into(),
                desc: None,
                content: None,
                list_uid: "l_bio".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: Some(true),
                tags: vec!["supps".into()],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        src.add_checklist_item(&item1.uid, "Принять перед сном").unwrap();
        src.toggle_habit_today("h1").unwrap();
        let mut prefs = src.get_app_prefs().unwrap();
        prefs.pinned_quick_actions = vec!["due_today".into(), "pin".into()];
        src.save_app_prefs(&prefs).unwrap();

        // Rolled up count for parent tag 'health' must include child 'supps'
        let counts = src.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        let health_tag = counts.tags.iter().find(|t| t.uid == "health").unwrap();
        assert_eq!(health_tag.open_count, 1);

        // Snapshot gzip roundtrip into a fresh DB
        let (gz, stats_out) = src.export_sync_snapshot_gz().unwrap();
        assert_eq!(stats_out.items, 1);
        assert_eq!(stats_out.checklist_items, 1);
        assert_eq!(stats_out.habits, 1);
        assert_eq!(stats_out.habit_checkins, 1);

        let mut dst = Database::open_in_memory("dst-dev").unwrap();
        let stats_in = dst.import_sync_snapshot_gz(&gz).unwrap();
        assert_eq!(stats_in.items, 1);
        assert_eq!(stats_in.checklist_items, 1);
        assert_eq!(dst.get_app_prefs().unwrap().pinned_quick_actions, vec!["due_today", "pin"]);
        let dst_habits = dst.list_habits().unwrap();
        assert_eq!(dst_habits.len(), 1);
        assert!(dst_habits[0].checked_today);
        assert_eq!(dst_habits[0].current_streak, 1);

        // Sync pending ops replay into a second DB via apply_remote_ops
        let ops: Vec<SyncOp> = src.pending_ops(200).unwrap().into_iter().map(|(_, o)| o).collect();
        assert!(!ops.is_empty());
        let mut dst2 = Database::open_in_memory("dst2-dev").unwrap();
        dst2.ensure_default_inbox().unwrap();
        dst2.conn()
            .execute_batch(
                "INSERT INTO lists(uid, name, kind) VALUES ('l_bio', 'Быть в тонусе', 'task');
                 INSERT INTO habits(uid, name, goal, status) VALUES ('h1', 'Вода', 1.0, 'active');",
            )
            .unwrap();
        let applied = dst2.apply_remote_ops(&ops).unwrap();
        assert!(applied >= 3);
        let d2_item = dst2.get_item_detail(&item1.uid).unwrap().unwrap();
        assert_eq!(d2_item.checklist.len(), 1);
        assert_eq!(dst2.list_habits().unwrap()[0].checked_today, true);
    }

    #[test]
    fn templates_filters_activity_and_checklist_reminders_work() {
        let mut db = Database::open_in_memory("v4-test").unwrap();
        db.ensure_default_inbox().unwrap();

        let tpl = db
            .save_task_template(
                None,
                "Еженедельный обзор",
                Some("Проверить цели"),
                "high",
                vec!["обзор".into()],
                vec!["Почта".into(), "Календарь".into()],
            )
            .unwrap();
        let created = db.instantiate_template(&tpl.id, None).unwrap().unwrap();
        assert_eq!(created.title, "Еженедельный обзор");
        assert_eq!(created.checklist.len(), 2);

        let act = db.list_item_activity(&created.uid, 20).unwrap();
        assert!(!act.is_empty());

        let flt = db
            .save_custom_filter(CustomFilterDto {
                id: String::new(),
                name: "Высокий обзор".into(),
                color: Some("#bc13fe".into()),
                list_uids: vec![],
                tags: vec!["обзор".into()],
                priorities: vec!["high".into()],
                date_scope: "any".into(),
                only_with_attachments: false,
                kind: "task".into(),
            })
            .unwrap();
        let flt_items = db
            .query_smart_view(&SmartView::Filter { id: flt.id }, 50, 0, Some("Europe/Moscow"))
            .unwrap();
        assert_eq!(flt_items.len(), 1);
        assert_eq!(flt_items[0].uid, created.uid);

        let chk_id = created.checklist[0].id.clone();
        let fire_iso = (Utc::now() - Duration::minutes(1)).to_rfc3339();
        let updated = db
            .set_checklist_reminder(&created.uid, &chk_id, Some(&fire_iso))
            .unwrap()
            .unwrap();
        assert_eq!(updated.checklist[0].reminder_at.as_deref(), Some(fire_iso.as_str()));
        let due = db.poll_due_reminders().unwrap();
        assert_eq!(due.len(), 1);
        assert!(due[0].title.contains("[Чек-лист] Почта"));

        // Verify >48h stale reminders are expired silently instead of flooding
        let stale_iso = (Utc::now() - Duration::hours(72)).to_rfc3339();
        db.conn
            .execute(
                "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, status) VALUES (?1, NULL, ?2, 'pending')",
                params![created.uid, stale_iso],
            )
            .unwrap();
        let due_stale = db.poll_due_reminders().unwrap();
        assert!(due_stale.is_empty(), "stale >48h reminder must expire silently");
        let stale_status: String = db
            .conn
            .query_row(
                "SELECT status FROM reminder_queue WHERE item_uid = ?1 AND checklist_id IS NULL ORDER BY id DESC LIMIT 1",
                [&created.uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stale_status, "expired");

        // Verify recent_custom_reminders round-trip (BL-149)
        let mut ap = db.get_app_prefs().unwrap();
        ap.defaults.recent_custom_reminders = vec!["-PT2H".into(), "-PT5H".into(), "-PT45M".into()];
        db.save_app_prefs(&ap).unwrap();
        assert_eq!(
            db.get_app_prefs().unwrap().defaults.recent_custom_reminders,
            vec!["-PT2H", "-PT5H", "-PT45M"]
        );

        let adv = db
            .search_advanced(&AdvancedSearchQuery {
                query: String::new(),
                include_completed: false,
                list_uid: None,
                tag: Some("обзор".into()),
                priority: Some("high".into()),
                has_attachments: false,
                date_scope: None,
                limit: 20,
            })
            .unwrap();
        assert_eq!(adv.items.len(), 1);
    }

    #[test]
    fn query_plan_uses_parent_status_index_and_snooze_updates_item_due() {
        let mut db = Database::open_in_memory("perf-snooze").unwrap();
        db.ensure_default_inbox().unwrap();

        let sql = format!("EXPLAIN QUERY PLAN {ITEM_SUMMARY_SELECT} WHERE i.status = 'open' LIMIT 10");
        let mut stmt = db.conn().prepare(&sql).unwrap();
        let plan_lines: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .filter_map(|x| x.ok())
            .collect();
        drop(stmt);
        let plan_joined = plan_lines.join("\n");
        assert!(
            plan_joined.contains("idx_items_parent_status"),
            "expected idx_items_parent_status in plan:\n{plan_joined}"
        );
        assert!(
            !plan_joined.contains("SEARCH sub USING INDEX idx_items_status_due_ms"),
            "unexpected full completed scan for sub in plan:\n{plan_joined}"
        );

        let fire_past = (Utc::now() - Duration::minutes(1)).to_rfc3339();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("snz-1".into()),
                kind: Some("task".into()),
                title: "Тест snooze".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(fire_past),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: Some(vec!["TRIGGER:PT0S".into()]),
            })
            .unwrap();
        let due = db.poll_due_reminders().unwrap();
        assert_eq!(due.len(), 1);
        let rem_id = due[0].id;

        let orig_due = item.due_at.clone();
        let res = db.snooze_reminder(rem_id, 15).unwrap().unwrap();
        assert_eq!(res.0, item.uid);

        let updated = db.get_item_detail(&item.uid).unwrap().unwrap();
        assert_eq!(updated.due_at, orig_due, "snooze must preserve task due_at");
        let snz_val: Option<String> = db
            .conn
            .query_row(
                "SELECT snoozed_until FROM reminder_queue WHERE id = ?1",
                [rem_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(snz_val.as_deref(), Some(res.1.as_str()));
        assert!(db.poll_due_reminders().unwrap().is_empty());

        let act = db.list_item_activity(&item.uid, 10).unwrap();
        assert!(act.iter().any(|a| a.action == "snoozed"));
    }

    #[test]
    fn snooze_1h_with_minus_1h_offset_does_not_refire_immediately() {
        let mut db = Database::open_in_memory("snooze-offset").unwrap();
        db.ensure_default_inbox().unwrap();
        let due_in_59m = (Utc::now() + Duration::minutes(59)).to_rfc3339();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("snz-pre-1h".into()),
                kind: Some("task".into()),
                title: "Встреча с офсетом -1ч".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(due_in_59m.clone()),
                due_at: Some(due_in_59m.clone()),
                all_day: Some(false),
                timezone: Some("UTC".into()),
                repeat_rrule: None,
                reminders: Some(vec!["TRIGGER:-PT1H".into()]),
            })
            .unwrap();
        let due = db.poll_due_reminders().unwrap();
        assert_eq!(due.len(), 1);
        let rem_id = due[0].id;
        let (_uid, snoozed_until) = db.snooze_reminder(rem_id, 60).unwrap().unwrap();
        assert!(db.poll_due_reminders().unwrap().is_empty(), "must not re-fire immediately after +1h snooze");

        // Trigger a full reminder rebuild (simulates sync/edit) and verify snooze survives & doesn't re-fire
        let tx = db.conn.transaction().unwrap();
        Database::rebuild_pending_reminders_for_item_tx(&tx, &item.uid).unwrap();
        tx.commit().unwrap();
        assert!(db.poll_due_reminders().unwrap().is_empty(), "must not re-fire after reminder rebuild");
        let kept_snz: Option<String> = db
            .conn
            .query_row(
                "SELECT snoozed_until FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending' LIMIT 1",
                [&item.uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept_snz.as_deref(), Some(snoozed_until.as_str()));
        let after = db.get_item_detail(&item.uid).unwrap().unwrap();
        assert_eq!(after.due_at, item.due_at);
    }

    #[test]
    fn recurring_completion_clears_jedi_box_on_future_rollover() {
        let mut db = Database::open_in_memory("rec-jedi-clear").unwrap();
        db.ensure_default_inbox().unwrap();
        let work = db.create_list("Work", Some("#22C55E"), Some("task")).unwrap();
        let today = crate::jedi::resolve_today_date(None);
        let today_iso = crate::jedi::civil_to_utc_rfc3339(today, NaiveTime::from_hms_opt(0, 0, 0).unwrap(), None);
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("rec-box-1".into()),
                kind: Some("task".into()),
                title: "Еженедельный отчёт".into(),
                desc: None,
                content: None,
                list_uid: work.uid,
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(today_iso),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: Some("RRULE:FREQ=WEEKLY".into()),
                reminders: None,
            })
            .unwrap();
        db.move_item_jedi_box(&item.uid, "must_today", None, None).unwrap();
        assert_eq!(db.get_item_detail(&item.uid).unwrap().unwrap().jedi_box.as_deref(), Some("must_today"));

        let (updated, _) = db.complete_item_with_cascade(&item.uid).unwrap();
        let u = updated.unwrap();
        assert_eq!(u.status, "open");
        assert!(u.jedi_box.is_none(), "future recurring rollover must clear jedi_box, got {:?}", u.jedi_box);
    }

    #[test]
    fn move_item_jedi_box_moves_inbox_item_out_of_inbox() {
        let mut db = Database::open_in_memory("inbox-jedi-move").unwrap();
        db.ensure_default_inbox().unwrap();
        let work = db.create_list("Личные", Some("#8B5CF6"), Some("task")).unwrap();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("inb-jedi-1".into()),
                kind: Some("task".into()),
                title: "Разобрать идею".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let moved = db.move_item_jedi_box(&item.uid, "can_week", None, None).unwrap().expect("inbox move must succeed");
        assert_eq!(moved.list_uid, work.uid);
        assert_eq!(moved.list_name.as_deref(), Some("Личные"));
        assert_eq!(moved.section_uid, None);
        let sec_name: Option<String> = db
            .conn
            .query_row("SELECT section_name FROM items WHERE uid = ?1", [&item.uid], |r| r.get(0))
            .unwrap();
        assert_eq!(sec_name, None);
        assert_eq!(moved.jedi_box.as_deref(), Some("can_week"));

        // Archived list must be skipped and fallback "tasks" list must be created + synced in op_log
        let mut db2 = Database::open_in_memory("inbox-jedi-fallback").unwrap();
        db2.ensure_default_inbox().unwrap();
        let arch = db2.create_list("ArchivedList", None, Some("task")).unwrap();
        db2.conn.execute("UPDATE lists SET archived = 1 WHERE uid = ?1", [&arch.uid]).unwrap();
        let item2 = db2
            .upsert_item(UpsertItemInput {
                uid: Some("inb-jedi-2".into()),
                kind: Some("task".into()),
                title: "Из входящих без активных списков".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let moved2 = db2.move_item_jedi_box(&item2.uid, "can_week", None, None).unwrap().expect("fallback move must succeed");
        assert_eq!(moved2.list_uid, "tasks");
        assert_ne!(moved2.list_uid, arch.uid);
        let ops = db2.pending_ops(50).unwrap();
        assert!(ops.iter().any(|(_, op)| op.entity_type == "list" && op.entity_uid == "tasks"));
    }

    #[test]
    fn smart_view_later_includes_later_box_and_deferred_items_with_parent() {
        let mut db = Database::open_in_memory("smart-later").unwrap();
        db.ensure_default_inbox().unwrap();
        let work = db.create_list("Work", Some("#3B82F6"), Some("task")).unwrap();
        let proj = db
            .upsert_item(UpsertItemInput {
                uid: Some("later-proj".into()),
                kind: Some("task".into()),
                title: "Большой проект".into(),
                desc: None,
                content: None,
                list_uid: work.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let sub = db.create_subtask(&proj.uid, "Отложенный шаг").unwrap();
        let far_future = (Utc::now() + Duration::days(10)).timestamp_millis();
        db.move_item_jedi_box(&sub.uid, "later", Some(far_future), None).unwrap();

        let rows = db.query_smart_view(&SmartView::Later, 50, 0, None).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].uid, sub.uid);
        assert_eq!(rows[0].parent_uid.as_deref(), Some(proj.uid.as_str()));
        let sb = db.get_sidebar_counts(None).unwrap();
        assert_eq!(sb.later, 1);
    }

    #[test]
    fn window_groups_crud_and_telegram_secret_isolation() {
        let mut db = Database::open_in_memory("wg-tg").unwrap();
        db.ensure_default_inbox().unwrap();

        let saved = db
            .save_window_group(WindowGroupDto {
                id: String::new(),
                name: "Фокус + Входящие".into(),
                hotkey: "Alt+1".into(),
                sort_order: 0,
                windows: vec![WindowGroupMemberDto {
                    kind: "ticklite".into(),
                    target_kind: Some("main".into()),
                    target_id: Some("main".into()),
                    title: "TickLite".into(),
                    x: 10,
                    y: 20,
                    width: 1200,
                    height: 800,
                    maximized: false,
                    always_on_top: false,
                    ..Default::default()
                }],
                ..Default::default()
            })
            .unwrap();
        assert!(!saved.id.is_empty());
        assert_eq!(db.list_window_groups().unwrap().len(), 1);
        assert!(db.delete_window_group(&saved.id).unwrap());
        assert!(db.list_window_groups().unwrap().is_empty());

        let mut tg = TelegramPrefsDto::default();
        tg.enabled = true;
        tg.bot_token = "SECRET_BOT_TOKEN_NOT_FOR_SYNC".into();
        tg.chat_id = "999999".into();
        db.save_telegram_prefs(&tg).unwrap();
        assert_eq!(db.get_telegram_prefs().unwrap().bot_token, "SECRET_BOT_TOKEN_NOT_FOR_SYNC");

        let (gz, _) = db.export_sync_snapshot_gz().unwrap();
        let mut dst = Database::open_in_memory("wg-tg-dst").unwrap();
        dst.import_sync_snapshot_gz(&gz).unwrap();
        assert!(dst.get_telegram_prefs().unwrap().bot_token.is_empty());
    }

    #[test]
    fn create_tag_newest_on_top_reorder_bulk_and_settings_bundle_compat() {
        let mut db = Database::open_in_memory("bl-core").unwrap();
        db.ensure_default_inbox().unwrap();

        let l1 = db.create_list("Проекты 2027", Some("#BC13FE"), Some("task")).unwrap();
        let t_old = db.create_tag("OldTag", None, None).unwrap();
        let t_new = db.create_tag("NewTag", Some("#22C55E"), None).unwrap();
        let sb = db.get_sidebar_counts(None).unwrap();
        let pos_new = sb.tags.iter().position(|t| t.uid == t_new.uid).unwrap();
        let pos_old = sb.tags.iter().position(|t| t.uid == t_old.uid).unwrap();
        assert!(pos_new < pos_old, "newest created tag must appear above older tags");

        db.reorder_tags(&[t_old.uid.clone(), t_new.uid.clone()], None).unwrap();
        let sb2 = db.get_sidebar_counts(None).unwrap();
        let pos_new2 = sb2.tags.iter().position(|t| t.uid == t_new.uid).unwrap();
        let pos_old2 = sb2.tags.iter().position(|t| t.uid == t_old.uid).unwrap();
        assert!(pos_old2 < pos_new2);

        // Bulk update operations
        let a = db
            .upsert_item(UpsertItemInput {
                uid: Some("b1".into()),
                kind: None,
                title: "Bulk A".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let b = db
            .upsert_item(UpsertItemInput {
                uid: Some("b2".into()),
                kind: None,
                title: "Bulk B".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let changed = db
            .bulk_update_items(&BulkItemActionDto {
                uids: vec![a.uid.clone(), b.uid.clone()],
                action: "move_list".into(),
                list_uid: Some(l1.uid.clone()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(changed, 2);
        db.bulk_update_items(&BulkItemActionDto {
            uids: vec![a.uid.clone(), b.uid.clone()],
            action: "add_tag".into(),
            tag: Some("NewTag".into()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(db.get_item_detail(&a.uid).unwrap().unwrap().list_uid, l1.uid);
        assert!(db.get_item_detail(&b.uid).unwrap().unwrap().tags.iter().any(|t| t == "NewTag"));

        // Settings export/import backward & forward compatibility + secret protection
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.detail_section_order = vec!["checklist".into(), "notes".into(), "subtasks".into()];
        prefs.mcp.bearer_token = "LOCAL_SECRET_TOKEN".into();
        db.save_app_prefs(&prefs).unwrap();

        let bundle_no_sec = db.export_settings_bundle(false).unwrap();
        let exported_tok = bundle_no_sec.sections["app_prefs"]["mcp"]["bearer_token"].as_str().unwrap();
        assert!(exported_tok.is_empty());

        // Forward-compatible import with unknown section + unknown nested keys, preserving local secret
        let future_json = serde_json::json!({
            "format": "ticklite-settings",
            "schema_version": 99,
            "app_version": "9.0.0",
            "sections": {
                "future_experimental_panel": { "foo": 1 },
                "app_prefs": {
                    "theme": "obsidian-neon",
                    "unknown_future_flag": true,
                    "mcp": { "bearer_token": "INCOMING_IGNORED_SECRET" }
                }
            }
        });
        let report = db.import_settings_bundle(&future_json.to_string(), false).unwrap();
        assert!(report.ignored_sections.contains(&"future_experimental_panel".to_string()));
        assert!(report.ignored_keys.contains(&"app_prefs.unknown_future_flag".to_string()));
        assert!(report.secrets_detected);
        assert!(!report.secrets_applied);
        let reloaded = db.get_app_prefs().unwrap();
        assert_eq!(reloaded.theme, "obsidian-neon");
        assert_eq!(reloaded.mcp.bearer_token, "LOCAL_SECRET_TOKEN");
    }

    #[test]
    fn subtask_tree_smart_vis_and_focus_import() {
        let mut db = Database::open_in_memory("tree-vis-focus").unwrap();
        db.ensure_default_inbox().unwrap();

        // Hidden list must be excluded from Today / AllOpen smart views
        let hidden = db
            .save_list_full(&ListSaveInputDto {
                uid: None,
                name: "Архив проектов".into(),
                icon: Some("📦".into()),
                color: Some("#BC13FE".into()),
                kind: "task".into(),
                view_mode: Some("kanban".into()),
                folder_name: Some("Работа".into()),
                smart_list_visibility: "hide".into(),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(hidden.smart_list_visibility, "hide");
        assert_eq!(hidden.folder_name.as_deref(), Some("Работа"));

        db.upsert_item(UpsertItemInput {
            uid: Some("hidden-task".into()),
            kind: Some("task".into()),
            title: "Скрытая задача".into(),
            desc: None,
            content: None,
            list_uid: hidden.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("high".into()),
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: Some("2025-01-01T10:00:00Z".into()),
            all_day: Some(true),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        let today_vis = db
            .query_smart_view(&SmartView::Today, 50, 0, Some("Europe/Moscow"))
            .unwrap();
        assert!(!today_vis.iter().any(|t| t.uid == "hidden-task"));

        // Multi-level subtask tree
        let root = db
            .upsert_item(UpsertItemInput {
                uid: Some("root-1".into()),
                kind: Some("task".into()),
                title: "Корень дерева".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let child = db.create_subtask(&root.uid, "Уровень 1").unwrap();
        let grand = db.create_subtask(&child.uid, "Уровень 2").unwrap();
        let tree = db.list_subtasks_tree(&[root.uid.clone()]).unwrap();
        assert_eq!(tree.len(), 2);
        assert!(tree.iter().any(|x| x.uid == child.uid));
        assert!(tree.iter().any(|x| x.uid == grand.uid));

        // Habit CRUD + monthly journal + markdown export
        let habit = db
            .save_habit_full(&HabitSaveInputDto {
                uid: None,
                name: "Вода 2л".into(),
                icon: Some("💧".into()),
                color: Some("#38BDF8".into()),
                section_name: Some("Утро".into()),
                habit_type: Some("Boolean".into()),
                goal: 1.0,
                step: 1.0,
                unit: Some("раз".into()),
                repeat_rrule: Some("RRULE:FREQ=DAILY".into()),
                start_date: Some("2026-12-01".into()),
                target_days: Some(30),
                reminders: vec!["09:00".into()],
                encouragement: Some("Держи темп!".into()),
                auto_journal: true,
                ..Default::default()
            })
            .unwrap();
        db.toggle_habit_date(&habit.uid, 20261217).unwrap();
        db.upsert_habit_journal(&habit.uid, 20261217, Some("great"), "Легко")
            .unwrap();
        let m_det = db.get_habit_month_detail(&habit.uid, 2026, 12).unwrap().unwrap();
        assert_eq!(m_det.monthly_checkins, 1);
        assert_eq!(m_det.journal.len(), 1);
        let h_md = db.format_habit_markdown(&habit.uid, 2026, 12).unwrap();
        assert!(h_md.contains("Вода 2л"));

        // Focus history import deduplication + 1970 legacy timestamp fallback + pauseDuration subtraction
        let raw_focus = r#"[
            {"id": "pomo_a", "startTime": "2026-12-17T08:00:00Z", "endTime": "2026-12-17T08:25:00Z", "duration": 1500, "title": "Deep Work"},
            {"id": "pomo_a", "startTime": "2026-12-17T08:00:00Z", "endTime": "2026-12-17T08:25:00Z", "duration": 1500, "title": "Dup"},
            {"id": "pomo_1970", "type": 0, "status": 1, "startTime": "1970-01-01T00:00:00.000+0000", "endTime": "2020-08-02T12:19:28.000+0000", "pauseDuration": 1596369868, "tasks": [{"startTime": "2020-08-02T12:04:28.000+0000"}]}
        ]"#;
        let imp = db.import_focus_history_json(raw_focus).unwrap();
        assert_eq!(imp.imported, 2);
        assert_eq!(imp.skipped_duplicates, 1);
        assert_eq!(imp.total_minutes_imported, 40);
        let st_1970: String = db
            .conn()
            .query_row("SELECT started_at FROM focus_sessions_log WHERE id = 'pomo_1970'", [], |r| r.get(0))
            .unwrap();
        assert!(st_1970.starts_with("2020-08-02"));
    }

    #[test]
    fn parent_chain_insert_position_rollover_reminders_and_habit_stepper() {
        let mut db = Database::open_in_memory("ux-fixes-test").unwrap();
        db.ensure_default_inbox().unwrap();

        // 1) parent_chain depth 3 + cycle guard
        let p0 = db
            .upsert_item(UpsertItemInput {
                uid: Some("p0".into()),
                kind: None,
                title: "Root".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let p1 = db.create_subtask(&p0.uid, "Mid").unwrap();
        let p2 = db.create_subtask(&p1.uid, "Leaf").unwrap();
        let leaf = db.get_item_detail(&p2.uid).unwrap().unwrap();
        let chain_titles: Vec<&str> = leaf.parent_chain.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(chain_titles, vec!["Root", "Mid"]);

        // 2) insert_position top vs bottom ignoring completed rows
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.defaults.insert_position = "top".into();
        db.save_app_prefs(&prefs).unwrap();
        let t_first = db
            .upsert_item(UpsertItemInput {
                uid: Some("t_first".into()),
                kind: None,
                title: "First".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let t_second = db
            .upsert_item(UpsertItemInput {
                uid: Some("t_second".into()),
                kind: None,
                title: "Second (Top)".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let so1: i64 = t_first.sort_order.unwrap().parse().unwrap();
        let so2: i64 = t_second.sort_order.unwrap().parse().unwrap();
        assert!(so2 < so1);

        prefs.defaults.insert_position = "bottom".into();
        db.save_app_prefs(&prefs).unwrap();
        let t_third = db
            .upsert_item(UpsertItemInput {
                uid: Some("t_third".into()),
                kind: None,
                title: "Third (Bottom)".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let so3: i64 = t_third.sort_order.unwrap().parse().unwrap();
        assert!(so3 > so1);

        // 3) Recurring rollover preserves duration + regenerates reminders (use future dates so reminder is queued)
        let base_day = (Utc::now() + Duration::days(5)).date_naive();
        let d1 = base_day.day();
        let d2 = (base_day + Duration::days(1)).day();
        let d3 = (base_day + Duration::days(2)).day();
        let start_iso = format!("{}T05:00:00Z", base_day.format("%Y-%m-%d"));
        let due_iso = format!("{}T05:19:00Z", base_day.format("%Y-%m-%d"));
        let expected_day = (base_day + Duration::days(1)).format("%Y-%m-%d").to_string();
        let rrule = format!("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY={d1},{d2},{d3}");
        let rec = db
            .upsert_item(UpsertItemInput {
                uid: Some("rec_1".into()),
                kind: Some("task".into()),
                title: "Счётчики".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(start_iso),
                due_at: Some(due_iso),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: Some(rrule),
                reminders: Some(vec!["TRIGGER:PT0S".into()]),
            })
            .unwrap();
        let rolled = db.toggle_complete(&rec.uid).unwrap().unwrap();
        assert_eq!(rolled.status, "open");
        assert!(rolled.start_at.as_deref().unwrap().starts_with(&format!("{expected_day}T05:00:00")));
        assert!(rolled.due_at.as_deref().unwrap().starts_with(&format!("{expected_day}T05:19:00")));
        let rem_cnt: i64 = db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM reminder_queue WHERE item_uid = 'rec_1' AND status = 'pending'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rem_cnt, 1);

        // 4) set_item_due rebuilds reminder_queue
        let postponed_day = (base_day + Duration::days(7)).format("%Y-%m-%d").to_string();
        let postponed_iso = format!("{postponed_day}T05:19:00Z");
        db.set_item_due(&rec.uid, Some(&postponed_iso), Some(false))
            .unwrap();
        let trig: String = db
            .conn()
            .query_row(
                "SELECT trigger_at FROM reminder_queue WHERE item_uid = 'rec_1' AND status = 'pending' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        // BL-075: duration-block reminders anchor to preserved start_at (05:00), not due_at (05:19), in canonical UTC Z
        assert_eq!(trig, format!("{postponed_day}T05:00:00Z"));

        // 5) set_habit_checkin_value stepper
        let habit = db
            .save_habit_full(&HabitSaveInputDto {
                uid: None,
                name: "Приседания".into(),
                icon: None,
                color: None,
                section_name: None,
                habit_type: Some("Boolean".into()),
                goal: 5.0,
                step: 1.0,
                unit: Some("раз".into()),
                repeat_rrule: Some("RRULE:FREQ=DAILY".into()),
                start_date: None,
                target_days: None,
                reminders: vec![],
                encouragement: None,
                auto_journal: false,
                ..Default::default()
            })
            .unwrap();
        db.set_habit_checkin_value(&habit.uid, 20261219, 2.0).unwrap();
        let m1 = db.get_habit_month_detail(&habit.uid, 2026, 12).unwrap().unwrap();
        assert_eq!(m1.monthly_checkins, 0);
        db.set_habit_checkin_value(&habit.uid, 20261219, 5.0).unwrap();
        let m2 = db.get_habit_month_detail(&habit.uid, 2026, 12).unwrap().unwrap();
        assert_eq!(m2.monthly_checkins, 1);
        db.set_habit_checkin_value(&habit.uid, 20261219, 0.0).unwrap();
        let m3 = db.get_habit_month_detail(&habit.uid, 2026, 12).unwrap().unwrap();
        assert_eq!(m3.monthly_checkins, 0);
    }

    #[test]
    fn test_save_window_group_deduplicates_members() {
        let mut db = Database::open_in_memory("wg-dedup").unwrap();
        db.ensure_default_inbox().unwrap();

        let saved = db
            .save_window_group(WindowGroupDto {
                id: String::new(),
                name: "Dedup Group".into(),
                hotkey: String::new(),
                sort_order: 0,
                windows: vec![
                    WindowGroupMemberDto {
                        kind: "ticklite".into(),
                        target_kind: Some("item".into()),
                        target_id: Some("task-1".into()),
                        title: "Task 1".into(),
                        x: 10,
                        y: 10,
                        width: 400,
                        height: 600,
                        ..Default::default()
                    },
                    WindowGroupMemberDto {
                        kind: "ticklite".into(),
                        target_kind: Some("item".into()),
                        target_id: Some("task-1".into()),
                        title: "Task 1 dup".into(),
                        x: 20,
                        y: 20,
                        width: 400,
                        height: 600,
                        ..Default::default()
                    },
                    WindowGroupMemberDto {
                        kind: "external".into(),
                        hwnd: Some(12345),
                        exe_name: Some("notepad.exe".into()),
                        title: "Notes".into(),
                        x: 50,
                        y: 50,
                        width: 500,
                        height: 400,
                        ..Default::default()
                    },
                    WindowGroupMemberDto {
                        kind: "external".into(),
                        hwnd: Some(12345),
                        exe_name: Some("notepad.exe".into()),
                        title: "Notes dup".into(),
                        x: 60,
                        y: 60,
                        width: 500,
                        height: 400,
                        ..Default::default()
                    },
                    WindowGroupMemberDto {
                        kind: "external".into(),
                        hwnd: None,
                        exe_name: Some("Code.exe".into()),
                        title: "Workspace".into(),
                        x: 0,
                        y: 0,
                        width: 800,
                        height: 600,
                        ..Default::default()
                    },
                    WindowGroupMemberDto {
                        kind: "external".into(),
                        hwnd: None,
                        exe_name: Some("code.exe".into()),
                        title: "workspace".into(),
                        x: 10,
                        y: 10,
                        width: 800,
                        height: 600,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            })
            .unwrap();

        assert_eq!(saved.windows.len(), 3, "expected 1 ticklite + 1 hwnd external + 1 exe/title external");
    }

    #[test]
    fn phase1a_reminders_secrets_habits_and_query_ext() {
        let mut db = Database::open_in_memory("phase1a").unwrap();
        db.ensure_default_inbox().unwrap();

        // R3: checklist reminder suppressed when completed or deleted, rebuilt on bulk set_due & remote ops
        let future_iso = (Utc::now() + Duration::days(3)).to_rfc3339();
        let past_due_iso = (Utc::now() - Duration::minutes(1)).to_rfc3339();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("rem_item".into()),
                kind: Some("task".into()),
                title: "Rem Test".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(future_iso.clone()),
                due_at: Some(future_iso.clone()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: Some(vec!["TRIGGER:PT0S".into()]),
            })
            .unwrap();
        let chk = db.add_checklist_item(&item.uid, "Step A").unwrap().unwrap();
        let chk_id = chk.checklist[0].id.clone();
        // Force a due checklist reminder row directly and verify completed checklist suppresses it in poll_due_reminders
        db.conn
            .execute(
                "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, status) VALUES (?1, ?2, ?3, 'pending')",
                params![item.uid, chk_id, past_due_iso],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE checklist_items SET completed = 1 WHERE item_uid = ?1 AND id = ?2",
                params![item.uid, chk_id],
            )
            .unwrap();
        let due_none = db.poll_due_reminders().unwrap();
        assert!(due_none.is_empty(), "completed checklist reminder must not fire");

        // Deleting checklist item clears its pending reminder_queue row
        db.conn
            .execute(
                "INSERT INTO reminder_queue(item_uid, checklist_id, trigger_at, status) VALUES (?1, ?2, ?3, 'pending')",
                params![item.uid, chk_id, future_iso],
            )
            .unwrap();
        db.delete_checklist_item(&item.uid, &chk_id).unwrap();
        let leftover_chk_rem: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM reminder_queue WHERE item_uid = ?1 AND checklist_id = ?2 AND status = 'pending'",
                params![item.uid, chk_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leftover_chk_rem, 0);

        // Bulk set_due rebuilds task-level reminder_queue
        let bulk_due = (Utc::now() + Duration::days(6)).to_rfc3339();
        db.bulk_update_items(&BulkItemActionDto {
            uids: vec![item.uid.clone()],
            action: "set_due".into(),
            due_at: Some(bulk_due.clone()),
            all_day: Some(false),
            list_uid: None,
            priority: None,
            tag: None,
        })
        .unwrap();
        let trig_after: String = db
            .conn
            .query_row(
                "SELECT trigger_at FROM reminder_queue WHERE item_uid = ?1 AND checklist_id IS NULL AND status = 'pending' LIMIT 1",
                [&item.uid],
                |r| r.get(0),
            )
            .unwrap();
        assert!(trig_after.starts_with(&bulk_due[..10]));

        // R9: snapshot export strips secrets, import & apply_remote_ops preserve local secrets & local-only keys
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.mcp.bearer_token = "local-mcp-secret".into();
        prefs.ai.api_key = "local-ai-secret".into();
        prefs.obsidian.vault_dir = "C:\\Vault".into();
        db.save_app_prefs(&prefs).unwrap();
        db.set_setting("app_lock_hash", "salt:hash").unwrap();
        db.set_setting("synced_blob_shas", "[\"abc\"]").unwrap();
        let (gz, _) = db.export_sync_snapshot_gz().unwrap();
        let mut db2 = Database::open_in_memory("phase1a-dst").unwrap();
        db2.ensure_default_inbox().unwrap();
        let mut p2 = db2.get_app_prefs().unwrap();
        p2.mcp.bearer_token = "dst-mcp".into();
        p2.ai.api_key = "dst-ai".into();
        db2.save_app_prefs(&p2).unwrap();
        db2.set_setting("app_lock_hash", "dst:lock").unwrap();
        db2.import_sync_snapshot_gz(&gz).unwrap();
        let after_imp = db2.get_app_prefs().unwrap();
        assert_eq!(after_imp.mcp.bearer_token, "dst-mcp");
        assert_eq!(after_imp.ai.api_key, "dst-ai");
        assert_eq!(db2.get_setting("app_lock_hash").unwrap().as_deref(), Some("dst:lock"));

        // apply_remote_ops preserves ai.api_key & mcp.bearer_token when incoming prefs are sanitized
        let empty_prefs = AppPrefsDto::default();
        let remote_op = SyncOp {
            op_id: "op_prefs_1".into(),
            hlc: HlcTimestamp::new(Utc::now().timestamp_millis() + 1000, 1, "peer-1"),
            entity_type: "app_setting".into(),
            entity_uid: "app_prefs_v1".into(),
            op_kind: OpKind::Upsert,
            payload_json: serde_json::json!({
                "key": "app_prefs_v1",
                "value": serde_json::to_string(&empty_prefs).unwrap(),
            }),
            payload_enc_v1: None,
        };
        db2.apply_remote_ops(&[remote_op]).unwrap();
        let after_op = db2.get_app_prefs().unwrap();
        assert_eq!(after_op.mcp.bearer_token, "dst-mcp");
        assert_eq!(after_op.ai.api_key, "dst-ai");

        // R12: UTC 21:30 +03:00 => next local calendar day (20261220)
        let utc_late = DateTime::parse_from_rfc3339("2026-12-19T21:30:00Z").unwrap();
        let msk = chrono::FixedOffset::east_opt(3 * 3600).unwrap();
        let local_date = utc_late.with_timezone(&msk).date_naive();
        assert_eq!(habit_date_stamp(local_date), 20261220);

        // R11: query_smart_view_ext include_completed returns completed tasks scoped to the active list
        let completed_item = db
            .upsert_item(UpsertItemInput {
                uid: Some("done_item".into()),
                kind: Some("task".into()),
                title: "Done Task".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.toggle_complete(&completed_item.uid).unwrap();
        let open_only = db
            .query_smart_view_ext(&SmartView::Inbox, 50, 0, Some("Europe/Moscow"), false, Some("title"), Some("asc"))
            .unwrap();
        assert!(!open_only.iter().any(|x| x.uid == "done_item"));
        let with_done = db
            .query_smart_view_ext(&SmartView::Inbox, 50, 0, Some("Europe/Moscow"), true, Some("title"), Some("asc"))
            .unwrap();
        assert!(with_done.iter().any(|x| x.uid == "done_item"));
        assert_eq!(with_done.last().unwrap().uid, "done_item");
    }

    #[test]
    fn test_merge_incoming_app_prefs_preserves_platform_ai_provider() {
        let mut local_mobile = AppPrefsDto::default();
        local_mobile.ai.provider_kind = "gemini".into();
        local_mobile.ai.model_id = "gemini-2.5-flash".into();
        local_mobile.ai.api_base_url = "https://proxy.example/v1".into();
        local_mobile.ai.api_key = "mobile-key".into();

        let mut incoming_from_desktop = AppPrefsDto::default();
        incoming_from_desktop.ai.provider_kind = "agy_cli".into();
        incoming_from_desktop.ai.model_id = "gemini-4-neon-high".into();
        incoming_from_desktop.ai.api_key.clear();

        merge_incoming_app_prefs_for_platform(&local_mobile, &mut incoming_from_desktop, true);
        assert_eq!(incoming_from_desktop.ai.provider_kind, "gemini");
        assert_eq!(incoming_from_desktop.ai.model_id, "gemini-2.5-flash");
        assert_eq!(incoming_from_desktop.ai.api_base_url, "https://proxy.example/v1");
        assert_eq!(incoming_from_desktop.ai.api_key, "mobile-key");

        // Fresh mobile with CLI default routes to desktop_relay (never drops CLI model silently)
        let local_fresh_cli = AppPrefsDto::default();
        let mut incoming_claude_cli = AppPrefsDto::default();
        incoming_claude_cli.theme = "ticktick-plum".into();
        incoming_claude_cli.ai.provider_kind = "claude_code".into();
        incoming_claude_cli.ai.model_id = "claude-opus-5-5-high".into();
        merge_incoming_app_prefs_for_platform(&local_fresh_cli, &mut incoming_claude_cli, true);
        assert_eq!(incoming_claude_cli.theme, "plum");
        assert_eq!(incoming_claude_cli.ai.provider_kind, "desktop_relay");
        assert_eq!(incoming_claude_cli.ai.model_id, "claude-opus-5-5-high");

        // Mobile explicitly set to desktop_relay keeps it across sync from Desktop
        let mut local_relay = AppPrefsDto::default();
        local_relay.ai.provider_kind = "desktop_relay".into();
        local_relay.ai.model_id = "gemini-4-neon-high".into();
        let mut incoming_desk = AppPrefsDto::default();
        incoming_desk.ai.provider_kind = "agy_cli".into();
        incoming_desk.ai.model_id = "gemini-4-carbon-high".into();
        merge_incoming_app_prefs_for_platform(&local_relay, &mut incoming_desk, true);
        assert_eq!(incoming_desk.ai.provider_kind, "desktop_relay");
        assert_eq!(incoming_desk.ai.model_id, "gemini-4-neon-high");

        // Legacy theme ID normalizes on get_app_prefs
        let db_theme = Database::open_in_memory("theme-norm").unwrap();
        db_theme.set_setting("app_prefs_v1", r#"{"theme":"ticktick-plum","language":"ru"}"#).unwrap();
        let p_norm = db_theme.get_app_prefs().unwrap();
        assert_eq!(p_norm.theme, "plum");
        assert!(p_norm.mobile_bottom_nav_labels);
        assert!(!p_norm.onboarding_completed);
        assert!(p_norm.ai.remote_relay_enabled);

        // Desktop keeps its CLI provider when mobile sends HTTP provider
        let mut local_desktop = AppPrefsDto::default();
        local_desktop.ai.provider_kind = "agy_cli".into();
        local_desktop.ai.model_id = "gemini-4-neon-high".into();
        local_desktop.ai.custom_cli_path = "C:\\bin\\custom.exe".into();
        local_desktop.ai.custom_cli_args = "--json".into();

        let mut incoming_from_mobile = AppPrefsDto::default();
        incoming_from_mobile.ai.provider_kind = "openai_compat".into();
        incoming_from_mobile.ai.model_id = "gpt-4o-mini".into();
        merge_incoming_app_prefs_for_platform(&local_desktop, &mut incoming_from_mobile, false);
        assert_eq!(incoming_from_mobile.ai.provider_kind, "agy_cli");
        assert_eq!(incoming_from_mobile.ai.model_id, "gemini-4-neon-high");
        assert_eq!(incoming_from_mobile.ai.custom_cli_path, "C:\\bin\\custom.exe");
        assert_eq!(incoming_from_mobile.ai.custom_cli_args, "--json");
    }

    #[test]
    fn test_drain_native_pending_actions_creates_sync_op() {
        let mut db = Database::open_in_memory("native-actions").unwrap();
        db.ensure_default_inbox().unwrap();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("nat_1".into()),
                kind: Some("task".into()),
                title: "Native complete test".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let before_ops: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM op_log WHERE entity_uid = ?1", [&item.uid], |r| r.get(0))
            .unwrap();
        db.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS native_pending_actions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    action TEXT NOT NULL,
                    item_uid TEXT NOT NULL,
                    payload TEXT,
                    created_at TEXT NOT NULL
                );",
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('complete', ?1, '', '2026-12-19T19:00:00Z')",
                [&item.uid],
            )
            .unwrap();
        let drained = db.drain_native_pending_actions().unwrap();
        assert_eq!(drained, 1);

        let status: String = db
            .conn
            .query_row("SELECT status FROM items WHERE uid = ?1", [&item.uid], |r| r.get(0))
            .unwrap();
        assert_eq!(status, "completed");

        let leftover: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM native_pending_actions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(leftover, 0);

        let after_ops: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM op_log WHERE entity_uid = ?1", [&item.uid], |r| r.get(0))
            .unwrap();
        assert_eq!(after_ops, before_ops + 1);

        let (op_kind, payload_raw): (String, String) = db
            .conn
            .query_row(
                "SELECT op_kind, payload_json FROM op_log WHERE entity_uid = ?1 ORDER BY seq DESC LIMIT 1",
                [&item.uid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(op_kind, "patch");
        let payload: serde_json::Value = serde_json::from_str(&payload_raw).unwrap();
        assert_eq!(payload["status"], "completed");

        // Test cancel action on an open item + mobile prefs backward-compatible deserialization
        let item2 = db
            .upsert_item(UpsertItemInput {
                uid: Some("nat_2".into()),
                kind: Some("task".into()),
                title: "Native cancel test".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('cancel', ?1, '', '2026-12-20T07:00:00Z')",
                [&item2.uid],
            )
            .unwrap();
        let drained2 = db.drain_native_pending_actions().unwrap();
        assert_eq!(drained2, 1);
        let status2: String = db
            .conn
            .query_row("SELECT status FROM items WHERE uid = ?1", [&item2.uid], |r| r.get(0))
            .unwrap();
        assert_eq!(status2, "cancelled");

        let legacy_json = r#"{"theme":"obsidian-neon","language":"ru"}"#;
        let parsed: AppPrefsDto = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.mobile_detail_style, "page");
        assert_eq!(parsed.mobile_swipes.left, vec!["tags", "none", "move"]);
        assert_eq!(parsed.mobile_swipes.right, vec!["due", "delete"]);
        assert_eq!(parsed.mobile_bottom_tabs, vec!["tasks", "calendar", "pomodoro", "habits", "search"]);
        assert_eq!(parsed.mobile_shortcuts, vec!["quick_add", "today", "focus", "search"]);
        assert!(parsed.notifications.show_description);
        assert!(parsed.notifications.show_checklist);
        assert!(parsed.notifications.show_subtasks);
        assert_eq!(parsed.notifications.quick_actions, vec!["complete", "snooze_15m", "snooze_1h"]);
    }

    #[test]
    fn test_set_item_due_clears_stale_multiday_start() {
        let mut db = Database::open_in_memory("due-stale-start").unwrap();
        db.ensure_default_inbox().unwrap();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("stale_start_1".into()),
                kind: Some("task".into()),
                title: "Overdue task".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some("2026-12-17T00:00:00+03:00".into()),
                due_at: Some("2026-12-20T21:00:00+03:00".into()),
                all_day: Some(false),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let updated = db
            .set_item_due(&item.uid, Some("2026-12-21T18:00:00+03:00"), Some(false))
            .unwrap()
            .unwrap();
        assert_eq!(updated.start_at.as_deref(), Some("2026-12-21T18:00:00+03:00"));
        assert_eq!(updated.due_at.as_deref(), Some("2026-12-21T18:00:00+03:00"));
    }

    #[test]
    fn test_set_item_due_preserves_same_day_block() {
        let mut db = Database::open_in_memory("due-same-day").unwrap();
        db.ensure_default_inbox().unwrap();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("same_day_1".into()),
                kind: Some("task".into()),
                title: "1h meeting".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some("2026-12-20T14:00:00+03:00".into()),
                due_at: Some("2026-12-20T15:00:00+03:00".into()),
                all_day: Some(false),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let updated = db
            .set_item_due(&item.uid, Some("2026-12-21T19:00:00+03:00"), Some(false))
            .unwrap()
            .unwrap();
        let st = DateTime::parse_from_rfc3339(updated.start_at.as_deref().unwrap()).unwrap();
        let du = DateTime::parse_from_rfc3339(updated.due_at.as_deref().unwrap()).unwrap();
        assert_eq!((du - st).num_minutes(), 60);
    }

    #[test]
    fn test_view_prefs_sort_subtasks_default_false() {
        let legacy = r#"{"view_mode":"list","group_by":"list","sort_by":"date","sort_dir":"asc","show_completed":false,"show_details":true,"show_subtasks":true}"#;
        let parsed: ViewPrefsDto = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.sort_subtasks);
    }

    #[test]
    fn test_drain_native_complete_preserves_recurrence() {
        let mut db = Database::open_in_memory("native-recur").unwrap();
        db.ensure_default_inbox().unwrap();
        let base_day = (Utc::now() + Duration::days(2)).date_naive();
        let base_day_str = base_day.format("%Y-%m-%d").to_string();
        let next_day_str = (base_day + Duration::days(1)).format("%Y-%m-%d").to_string();
        let start_iso = format!("{base_day_str}T09:00:00+03:00");
        let due_iso = format!("{base_day_str}T09:00:00+03:00");
        let action_created_iso = format!("{base_day_str}T09:05:00Z");
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("nat_rec_1".into()),
                kind: Some("task".into()),
                title: "Daily standup".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(start_iso),
                due_at: Some(due_iso),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: Some("FREQ=DAILY".into()),
                reminders: Some(vec!["TRIGGER:PT0S".into()]),
            })
            .unwrap();
        db.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS native_pending_actions (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    action TEXT NOT NULL,
                    item_uid TEXT NOT NULL,
                    payload TEXT,
                    created_at TEXT NOT NULL
                );",
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('complete', ?1, '', ?2)",
                [&item.uid, &action_created_iso],
            )
            .unwrap();
        let drained = db.drain_native_pending_actions().unwrap();
        assert_eq!(drained, 1);

        let (status, due_after): (String, Option<String>) = db
            .conn
            .query_row(
                "SELECT status, due_at FROM items WHERE uid = ?1",
                [&item.uid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "open", "recurring task must stay open after native complete");
        assert!(
            due_after.as_deref().unwrap_or("").starts_with(&next_day_str),
            "due_at should roll forward to {next_day_str}, got {due_after:?}"
        );
        let rem_cnt: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending'",
                [&item.uid],
                |r| r.get(0),
            )
            .unwrap();
        assert!(rem_cnt >= 1, "pending reminder must be rebuilt for next occurrence");
    }

    #[test]
    fn test_apply_remote_item_upsert_wins_by_hlc_despite_clock_skew() {
        let mut db = Database::open_in_memory("hlc-skew").unwrap();
        db.ensure_default_inbox().unwrap();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("hlc_skew_1".into()),
                kind: Some("task".into()),
                title: "Skewed clock task".into(),
                desc: None,
                content: Some("old local body".into()),
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        // Simulate PC clock skewed far into the future on updated_at while keeping HLC lower than remote
        let local_hlc_lex = db.get_entity_hlc("item", &item.uid).unwrap().unwrap();
        let local_wall: i64 = local_hlc_lex.split(':').next().unwrap().parse().unwrap();
        db.conn
            .execute(
                "UPDATE items SET updated_at = '2099-01-01T00:00:00Z' WHERE uid = ?1",
                [&item.uid],
            )
            .unwrap();

        let newer_remote = SyncOp {
            op_id: "op_remote_newer".into(),
            hlc: HlcTimestamp::new(local_wall + 5_000, 0, "android-dev"),
            entity_type: "item".into(),
            entity_uid: item.uid.clone(),
            op_kind: OpKind::Upsert,
            payload_json: serde_json::json!({
                "title": "Skewed clock task",
                "content": "fresh android body",
                "list_uid": "inbox",
                "updated_at": "2020-01-01T00:00:00Z",
            }),
            payload_enc_v1: None,
        };
        let applied = db.apply_remote_ops(&[newer_remote]).unwrap();
        assert_eq!(applied, 1);
        let det = db.get_item_detail(&item.uid).unwrap().unwrap();
        assert_eq!(det.content.as_deref(), Some("fresh android body"));

        // Stale remote op with futuristic wall-clock updated_at must be rejected by HLC
        let stale_remote = SyncOp {
            op_id: "op_remote_stale".into(),
            hlc: HlcTimestamp::new(local_wall + 1_000, 0, "other-dev"),
            entity_type: "item".into(),
            entity_uid: item.uid.clone(),
            op_kind: OpKind::Upsert,
            payload_json: serde_json::json!({
                "title": "Skewed clock task",
                "content": "stale body must lose",
                "list_uid": "inbox",
                "updated_at": "2150-01-01T00:00:00Z",
            }),
            payload_enc_v1: None,
        };
        let applied_stale = db.apply_remote_ops(&[stale_remote]).unwrap();
        assert_eq!(applied_stale, 0);
        let det_after = db.get_item_detail(&item.uid).unwrap().unwrap();
        assert_eq!(det_after.content.as_deref(), Some("fresh android body"));
    }

    #[test]
    fn test_apply_remote_item_upsert_not_blocked_by_checklist_updated_at() {
        let mut db = Database::open_in_memory("hlc-chk").unwrap();
        db.ensure_default_inbox().unwrap();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("hlc_chk_1".into()),
                kind: Some("task".into()),
                title: "Checklist race".into(),
                desc: None,
                content: Some("initial".into()),
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let item_hlc_lex = db.get_entity_hlc("item", &item.uid).unwrap().unwrap();
        let item_wall: i64 = item_hlc_lex.split(':').next().unwrap().parse().unwrap();

        // Checklist mutation bumps items.updated_at without bumping ("item", uid) HLC
        db.set_checklist(
            &item.uid,
            &[ChecklistItem {
                id: "c1".into(),
                title: "step 1".into(),
                completed: true,
                sort_order: 0,
                completed_at: None,
                reminder_at: None,
            }],
        )
        .unwrap();
        db.conn
            .execute(
                "UPDATE items SET updated_at = '2099-12-31T23:59:59Z' WHERE uid = ?1",
                [&item.uid],
            )
            .unwrap();

        let remote_edit = SyncOp {
            op_id: "op_remote_content".into(),
            hlc: HlcTimestamp::new(item_wall + 10, 0, "android-dev"),
            entity_type: "item".into(),
            entity_uid: item.uid.clone(),
            op_kind: OpKind::Upsert,
            payload_json: serde_json::json!({
                "title": "Checklist race",
                "content": "updated from phone",
                "list_uid": "inbox",
                "updated_at": "2024-01-01T00:00:00Z",
            }),
            payload_enc_v1: None,
        };
        assert_eq!(db.apply_remote_ops(&[remote_edit]).unwrap(), 1);
        let det = db.get_item_detail(&item.uid).unwrap().unwrap();
        assert_eq!(det.content.as_deref(), Some("updated from phone"));
        assert_eq!(det.checklist.len(), 1);
        assert!(det.checklist[0].completed);
    }

    #[test]
    fn test_reminders_anchor_to_start_at_for_duration_block() {
        let mut db = Database::open_in_memory("test-rem-anchor").unwrap();
        db.ensure_default_inbox().unwrap();
        let start_dt = Utc::now() + Duration::hours(2);
        let due_dt = start_dt + Duration::hours(1);
        let expected_on_time = Database::fmt_utc_z(start_dt);
        let expected_minus_10m = Database::fmt_utc_z(start_dt - Duration::minutes(10));

        let block_item = db
            .upsert_item(UpsertItemInput {
                uid: Some("rem_anchor_block".into()),
                kind: Some("task".into()),
                title: "Duration block task".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(start_dt.to_rfc3339()),
                due_at: Some(due_dt.to_rfc3339()),
                all_day: Some(false),
                timezone: Some("UTC".into()),
                repeat_rrule: None,
                reminders: Some(vec!["TRIGGER:PT0S".into(), "TRIGGER:-PT10M".into()]),
            })
            .unwrap();

        let mut stmt = db
            .conn
            .prepare("SELECT trigger_at FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending' ORDER BY trigger_at ASC")
            .unwrap();
        let triggers: Vec<String> = stmt
            .query_map([&block_item.uid], |r| r.get(0))
            .unwrap()
            .collect::<std::result::Result<Vec<_>, _>>()
            .unwrap();
        drop(stmt);
        assert_eq!(triggers.len(), 2);
        assert!(triggers.iter().all(|t| t.ends_with('Z')));
        assert_eq!(triggers[0], expected_minus_10m);
        assert_eq!(triggers[1], expected_on_time);

        // Fallback to due_at when start_at is None
        let single_due_dt = Utc::now() + Duration::hours(4);
        let single_item = db
            .upsert_item(UpsertItemInput {
                uid: Some("rem_anchor_due".into()),
                kind: Some("task".into()),
                title: "No start task".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(single_due_dt.to_rfc3339()),
                all_day: Some(false),
                timezone: Some("UTC".into()),
                repeat_rrule: None,
                reminders: Some(vec!["TRIGGER:PT0S".into()]),
            })
            .unwrap();
        let fallback_trigger: String = db
            .conn
            .query_row(
                "SELECT trigger_at FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending'",
                [&single_item.uid],
                |r| r.get(0),
            )
            .unwrap();
        assert!(fallback_trigger.ends_with('Z'));
        assert_eq!(fallback_trigger, Database::fmt_utc_z(single_due_dt));
    }

    #[test]
    fn test_today_include_completed_excludes_historical_completed_and_matches_sidebar_count() {
        let mut db = Database::open_in_memory("today-completed-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let tz = parse_tz(Some("Europe/Moscow"));
        let local_today = Utc::now().with_timezone(&tz).date_naive();
        let today_mid = from_civil_in_tz(local_today, NaiveTime::from_hms_opt(12, 0, 0).unwrap(), tz);
        let old_day = from_civil_in_tz(local_today - Duration::days(10), NaiveTime::from_hms_opt(12, 0, 0).unwrap(), tz);
        let yest_day = from_civil_in_tz(local_today - Duration::days(1), NaiveTime::from_hms_opt(12, 0, 0).unwrap(), tz);

        let mk = |db: &mut Database, uid: &str, title: &str, due: DateTime<Utc>| {
            db.upsert_item(UpsertItemInput {
                uid: Some(uid.into()),
                kind: Some("task".into()),
                title: title.into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(due.to_rfc3339()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap()
        };

        mk(&mut db, "open_today", "Open today", today_mid);
        mk(&mut db, "open_overdue", "Open overdue", yest_day);
        mk(&mut db, "done_today_due", "Done today due", today_mid);
        mk(&mut db, "done_old", "Done old", old_day);
        mk(&mut db, "done_today_comp_old_due", "Done today comp old due", old_day);

        db.conn.execute(
            "UPDATE items SET status = 'completed', completed_at = ?1 WHERE uid = 'done_today_due'",
            params![today_mid.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)],
        ).unwrap();
        db.conn.execute(
            "UPDATE items SET status = 'completed', completed_at = ?1 WHERE uid = 'done_old'",
            params![old_day.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)],
        ).unwrap();
        db.conn.execute(
            "UPDATE items SET status = 'completed', completed_at = ?1 WHERE uid = 'done_today_comp_old_due'",
            params![today_mid.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)],
        ).unwrap();

        let counts = db.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        let open_rows = db
            .query_smart_view_ext(&SmartView::Today, 200, 0, Some("Europe/Moscow"), false, None, None)
            .unwrap();
        assert_eq!(counts.today, 2);
        assert_eq!(open_rows.len() as i64, counts.today);

        let with_done = db
            .query_smart_view_ext(&SmartView::Today, 200, 0, Some("Europe/Moscow"), true, None, None)
            .unwrap();
        let ids: Vec<&str> = with_done.iter().map(|i| i.uid.as_str()).collect();
        assert!(ids.contains(&"open_today"));
        assert!(ids.contains(&"open_overdue"));
        assert!(ids.contains(&"done_today_due"));
        assert!(ids.contains(&"done_today_comp_old_due"));
        assert!(!ids.contains(&"done_old"), "historical completed tasks must not leak into Today");
    }

    #[test]
    fn test_checklist_edit_and_reorder_persists_and_syncs() {
        let mut db = Database::open_in_memory("chk-edit-reorder-test").unwrap();
        db.ensure_default_inbox().unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("chk_parent".into()),
            kind: Some("task".into()),
            title: "Checklist Parent".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        let d1 = db.add_checklist_item("chk_parent", "First").unwrap().unwrap();
        let d2 = db.add_checklist_item("chk_parent", "Second").unwrap().unwrap();
        let id1 = d1.checklist[0].id.clone();
        let id2 = d2.checklist[1].id.clone();

        let edited = db
            .update_checklist_item_title("chk_parent", &id1, "First Updated https://example.com")
            .unwrap()
            .unwrap();
        assert_eq!(edited.checklist[0].title, "First Updated https://example.com");

        let reordered = db
            .reorder_checklist_items("chk_parent", &[id2.clone(), id1.clone()])
            .unwrap()
            .unwrap();
        assert_eq!(reordered.checklist[0].id, id2);
        assert_eq!(reordered.checklist[1].id, id1);
        assert_eq!(reordered.checklist[0].sort_order, 0);
        assert_eq!(reordered.checklist[1].sort_order, 512);

        let ops: Vec<SyncOp> = db.pending_ops(50).unwrap().into_iter().map(|(_, o)| o).collect();
        assert!(ops.iter().any(|o| o.entity_type == "checklist_item" && o.entity_uid == id1));
        assert!(ops.iter().any(|o| o.entity_type == "checklist_replace" && o.entity_uid == "chk_parent"));

        let mut peer = Database::open_in_memory("chk-peer").unwrap();
        peer.ensure_default_inbox().unwrap();
        peer.apply_remote_ops(&ops).unwrap();
        let peer_det = peer.get_item_detail("chk_parent").unwrap().unwrap();
        assert_eq!(peer_det.checklist.len(), 2);
        assert_eq!(peer_det.checklist[0].id, id2);
        assert_eq!(peer_det.checklist[1].title, "First Updated https://example.com");
    }

    #[test]
    fn test_app_prefs_v030_roundtrip() {
        let mut db = Database::open_in_memory("prefs-v030-test").unwrap();
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.mobile_quick_ball_opacity = 65;
        prefs.calendar_hour_height = 72;
        prefs.custom_theme_profiles = vec![CustomThemeProfileDto {
            id: "prof-1".into(),
            name: "Midnight Teal".into(),
            base_theme: "obsidian-neon".into(),
            accent: Some("#14b8a6".into()),
            background: Some("#0b1220".into()),
            foreground: Some("#e2e8f0".into()),
            created_at: "2026-12-22T10:00:00Z".into(),
            updated_at: "2026-12-22T10:00:00Z".into(),
        }];
        prefs.active_custom_profile_id = Some("prof-1".into());
        db.save_app_prefs(&prefs).unwrap();

        let loaded = db.get_app_prefs().unwrap();
        assert_eq!(loaded.mobile_quick_ball_opacity, 65);
        assert_eq!(loaded.calendar_hour_height, 72);
        assert_eq!(loaded.custom_theme_profiles.len(), 1);
        assert_eq!(loaded.custom_theme_profiles[0].name, "Midnight Teal");
        assert_eq!(loaded.active_custom_profile_id.as_deref(), Some("prof-1"));
    }

    #[test]
    fn test_app_prefs_v040_roundtrip() {
        let mut db = Database::open_in_memory("prefs-v040-test").unwrap();
        let mut prefs = db.get_app_prefs().unwrap();
        assert!(!prefs.show_title_links);
        assert_eq!(prefs.ui_font, "default");
        assert!(prefs.cascade_parent_changes);
        assert!(prefs.haptic_enabled);
        assert_eq!(prefs.haptic_intensity, "medium");
        assert!(prefs.auto_check_updates);

        prefs.show_title_links = true;
        prefs.ui_font = "inter".into();
        prefs.cascade_parent_changes = false;
        prefs.haptic_enabled = false;
        prefs.haptic_intensity = "strong".into();
        prefs.auto_check_updates = false;
        prefs.ai.cli_proxy_url = Some("http://127.0.0.1:7890".into());
        db.save_app_prefs(&prefs).unwrap();

        let loaded = db.get_app_prefs().unwrap();
        assert!(loaded.show_title_links);
        assert_eq!(loaded.ui_font, "inter");
        assert!(!loaded.cascade_parent_changes);
        assert!(!loaded.haptic_enabled);
        assert_eq!(loaded.haptic_intensity, "strong");
        assert!(!loaded.auto_check_updates);
        assert_eq!(loaded.ai.cli_proxy_url.as_deref(), Some("http://127.0.0.1:7890"));
    }

    #[test]
    fn test_subtask_recursive_list_inheritance_bl112() {
        let mut db = Database::open_in_memory("bl112-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let work = db.create_list("Work", Some("#3b82f6"), Some("task")).unwrap();
        let personal = db.create_list("Personal", Some("#22c55e"), Some("task")).unwrap();

        let parent = db
            .upsert_item(UpsertItemInput {
                uid: Some("p1".into()),
                kind: Some("task".into()),
                title: "Parent".into(),
                desc: None,
                content: None,
                list_uid: work.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        // Standalone child created in Inbox, then reparented under Work parent
        let child = db
            .upsert_item(UpsertItemInput {
                uid: Some("c1".into()),
                kind: Some("task".into()),
                title: "Child".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let grand = db.create_subtask(&child.uid, "Grandchild").unwrap();
        assert_eq!(grand.list_uid, "inbox");

        db.link_parent_item(&child.uid, Some(&parent.uid)).unwrap();
        assert_eq!(db.get_item_detail(&child.uid).unwrap().unwrap().list_uid, work.uid);
        assert_eq!(db.get_item_detail(&grand.uid).unwrap().unwrap().list_uid, work.uid);

        // Moving parent moves entire subtree recursively
        db.move_item_to_list(&parent.uid, &personal.uid).unwrap();
        assert_eq!(db.get_item_detail(&child.uid).unwrap().unwrap().list_uid, personal.uid);
        assert_eq!(db.get_item_detail(&grand.uid).unwrap().unwrap().list_uid, personal.uid);

        // Creating subtask directly via upsert_item with mismatched list_uid inherits parent list
        let sub2 = db
            .upsert_item(UpsertItemInput {
                uid: Some("c2".into()),
                kind: Some("task".into()),
                title: "Child 2".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: Some(parent.uid.clone()),
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        assert_eq!(sub2.list_uid, personal.uid);
    }

    #[test]
    fn test_cascade_parent_changes_bl125_enabled_and_disabled() {
        let mut db = Database::open_in_memory("bl125-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let today = Utc::now().to_rfc3339();
        let tomorrow = (Utc::now() + Duration::days(1)).to_rfc3339();

        let parent = db
            .upsert_item(UpsertItemInput {
                uid: Some("cp1".into()),
                kind: Some("task".into()),
                title: "Parent".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(today.clone()),
                all_day: Some(false),
                timezone: Some("UTC".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let child = db.create_subtask(&parent.uid, "Child").unwrap();
        let grand = db.create_subtask(&child.uid, "Grandchild").unwrap();

        // Default: cascade_parent_changes = true
        db.set_item_due(&parent.uid, Some(&tomorrow), Some(false)).unwrap();
        assert_eq!(db.get_item_detail(&child.uid).unwrap().unwrap().due_at.as_deref(), Some(tomorrow.as_str()));
        assert_eq!(db.get_item_detail(&grand.uid).unwrap().unwrap().due_at.as_deref(), Some(tomorrow.as_str()));

        // Clearing parent due clears open descendants
        db.set_item_due(&parent.uid, None, Some(false)).unwrap();
        assert!(db.get_item_detail(&child.uid).unwrap().unwrap().due_at.is_none());
        assert!(db.get_item_detail(&grand.uid).unwrap().unwrap().due_at.is_none());

        // Completing parent cascades and returns cascaded UIDs for Undo batch
        let (_, cascaded) = db.toggle_complete_with_cascade(&parent.uid).unwrap();
        assert_eq!(cascaded.len(), 2);
        assert_eq!(db.get_item_detail(&child.uid).unwrap().unwrap().status, "completed");
        assert_eq!(db.get_item_detail(&grand.uid).unwrap().unwrap().status, "completed");

        // Undo batch reopens parent + descendants cleanly
        let mut undo_batch = vec![parent.uid.clone()];
        undo_batch.extend(cascaded);
        let reopened = db.reopen_items_batch(&undo_batch).unwrap();
        assert_eq!(reopened, 3);
        assert_eq!(db.get_item_detail(&parent.uid).unwrap().unwrap().status, "open");
        assert_eq!(db.get_item_detail(&child.uid).unwrap().unwrap().status, "open");

        // Independent mode: cascade_parent_changes = false
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.cascade_parent_changes = false;
        db.save_app_prefs(&prefs).unwrap();

        db.set_item_due(&parent.uid, Some(&today), Some(false)).unwrap();
        assert!(db.get_item_detail(&child.uid).unwrap().unwrap().due_at.is_none());

        let (_, cascaded_off) = db.toggle_complete_with_cascade(&parent.uid).unwrap();
        assert!(cascaded_off.is_empty());
        assert_eq!(db.get_item_detail(&child.uid).unwrap().unwrap().status, "open");
    }

    #[test]
    fn test_checklist_reminder_writes_canonical_utc_z_bl120() {
        let mut db = Database::open_in_memory("bl120-chk-z").unwrap();
        db.ensure_default_inbox().unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("t-chk-z".into()),
            kind: Some("task".into()),
            title: "Checklist Reminder".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        let det = db.add_checklist_item("t-chk-z", "Call").unwrap().unwrap();
        let cid = det.checklist[0].id.clone();
        let future_plus_offset = (Utc::now() + Duration::hours(2)).to_rfc3339();
        assert!(future_plus_offset.ends_with("+00:00"));
        db.set_checklist_reminder("t-chk-z", &cid, Some(&future_plus_offset)).unwrap();
        let trig: String = db
            .conn
            .query_row(
                "SELECT trigger_at FROM reminder_queue WHERE item_uid = 't-chk-z' AND checklist_id = ?1 AND status = 'pending'",
                [&cid],
                |r| r.get(0),
            )
            .unwrap();
        assert!(trig.ends_with('Z'), "trigger_at must end with canonical Z, got {trig}");
    }

    #[test]
    fn test_seed_demo_database_isolated_bl109() {
        let mut real_db = Database::open_in_memory("real").unwrap();
        real_db.ensure_default_inbox().unwrap();
        real_db.upsert_item(UpsertItemInput {
            uid: Some("secret-1".into()),
            kind: Some("task".into()),
            title: "Private real task".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();

        let mut demo_db = Database::open_in_memory("demo").unwrap();
        demo_db.seed_demo_database().unwrap();

        let demo_counts = demo_db.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        assert!(demo_counts.lists.len() >= 4);
        assert!(demo_counts.today >= 3);
        let habits = demo_db.list_habits().unwrap();
        assert!(habits.len() >= 3);
        let (_, focus_mins, _, _) = demo_db.get_focus_totals().unwrap();
        assert!(focus_mins >= 200);

        // Real DB remains completely untouched
        let real_det = real_db.get_item_detail("secret-1").unwrap();
        assert!(real_det.is_some());
        assert!(demo_db.get_item_detail("secret-1").unwrap().is_none());
    }

    #[test]
    fn test_reorder_item_persists_sort_order_and_reparents_bl138() {
        let mut db = Database::open_in_memory("bl138-reorder").unwrap();
        db.ensure_default_inbox().unwrap();
        let l2 = db.create_list("Project X", Some("#3b82f6"), Some("task")).unwrap();
        let t1 = db.upsert_item(UpsertItemInput {
            uid: Some("t1".into()),
            kind: Some("task".into()),
            title: "First".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        let t2 = db.upsert_item(UpsertItemInput {
            uid: Some("t2".into()),
            kind: Some("task".into()),
            title: "Second".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        let child = db.create_subtask(&t2.uid, "Child of t2").unwrap();

        let ok = db.reorder_item(&t1.uid, 4242, None, None).unwrap();
        assert!(ok);
        assert_eq!(db.get_item_detail(&t1.uid).unwrap().unwrap().sort_order.as_deref(), Some("4242"));

        // Cycle prevention: cannot move t2 under its own descendant
        assert!(db.reorder_item(&t2.uid, 5000, None, Some(Some(&child.uid))).is_err());

        // Cross-list reorder propagates list_uid to descendants
        let ok2 = db.reorder_item(&t2.uid, 100, Some(&l2.uid), Some(None)).unwrap();
        assert!(ok2);
        assert_eq!(db.get_item_detail(&t2.uid).unwrap().unwrap().list_uid, l2.uid);
        assert_eq!(db.get_item_detail(&child.uid).unwrap().unwrap().list_uid, l2.uid);
        assert_eq!(db.get_item_detail(&t2.uid).unwrap().unwrap().sort_order.as_deref(), Some("100"));

        // op_log recorded sort_order patch
        let op_count: i64 = db.conn.query_row(
            "SELECT COUNT(*) FROM op_log WHERE entity_type = 'item' AND entity_uid = 't1' AND payload_json LIKE '%4242%'",
            [],
            |r| r.get(0),
        ).unwrap();
        assert!(op_count >= 1);
    }

    #[test]
    fn bl157_offline_disjoint_patch_and_upsert_convergence() {
        let mut dev_a = Database::open_in_memory("dev-a-157").unwrap();
        let mut dev_b = Database::open_in_memory("dev-b-157").unwrap();
        dev_a.ensure_default_inbox().unwrap();
        dev_b.ensure_default_inbox().unwrap();

        // Seed shared base task
        dev_a.upsert_item(UpsertItemInput {
            uid: Some("conv-1".into()),
            kind: Some("task".into()),
            title: "Original title".into(),
            desc: None,
            content: Some("Body".into()),
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: Some(false),
            timezone: Some("UTC".into()),
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        let base_ops: Vec<SyncOp> = dev_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        dev_a.mark_ops_synced(i64::MAX).unwrap();
        dev_b.apply_remote_ops(&base_ops).unwrap();

        // Offline concurrent edits: A edits title/core (older HLC), B patches priority & tags (newer HLC)
        dev_a.upsert_item(UpsertItemInput {
            uid: Some("conv-1".into()),
            kind: Some("task".into()),
            title: "Edited title on A".into(),
            desc: None,
            content: Some("Body A".into()),
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: Some(false),
            timezone: Some("UTC".into()),
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        let p_hlc = dev_b.next_hlc();
        {
            let tx = dev_b.conn.transaction().unwrap();
            tx.execute(
                "UPDATE items SET priority = ?2 WHERE uid = ?1",
                params!["conv-1", priority_to_int("high")],
            ).unwrap();
            Database::append_op_tx(
                &tx,
                &p_hlc,
                "item",
                "conv-1",
                OpKind::Patch,
                &serde_json::json!({ "priority": "high" }),
            ).unwrap();
            tx.commit().unwrap();
        }
        dev_b.persist_hlc().unwrap();
        dev_b.set_item_tags("conv-1", vec!["sync".into()]).unwrap();

        let ops_a: Vec<SyncOp> = dev_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        let ops_b: Vec<SyncOp> = dev_b.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();

        // Cross-apply: both replicas must keep title="Edited title on A", priority="high", tags=["sync"]
        dev_a.apply_remote_ops(&ops_b).unwrap();
        dev_b.apply_remote_ops(&ops_a).unwrap();

        let da = dev_a.get_item_detail("conv-1").unwrap().unwrap();
        let db_det = dev_b.get_item_detail("conv-1").unwrap().unwrap();
        assert_eq!(da.title, "Edited title on A");
        assert_eq!(db_det.title, "Edited title on A");
        assert_eq!(da.priority, "high");
        assert_eq!(db_det.priority, "high");
        assert_eq!(da.tags, vec!["sync".to_string()]);
        assert_eq!(db_det.tags, vec!["sync".to_string()]);
        // Content SHA-256 recomputed on B after core upsert replay
        let sha_b: Option<String> = dev_b
            .conn
            .query_row("SELECT content_sha256 FROM items WHERE uid = 'conv-1'", [], |r| r.get(0))
            .unwrap();
        assert!(sha_b.is_some());
    }

    #[test]
    fn bl159_drain_native_pending_actions_recurrence_and_cancel() {
        let mut db = Database::open_in_memory("bl159-native").unwrap();
        db.ensure_default_inbox().unwrap();
        let due = (Utc::now() + Duration::days(1)).to_rfc3339();
        db.upsert_item(UpsertItemInput {
            uid: Some("rec-159".into()),
            kind: Some("task".into()),
            title: "Daily habit task".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: None,
            due_at: Some(due.clone()),
            all_day: Some(false),
            timezone: Some("UTC".into()),
            repeat_rrule: Some("RRULE:FREQ=DAILY".into()),
            reminders: Some(vec!["PT0M".into()]),
        }).unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("can-159".into()),
            kind: Some("task".into()),
            title: "Cancel me".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        db.mark_ops_synced(i64::MAX).unwrap();

        db.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS native_pending_actions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                action TEXT NOT NULL,
                item_uid TEXT NOT NULL,
                payload TEXT,
                created_at TEXT NOT NULL
            );",
        ).unwrap();
        let now_s = Utc::now().to_rfc3339();
        db.conn.execute(
            "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('complete', 'rec-159', NULL, ?1)",
            [&now_s],
        ).unwrap();
        db.conn.execute(
            "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('cancel', 'can-159', NULL, ?1)",
            [&now_s],
        ).unwrap();

        let processed = db.drain_native_pending_actions().unwrap();
        assert_eq!(processed, 2);

        // Recurring task rolled forward (still open, due_at advanced)
        let rec = db.get_item_detail("rec-159").unwrap().unwrap();
        assert_eq!(rec.status, "open");
        assert_ne!(rec.due_at.as_deref(), Some(due.as_str()));

        // Cancel action updated status + wrote op_log entry
        let can = db.get_item_detail("can-159").unwrap().unwrap();
        assert_eq!(can.status, "cancelled");
        let ops = db.pending_ops(50).unwrap();
        assert!(ops.iter().any(|(_, op)| op.entity_uid == "rec-159"));
        assert!(ops.iter().any(|(_, op)| op.entity_uid == "can-159"));
        let leftover: i64 = db.conn.query_row("SELECT COUNT(*) FROM native_pending_actions", [], |r| r.get(0)).unwrap();
        assert_eq!(leftover, 0);
    }

    #[test]
    fn bl159_drain_native_pending_actions_defers_until_item_synced() {
        let mut db = Database::open_in_memory("bl159-defer").unwrap();
        db.ensure_default_inbox().unwrap();
        db.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS native_pending_actions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                action TEXT NOT NULL,
                item_uid TEXT NOT NULL,
                payload TEXT,
                created_at TEXT NOT NULL
            );",
        ).unwrap();
        let now_s = Utc::now().to_rfc3339();
        db.conn.execute(
            "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('complete', 'future-pc-159', NULL, ?1)",
            [&now_s],
        ).unwrap();
        let old_s = (Utc::now() - Duration::days(10)).to_rfc3339();
        db.conn.execute(
            "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('complete', 'stale-missing-159', NULL, ?1)",
            [&old_s],
        ).unwrap();

        // First drain before sync arrives: fresh action stays queued, >7d stale orphan is cleaned.
        let processed1 = db.drain_native_pending_actions().unwrap();
        assert_eq!(processed1, 0);
        let remaining: Vec<String> = {
            let mut stmt = db.conn.prepare("SELECT item_uid FROM native_pending_actions ORDER BY id ASC").unwrap();
            stmt.query_map([], |r| r.get(0)).unwrap().collect::<std::result::Result<Vec<_>, _>>().unwrap()
        };
        assert_eq!(remaining, vec!["future-pc-159".to_string()]);

        // Now sync delivers the recurring item.
        let due = (Utc::now() + Duration::days(1)).to_rfc3339();
        db.upsert_item(UpsertItemInput {
            uid: Some("future-pc-159".into()),
            kind: Some("task".into()),
            title: "PC created recurring".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("low".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: None,
            due_at: Some(due.clone()),
            all_day: Some(false),
            timezone: Some("UTC".into()),
            repeat_rrule: Some("RRULE:FREQ=DAILY".into()),
            reminders: Some(vec!["PT0M".into()]),
        }).unwrap();
        db.mark_ops_synced(i64::MAX).unwrap();

        // Post-sync drain processes it, rolls due_at forward, writes op_log, and clears queue.
        let processed2 = db.drain_native_pending_actions().unwrap();
        assert_eq!(processed2, 1);
        let item = db.get_item_detail("future-pc-159").unwrap().unwrap();
        assert_eq!(item.status, "open");
        assert_ne!(item.due_at.as_deref(), Some(due.as_str()));
        let leftover: i64 = db.conn.query_row("SELECT COUNT(*) FROM native_pending_actions", [], |r| r.get(0)).unwrap();
        assert_eq!(leftover, 0);
        let ops = db.pending_ops(20).unwrap();
        assert!(ops.iter().any(|(_, op)| op.entity_uid == "future-pc-159"));

        // Corrupt created_at on missing item is cleaned as stale; deferred cancel on completed item is a no-op.
        db.conn.execute(
            "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('complete', 'corrupt-ts-159', NULL, 'not-a-date')",
            [],
        ).unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("done-159".into()),
            kind: Some("task".into()),
            title: "Already done".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        db.toggle_complete("done-159").unwrap();
        db.mark_ops_synced(i64::MAX).unwrap();
        db.conn.execute(
            "INSERT INTO native_pending_actions(action, item_uid, payload, created_at) VALUES ('cancel', 'done-159', NULL, ?1)",
            [&now_s],
        ).unwrap();
        let processed3 = db.drain_native_pending_actions().unwrap();
        assert_eq!(processed3, 0);
        assert_eq!(db.get_item_detail("done-159").unwrap().unwrap().status, "completed");
        let leftover2: i64 = db.conn.query_row("SELECT COUNT(*) FROM native_pending_actions", [], |r| r.get(0)).unwrap();
        assert_eq!(leftover2, 0);
        assert!(db.pending_ops(10).unwrap().is_empty());

        // Re-running drain on an empty queue never double-rolls the recurring task.
        let processed4 = db.drain_native_pending_actions().unwrap();
        assert_eq!(processed4, 0);
        assert_eq!(db.get_item_detail("future-pc-159").unwrap().unwrap().due_at, item.due_at);
    }

    #[test]
    fn bl160_peer_replay_reorder_attachment_delete_and_ai_rollback() {
        let tmp = std::env::temp_dir().join(format!("ticklite_bl160_{}", Uuid::now_v7().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut peer_a = Database::open_in_memory("peer-a-160").unwrap();
        let mut peer_b = Database::open_in_memory("peer-b-160").unwrap();
        peer_a.ensure_default_inbox().unwrap();
        peer_b.ensure_default_inbox().unwrap();

        peer_a.upsert_item(UpsertItemInput {
            uid: Some("t-160".into()),
            kind: Some("task".into()),
            title: "Sync me".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        peer_a.reorder_item("t-160", 777, None, None).unwrap();
        let det_att = peer_a.attach_bytes_to_item("t-160", "note.txt", b"hello-160", &tmp).unwrap().unwrap();
        let att_id = det_att.attachments[0].id.clone();

        let ops1: Vec<SyncOp> = peer_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        peer_a.mark_ops_synced(i64::MAX).unwrap();
        peer_b.apply_remote_ops(&ops1).unwrap();
        assert_eq!(peer_b.get_item_detail("t-160").unwrap().unwrap().sort_order.as_deref(), Some("777"));
        assert_eq!(peer_b.get_item_detail("t-160").unwrap().unwrap().attachments.len(), 1);

        // Delete attachment on A -> replay on B removes it
        peer_a.delete_attachment("t-160", &att_id, &tmp).unwrap();
        let ops2: Vec<SyncOp> = peer_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        peer_a.mark_ops_synced(i64::MAX).unwrap();
        peer_b.apply_remote_ops(&ops2).unwrap();
        assert!(peer_b.get_item_detail("t-160").unwrap().unwrap().attachments.is_empty());

        // AI changeset creates a task & list -> rollback emits compensating op_log tombstones replayed on B
        let cs = AiChangeSetDto {
            summary: "Create AI task".into(),
            ops: vec![AiProposalOpDto {
                op: "create_task".into(),
                title: Some("AI Ephemeral".into()),
                list_uid: Some("inbox".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let applied = crate::ai::apply_changeset(&mut peer_a, Some("run-160"), "test", "m", None, "go", &cs).unwrap();
        let ai_task_uid = applied.affected_uids[0].clone();
        let ops3: Vec<SyncOp> = peer_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        peer_a.mark_ops_synced(i64::MAX).unwrap();
        peer_b.apply_remote_ops(&ops3).unwrap();
        assert!(peer_b.get_item_detail(&ai_task_uid).unwrap().is_some());

        crate::ai::rollback_agent_run(&mut peer_a, "run-160").unwrap();
        assert!(peer_a.get_item_detail(&ai_task_uid).unwrap().is_none());
        let ops4: Vec<SyncOp> = peer_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        peer_b.apply_remote_ops(&ops4).unwrap();
        assert!(peer_b.get_item_detail(&ai_task_uid).unwrap().is_none(), "rollback tombstone must remove AI-created task on peer B");

        // Replaying older ops3 after hard_delete tombstone must NOT resurrect ai_task_uid
        peer_b.apply_remote_ops(&ops3).unwrap();
        assert!(peer_b.get_item_detail(&ai_task_uid).unwrap().is_none(), "stale upsert must never resurrect hard-deleted item");

        // Regression test: AI rollback of completed->open item must emit status Patch with HLC > Upsert HLC
        peer_a.upsert_item(UpsertItemInput {
            uid: Some("done-160".into()),
            kind: Some("task".into()),
            title: "Completed before AI".into(),
            desc: None,
            content: Some("Done".into()),
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        peer_a.toggle_complete("done-160").unwrap();
        let init_ops: Vec<SyncOp> = peer_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        peer_a.mark_ops_synced(i64::MAX).unwrap();
        peer_b.apply_remote_ops(&init_ops).unwrap();
        assert_eq!(peer_b.get_item_detail("done-160").unwrap().unwrap().status, "completed");

        let cs_reopen = AiChangeSetDto {
            summary: "Reopen task".into(),
            ops: vec![AiProposalOpDto {
                op: "reopen_task".into(),
                uid: Some("done-160".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        crate::ai::apply_changeset(&mut peer_a, Some("run-160-b"), "test", "m", None, "reopen", &cs_reopen).unwrap();
        let reopen_ops: Vec<SyncOp> = peer_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        peer_a.mark_ops_synced(i64::MAX).unwrap();
        peer_b.apply_remote_ops(&reopen_ops).unwrap();
        assert_eq!(peer_b.get_item_detail("done-160").unwrap().unwrap().status, "open");

        crate::ai::rollback_agent_run(&mut peer_a, "run-160-b").unwrap();
        assert_eq!(peer_a.get_item_detail("done-160").unwrap().unwrap().status, "completed");
        let rb_ops: Vec<SyncOp> = peer_a.pending_ops(50).unwrap().into_iter().map(|(_, op)| op).collect();
        peer_b.apply_remote_ops(&rb_ops).unwrap();
        assert_eq!(peer_b.get_item_detail("done-160").unwrap().unwrap().status, "completed", "peer B must converge to completed after rollback");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bl161_non_schedule_edit_preserves_fired_and_snoozed_reminders() {
        let mut db = Database::open_in_memory("bl161-rem").unwrap();
        db.ensure_default_inbox().unwrap();
        let future_due = (Utc::now() + Duration::hours(3)).to_rfc3339();
        let future_snooze = (Utc::now() + Duration::hours(1)).to_rfc3339();
        db.upsert_item(UpsertItemInput {
            uid: Some("rem-161".into()),
            kind: Some("task".into()),
            title: "Meeting".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("medium".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: None,
            due_at: Some(future_due.clone()),
            all_day: Some(false),
            timezone: Some("UTC".into()),
            repeat_rrule: None,
            reminders: Some(vec!["PT0M".into()]),
        }).unwrap();

        // Mark existing reminder as fired + snoozed
        db.conn.execute(
            "UPDATE reminder_queue SET status = 'fired', snoozed_until = ?1 WHERE item_uid = 'rem-161'",
            [&future_snooze],
        ).unwrap();

        // Non-schedule edit (title change only) must NOT reset fired reminder or wipe snoozed_until
        db.upsert_item(UpsertItemInput {
            uid: Some("rem-161".into()),
            kind: Some("task".into()),
            title: "Meeting (Updated Title)".into(),
            desc: Some("Notes".into()),
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("high".into()),
            pinned: Some(true),
            tags: vec!["work".into()],
            start_at: None,
            due_at: Some(future_due),
            all_day: Some(false),
            timezone: Some("UTC".into()),
            repeat_rrule: None,
            reminders: Some(vec!["PT0M".into()]),
        }).unwrap();

        let (st, snz): (String, Option<String>) = db
            .conn
            .query_row(
                "SELECT status, snoozed_until FROM reminder_queue WHERE item_uid = 'rem-161'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(st, "fired");
        assert_eq!(snz.as_deref(), Some(future_snooze.as_str()));

        let pending_cnt: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM reminder_queue WHERE item_uid = 'rem-161' AND status = 'pending'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pending_cnt, 0, "must not duplicate pending reminder for fired slot");
    }

    #[test]
    fn bl155_search_fts_returns_enriched_metadata_and_snippet() {
        let mut db = Database::open_in_memory("bl155-fts").unwrap();
        db.ensure_default_inbox().unwrap();
        let tmp = std::env::temp_dir().join(format!("ticklite_bl155_{}", Uuid::now_v7().simple()));
        std::fs::create_dir_all(&tmp).unwrap();

        db.upsert_item(UpsertItemInput {
            uid: Some("fts-155".into()),
            kind: Some("task".into()),
            title: "Quantum report".into(),
            desc: Some("UniqueDescToken inside summary".into()),
            content: Some("Deep analysis notes".into()),
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("high".into()),
            pinned: Some(true),
            tags: vec!["q4".into()],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        let det = db.add_checklist_item("fts-155", "Step 1").unwrap().unwrap();
        db.toggle_checklist_item("fts-155", &det.checklist[0].id).unwrap();
        db.add_checklist_item("fts-155", "Step 2").unwrap();
        db.create_subtask("fts-155", "Sub 1").unwrap();
        db.attach_bytes_to_item("fts-155", "data.csv", b"a,b\n1,2\n", &tmp).unwrap();

        let res = db.search_fts("UniqueDescToken", true, 20).unwrap();
        assert_eq!(res.items.len(), 1);
        let hit = &res.items[0];
        assert_eq!(hit.uid, "fts-155");
        assert_eq!(hit.checklist_total, 2);
        assert_eq!(hit.checklist_done, 1);
        assert_eq!(hit.subtask_total, 1);
        assert_eq!(hit.attachment_count, 1);
        assert!(hit.created_at.is_some());
        assert!(hit.snippet.contains("UniqueDescToken"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bl163_portable_roundtrip_and_full_backup_restore_and_wal_backup() {
        let tmp = std::env::temp_dir().join(format!("ticklite_bl163_{}", Uuid::now_v7().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let src_db_path = tmp.join("src.db");
        let att_dir = tmp.join("attachments");
        std::fs::create_dir_all(&att_dir).unwrap();

        let mut src = Database::open(&src_db_path, "src-163").unwrap();
        src.ensure_default_inbox().unwrap();
        let l = src.create_list("Protected List", Some("#22c55e"), Some("task")).unwrap();
        src.set_entity_ai_protected("list", &l.uid, true).unwrap();
        let t = src.create_tag("ShieldTag", Some("#f59e0b"), None).unwrap();
        src.set_entity_ai_protected("tag", &t.uid, true).unwrap();
        src.upsert_item(UpsertItemInput {
            uid: Some("item-163".into()),
            kind: Some("task".into()),
            title: "Backup item".into(),
            desc: None,
            content: Some("Important payload".into()),
            list_uid: l.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("high".into()),
            pinned: Some(false),
            tags: vec!["ShieldTag".into()],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        }).unwrap();
        src.set_entity_ai_protected("item", "item-163", true).unwrap();
        src.save_habit_full(&HabitSaveInputDto {
            uid: None,
            name: "Journal Habit".into(),
            icon: Some("📓".into()),
            color: Some("#3b82f6".into()),
            section_name: None,
            habit_type: Some("boolean".into()),
            goal: 1.0,
            step: 1.0,
            unit: Some("check".into()),
            repeat_rrule: Some("RRULE:FREQ=DAILY".into()),
            start_date: Some("2026-12-01".into()),
            target_days: Some(30),
            reminders: vec![],
            encouragement: Some("Keep going".into()),
            auto_journal: true,
            ..Default::default()
        }).unwrap();
        src.attach_bytes_to_item("item-163", "spec.bin", b"binary-blob-163", &tmp).unwrap();

        // 1) Portable Vault v2 export/import preserves ai_protected & habit fields
        let ndjson = tmp.join("entities.ndjson");
        src.export_portable_ndjson(&ndjson).unwrap();
        let mut dst_p = Database::open_in_memory("dst-portable").unwrap();
        dst_p.import_portable_ndjson(&ndjson).unwrap();
        let dst_item = dst_p.get_item_detail("item-163").unwrap().unwrap();
        assert!(dst_item.ai_protected);
        let dst_habits = dst_p.list_habits().unwrap();
        assert_eq!(dst_habits.len(), 1);
        assert_eq!(dst_habits[0].icon.as_deref(), Some("📓"));
        assert_eq!(dst_habits[0].color.as_deref(), Some("#3b82f6"));
        assert_eq!(dst_habits[0].target_days, Some(30));
        assert!(dst_habits[0].auto_journal);
        let dst_lists = dst_p.get_sidebar_counts(None).unwrap().lists;
        assert!(dst_lists.iter().any(|x| x.uid == l.uid && x.ai_protected));
        let dst_tags = dst_p.get_sidebar_counts(None).unwrap().tags;
        assert!(dst_tags.iter().any(|x| x.uid == t.uid && x.ai_protected));

        // 2) Online WAL-safe backup_to_file
        let wal_bak = tmp.join("online_backup.db");
        src.backup_to_file(&wal_bak).unwrap();
        let integrity: String = Connection::open(&wal_bak)
            .unwrap()
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(integrity.to_lowercase(), "ok");

        // 3) Full .tlbackup archive export & restore (DB + attachment blob)
        let archive = tmp.join("full.tlbackup");
        let exp_sum = src.export_full_backup_archive(&att_dir, &archive).unwrap();
        assert_eq!(exp_sum.blob_count, 1);
        assert!(archive.is_file());

        let rest_db_path = tmp.join("restored.db");
        let rest_att_dir = tmp.join("restored_attachments");
        let rest_sum = Database::restore_full_backup_archive(&archive, &rest_db_path, &rest_att_dir).unwrap();
        assert_eq!(rest_sum.blob_count, 1);
        let rest_db = Database::open(&rest_db_path, "rest-163").unwrap();
        assert_eq!(rest_db.get_item_detail("item-163").unwrap().unwrap().title, "Backup item");
        let restored_files: Vec<_> = std::fs::read_dir(&rest_att_dir).unwrap().collect();
        assert_eq!(restored_files.len(), 1);

        drop(rest_db);
        drop(src);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

impl Database {
    /// Seeds a rich, zero-PII synthetic portfolio dataset for Demo Mode (`BL-109`).
    /// Clears existing rows inside THIS database file only — caller must pass an isolated `ticklite-demo.db`.
    pub fn seed_demo_database(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        for tbl in [
            "reminder_queue",
            "item_activity",
            "item_tags",
            "checklist_items",
            "attachments",
            "items",
            "sections",
            "lists",
            "tags",
            "habit_journal",
            "habit_checkins",
            "habits",
            "habit_sections",
            "focus_sessions_log",
            "custom_filters",
            "task_templates",
            "agent_run_snapshots",
            "agent_runs",
            "op_log",
        ] {
            tx.execute(&format!("DELETE FROM {tbl}"), [])?;
        }
        tx.execute("UPDATE focus_stats_baseline SET total_count = 0, total_minutes = 0 WHERE id = 1", [])?;
        tx.commit()?;

        let mut prefs = AppPrefsDto::default();
        prefs.onboarding_completed = true;
        prefs.theme = "obsidian-neon".into();
        let raw_prefs = serde_json::to_string(&prefs)?;
        self.set_setting("app_prefs_v1", &raw_prefs)?;

        // Lists
        self.conn.execute(
            "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order, icon)
             VALUES ('inbox', 'demo', 'inbox', 'Входящие (Inbox)', 'task', NULL, 'list', 0, -9000, '📥')",
            [],
        )?;
        let l_launch = self.create_list("Product Launch", Some("#9a7ce0"), Some("task"))?;
        let l_work = self.create_list("Engineering", Some("#3b82f6"), Some("task"))?;
        let l_personal = self.create_list("Personal", Some("#22c55e"), Some("task"))?;
        let l_notes = self.create_list("Knowledge Base", Some("#f59e0b"), Some("note"))?;

        let now = Utc::now();
        let tz = parse_tz(Some("Europe/Moscow"));
        let today = now.with_timezone(&tz).date_naive();
        let at_hour = |day_offset: i64, hour: u32, min: u32| -> String {
            Self::fmt_utc_z(from_civil_in_tz(
                today + Duration::days(day_offset),
                NaiveTime::from_hms_opt(hour, min, 0).unwrap(),
                tz,
            ))
        };

        // Tasks for Today / Launch
        let p_launch = self.upsert_item(UpsertItemInput {
            uid: Some("demo_launch".into()),
            kind: Some("task".into()),
            title: "Ship v1.0 Public Release".into(),
            desc: None,
            content: Some("Checklist for launch day:\n- Finalize [Release Notes](https://example.com/release-notes)\n- Verify Windows & Android installers\n- Publish announcement post".into()),
            list_uid: l_launch.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("high".into()),
            pinned: Some(true),
            tags: vec!["launch".into(), "focus".into()],
            start_at: Some(at_hour(0, 10, 0)),
            due_at: Some(at_hour(0, 12, 0)),
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: Some(vec!["TRIGGER:-PT15M".into()]),
        })?;
        self.add_checklist_item(&p_launch.uid, "Run smoke tests on desktop build")?;
        self.add_checklist_item(&p_launch.uid, "Verify Android widgets & notifications")?;
        self.add_checklist_item(&p_launch.uid, "Publish SHA256SUMS.txt")?;
        self.create_subtask(&p_launch.uid, "Draft English & Russian changelog")?;
        let sub_social = self.create_subtask(&p_launch.uid, "Prepare demo screenshots & short video")?;
        self.set_item_due(&sub_social.uid, Some(&at_hour(0, 15, 0)), Some(false))?;

        let t_arch = self.upsert_item(UpsertItemInput {
            uid: Some("demo_arch".into()),
            kind: Some("task".into()),
            title: "Optimize SQLite query plans for 50k items".into(),
            desc: None,
            content: Some("Review `EXPLAIN QUERY PLAN` for Today, Subtasks, and Statistics views.".into()),
            list_uid: l_work.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("medium".into()),
            pinned: Some(false),
            tags: vec!["rust".into(), "perf".into()],
            start_at: Some(at_hour(0, 14, 0)),
            due_at: Some(at_hour(0, 16, 0)),
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })?;
        self.add_checklist_item(&t_arch.uid, "Benchmark WAL checkpoint latency")?;
        self.add_checklist_item(&t_arch.uid, "Verify index coverage on reminder_queue")?;

        self.upsert_item(UpsertItemInput {
            uid: Some("demo_review".into()),
            kind: Some("task".into()),
            title: "Weekly product triage & roadmap review".into(),
            desc: None,
            content: Some("Group backlog by impact/effort ratio and archive shipped specs.".into()),
            list_uid: l_work.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("low".into()),
            pinned: Some(false),
            tags: vec!["planning".into()],
            start_at: Some(at_hour(0, 17, 30)),
            due_at: Some(at_hour(0, 18, 30)),
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: Some("RRULE:FREQ=WEEKLY;BYDAY=FR".into()),
            reminders: None,
        })?;

        self.upsert_item(UpsertItemInput {
            uid: Some("demo_gym".into()),
            kind: Some("task".into()),
            title: "Evening run — 5 km".into(),
            desc: None,
            content: None,
            list_uid: l_personal.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(false),
            tags: vec!["health".into()],
            start_at: Some(at_hour(0, 19, 30)),
            due_at: Some(at_hour(0, 20, 30)),
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })?;

        self.upsert_item(UpsertItemInput {
            uid: Some("demo_tomorrow".into()),
            kind: Some("task".into()),
            title: "Design onboarding interactive checklist".into(),
            desc: None,
            content: Some("Walk new users through sync setup, themes, and quick add.".into()),
            list_uid: l_launch.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("medium".into()),
            pinned: Some(false),
            tags: vec!["ux".into()],
            start_at: Some(at_hour(1, 11, 0)),
            due_at: Some(at_hour(1, 13, 0)),
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })?;

        self.upsert_item(UpsertItemInput {
            uid: Some("demo_note".into()),
            kind: Some("note".into()),
            title: "Local-First Architecture Principles".into(),
            desc: None,
            content: Some("# Local-First Architecture\n\n1. Instant reads from local SQLite WAL\n2. Deterministic HLC conflict resolution\n3. Optional self-hosted multi-account sync\n4. Zero cloud lock-in with Markdown export\n\nReference: https://example.com/architecture".into()),
            list_uid: l_notes.uid.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(true),
            tags: vec!["architecture".into(), "notes".into()],
            start_at: None,
            due_at: None,
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })?;

        // Historical completed tasks & 14 days of focus sessions for rich charts
        for d in 1..=14 {
            let done_uid = format!("demo_done_{d}");
            let comp_ts = at_hour(-d, 11 + (d as u32 % 6), 15);
            self.upsert_item(UpsertItemInput {
                uid: Some(done_uid.clone()),
                kind: Some("task".into()),
                title: format!("Completed sprint milestone #{d}"),
                desc: None,
                content: None,
                list_uid: if d % 2 == 0 { l_launch.uid.clone() } else { l_work.uid.clone() },
                section_uid: None,
                parent_uid: None,
                priority: Some(if d % 3 == 0 { "high" } else { "medium" }.into()),
                pinned: Some(false),
                tags: vec!["sprint".into()],
                start_at: None,
                due_at: Some(comp_ts.clone()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })?;
            self.conn.execute(
                "UPDATE items SET status = 'completed', completed_at = ?2, updated_at = ?2 WHERE uid = ?1",
                params![done_uid, comp_ts],
            )?;
            let st1 = at_hour(-d, 10, 0);
            let en1 = at_hour(-d, 10, 25);
            let _ = self.add_manual_focus_record(Some(&p_launch.uid), &st1, &en1, "pomo");
            if d % 2 == 0 {
                let st2 = at_hour(-d, 14, 0);
                let en2 = at_hour(-d, 14, 50);
                let _ = self.add_manual_focus_record(Some(&t_arch.uid), &st2, &en2, "pomo");
            }
        }
        // Today focus blocks
        let _ = self.add_manual_focus_record(Some(&p_launch.uid), &at_hour(0, 9, 0), &at_hour(0, 9, 25), "pomo");
        let _ = self.add_manual_focus_record(Some(&t_arch.uid), &at_hour(0, 10, 0), &at_hour(0, 10, 35), "pomo");

        // Habits with realistic streaks
        for (name, icon, color, goal, unit) in [
            ("Deep Work (90m)", "🧠", "#9a7ce0", 90.0, "min"),
            ("Reading", "📚", "#3b82f6", 20.0, "pages"),
            ("Morning Hydration", "💧", "#14b8a6", 1.0, "check"),
        ] {
            let h = self.save_habit_full(&HabitSaveInputDto {
                uid: None,
                name: name.into(),
                icon: Some(icon.into()),
                color: Some(color.into()),
                section_name: None,
                habit_type: Some("boolean".into()),
                goal,
                step: 1.0,
                unit: Some(unit.into()),
                repeat_rrule: Some("RRULE:FREQ=DAILY".into()),
                start_date: None,
                target_days: Some(30),
                reminders: vec![],
                encouragement: None,
                auto_journal: false,
                ..Default::default()
            })?;
            for d in 0..=6 {
                let st = habit_date_stamp(today - Duration::days(d));
                let _ = self.set_habit_checkin_value(&h.uid, st, goal);
            }
        }

        // Sample AI Assistant history run
        let _ = self.conn.execute(
            "INSERT INTO agent_runs(id, provider, model_id, session_id, prompt, summary, status, ops_applied, ops_blocked, created_at, scope)
             VALUES ('demo_ai_1', 'demo', 'demo-assistant', NULL,
                     'Prioritize today and group launch tasks by impact',
                     'Promoted v1.0 launch checklist to High priority and scheduled afternoon review block.',
                     'applied', 2, 0, ?1, 'today')",
            params![now.to_rfc3339()],
        );

        // Clear op_log so Demo Mode never queues anything for sync
        self.conn.execute("DELETE FROM op_log", [])?;
        let _ = self.conn.execute("INSERT INTO items_fts(items_fts) VALUES('rebuild')", []);
        Ok(())
    }

    // ========================================================================
    // BL-191: Recursive Note Folders (strictly for list.kind == "note")
    // ========================================================================

    pub fn list_note_folders(&self, list_uid: Option<&str>) -> Result<Vec<NoteFolderDto>> {
        if let Some(luid) = list_uid.map(str::trim).filter(|s| !s.is_empty()) {
            let mut stmt = self.conn.prepare(
                "SELECT uid, list_uid, parent_uid, name, sort_order, created_at, updated_at
                 FROM note_folders WHERE list_uid = ?1
                 ORDER BY COALESCE(parent_uid, '') ASC, sort_order ASC, name COLLATE NOCASE ASC",
            )?;
            let rows = stmt
                .query_map([luid], |r| {
                    Ok(NoteFolderDto {
                        uid: r.get(0)?,
                        list_uid: r.get(1)?,
                        parent_uid: r.get(2)?,
                        name: r.get(3)?,
                        sort_order: r.get::<_, Option<i64>>(4)?.map(|v| v.to_string()),
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        deleted_at: None,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT uid, list_uid, parent_uid, name, sort_order, created_at, updated_at
                 FROM note_folders
                 ORDER BY list_uid ASC, COALESCE(parent_uid, '') ASC, sort_order ASC, name COLLATE NOCASE ASC",
            )?;
            let rows = stmt
                .query_map([], |r| {
                    Ok(NoteFolderDto {
                        uid: r.get(0)?,
                        list_uid: r.get(1)?,
                        parent_uid: r.get(2)?,
                        name: r.get(3)?,
                        sort_order: r.get::<_, Option<i64>>(4)?.map(|v| v.to_string()),
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        deleted_at: None,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(rows)
        }
    }

    pub fn create_note_folder(
        &mut self,
        list_uid: &str,
        parent_uid: Option<&str>,
        name: &str,
    ) -> Result<NoteFolderDto> {
        let clean = name.trim();
        anyhow::ensure!(!clean.is_empty(), "Название папки не может быть пустым");
        let luid = list_uid.trim();
        let list_kind: Option<String> = self
            .conn
            .query_row("SELECT kind FROM lists WHERE uid = ?1", [luid], |r| r.get(0))
            .optional()?;
        anyhow::ensure!(
            list_kind.as_deref() == Some("note"),
            "Папки заметок доступны только для списков заметок (kind = 'note')"
        );
        let p_clean = parent_uid.map(str::trim).filter(|s| !s.is_empty());
        if let Some(puid) = p_clean {
            let p_list: Option<String> = self
                .conn
                .query_row("SELECT list_uid FROM note_folders WHERE uid = ?1", [puid], |r| r.get(0))
                .optional()?;
            anyhow::ensure!(
                p_list.as_deref() == Some(luid),
                "Родительская папка должна принадлежать тому же списку заметок"
            );
        }
        let max_so: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), 0) FROM note_folders WHERE list_uid = ?1 AND COALESCE(parent_uid, '') = ?2",
                params![luid, p_clean.unwrap_or("")],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let uid = format!("nf_{}", Uuid::now_v7().simple());
        let now = Utc::now().to_rfc3339();
        let sort_order = max_so.saturating_add(1024);
        let dto = NoteFolderDto {
            uid: uid.clone(),
            list_uid: luid.to_string(),
            parent_uid: p_clean.map(str::to_string),
            name: clean.to_string(),
            sort_order: Some(sort_order.to_string()),
            created_at: Some(now.clone()),
            updated_at: Some(now.clone()),
            deleted_at: None,
        };
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO note_folders(uid, list_uid, parent_uid, name, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![dto.uid, dto.list_uid, dto.parent_uid, dto.name, sort_order, now, now],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "note_folder",
            &dto.uid,
            OpKind::Upsert,
            &serde_json::to_value(&dto)?,
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(dto)
    }

    pub fn rename_note_folder(&mut self, uid: &str, name: &str) -> Result<Option<NoteFolderDto>> {
        let clean = name.trim();
        anyhow::ensure!(!clean.is_empty(), "Название папки не может быть пустым");
        let existing: Option<NoteFolderDto> = self
            .conn
            .query_row(
                "SELECT uid, list_uid, parent_uid, name, sort_order, created_at, updated_at FROM note_folders WHERE uid = ?1",
                [uid],
                |r| {
                    Ok(NoteFolderDto {
                        uid: r.get(0)?,
                        list_uid: r.get(1)?,
                        parent_uid: r.get(2)?,
                        name: r.get(3)?,
                        sort_order: r.get::<_, Option<i64>>(4)?.map(|v| v.to_string()),
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        deleted_at: None,
                    })
                },
            )
            .optional()?;
        let Some(mut dto) = existing else {
            return Ok(None);
        };
        dto.name = clean.to_string();
        dto.updated_at = Some(Utc::now().to_rfc3339());
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE note_folders SET name = ?2, updated_at = ?3 WHERE uid = ?1",
            params![dto.uid, dto.name, dto.updated_at.as_deref().unwrap_or("")],
        )?;
        Self::append_op_tx(&tx, &hlc, "note_folder", &dto.uid, OpKind::Upsert, &serde_json::to_value(&dto)?)?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(Some(dto))
    }

    pub fn move_note_folder(
        &mut self,
        uid: &str,
        new_parent_uid: Option<&str>,
        sort_order: Option<i64>,
    ) -> Result<Option<NoteFolderDto>> {
        let existing: Option<NoteFolderDto> = self
            .conn
            .query_row(
                "SELECT uid, list_uid, parent_uid, name, sort_order, created_at, updated_at FROM note_folders WHERE uid = ?1",
                [uid],
                |r| {
                    Ok(NoteFolderDto {
                        uid: r.get(0)?,
                        list_uid: r.get(1)?,
                        parent_uid: r.get(2)?,
                        name: r.get(3)?,
                        sort_order: r.get::<_, Option<i64>>(4)?.map(|v| v.to_string()),
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                        deleted_at: None,
                    })
                },
            )
            .optional()?;
        let Some(mut dto) = existing else {
            return Ok(None);
        };
        let p_clean = new_parent_uid.map(str::trim).filter(|s| !s.is_empty());
        if p_clean == Some(uid) {
            anyhow::bail!("Cannot move a folder inside itself");
        }
        if let Some(target_parent) = p_clean {
            let p_list: Option<String> = self
                .conn
                .query_row("SELECT list_uid FROM note_folders WHERE uid = ?1", [target_parent], |r| r.get(0))
                .optional()?;
            anyhow::ensure!(
                p_list.as_deref() == Some(dto.list_uid.as_str()),
                "Target parent folder must belong to the same note list"
            );
            // Descendant-cycle guard
            let mut cursor: Option<String> = Some(target_parent.to_string());
            let mut visited: HashSet<String> = HashSet::new();
            while let Some(cur) = cursor {
                if cur == uid {
                    anyhow::bail!("Cannot move a folder into its own descendant");
                }
                if !visited.insert(cur.clone()) || visited.len() > 64 {
                    break;
                }
                cursor = self
                    .conn
                    .query_row("SELECT parent_uid FROM note_folders WHERE uid = ?1", [&cur], |r| r.get::<_, Option<String>>(0))
                    .optional()?
                    .flatten()
                    .filter(|s| !s.trim().is_empty());
            }
        }
        let next_so = match sort_order {
            Some(v) => v,
            None => {
                let max_so: i64 = self
                    .conn
                    .query_row(
                        "SELECT COALESCE(MAX(sort_order), 0) FROM note_folders WHERE list_uid = ?1 AND COALESCE(parent_uid, '') = ?2",
                        params![dto.list_uid, p_clean.unwrap_or("")],
                        |r| r.get(0),
                    )
                    .unwrap_or(0);
                max_so.saturating_add(1024)
            }
        };
        dto.parent_uid = p_clean.map(str::to_string);
        dto.sort_order = Some(next_so.to_string());
        dto.updated_at = Some(Utc::now().to_rfc3339());
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE note_folders SET parent_uid = ?2, sort_order = ?3, updated_at = ?4 WHERE uid = ?1",
            params![dto.uid, dto.parent_uid, next_so, dto.updated_at.as_deref().unwrap_or("")],
        )?;
        Self::append_op_tx(&tx, &hlc, "note_folder", &dto.uid, OpKind::Upsert, &serde_json::to_value(&dto)?)?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(Some(dto))
    }

    pub fn delete_note_folder(&mut self, uid: &str) -> Result<bool> {
        let parent_row: Option<Option<String>> = self
            .conn
            .query_row("SELECT parent_uid FROM note_folders WHERE uid = ?1", [uid], |r| r.get(0))
            .optional()?;
        let Some(parent_opt) = parent_row else {
            return Ok(false);
        };
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        // Reparent child folders and notes upward so nothing is ever silently deleted.
        let child_folders: Vec<NoteFolderDto> = {
            let mut s = tx.prepare(
                "SELECT uid, list_uid, parent_uid, name, sort_order, created_at, updated_at FROM note_folders WHERE parent_uid = ?1",
            )?;
            let x = s
                .query_map([uid], |r| {
                    Ok(NoteFolderDto {
                        uid: r.get(0)?,
                        list_uid: r.get(1)?,
                        parent_uid: parent_opt.clone(),
                        name: r.get(3)?,
                        sort_order: r.get::<_, Option<i64>>(4)?.map(|v| v.to_string()),
                        created_at: r.get(5)?,
                        updated_at: Some(now.clone()),
                        deleted_at: None,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        for cf in &child_folders {
            tx.execute(
                "UPDATE note_folders SET parent_uid = ?2, updated_at = ?3 WHERE uid = ?1",
                params![cf.uid, cf.parent_uid, cf.updated_at.as_deref().unwrap_or("")],
            )?;
            Self::append_op_tx(&tx, &hlc, "note_folder", &cf.uid, OpKind::Upsert, &serde_json::to_value(cf)?)?;
        }
        let child_items: Vec<String> = {
            let mut s = tx.prepare("SELECT uid FROM items WHERE folder_uid = ?1")?;
            let x = s.query_map([uid], |r| r.get(0))?.collect::<std::result::Result<Vec<_>, _>>()?;
            x
        };
        for iuid in &child_items {
            tx.execute(
                "UPDATE items SET folder_uid = ?2, updated_at = ?3 WHERE uid = ?1",
                params![iuid, parent_opt.as_deref(), &now],
            )?;
            Self::append_op_tx(
                &tx,
                &hlc,
                "item",
                iuid,
                OpKind::Patch,
                &serde_json::json!({ "folder_uid": parent_opt, "updated_at": now }),
            )?;
        }
        tx.execute("DELETE FROM note_folders WHERE uid = ?1", [uid])?;
        Self::append_op_tx(&tx, &hlc, "note_folder", uid, OpKind::Delete, &serde_json::json!({ "uid": uid }))?;
        tx.commit()?;
        self.persist_hlc()?;
        Ok(true)
    }

    pub fn set_item_folder(&mut self, item_uid: &str, folder_uid: Option<&str>) -> Result<Option<ItemDetailDto>> {
        let f_clean = folder_uid.map(str::trim).filter(|s| !s.is_empty());
        let item_info: Option<(String, String)> = self
            .conn
            .query_row("SELECT list_uid, kind FROM items WHERE uid = ?1", [item_uid], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((item_list_uid, _)) = item_info else {
            return Ok(None);
        };
        if let Some(fuid) = f_clean {
            let f_list: Option<String> = self
                .conn
                .query_row("SELECT list_uid FROM note_folders WHERE uid = ?1", [fuid], |r| r.get(0))
                .optional()?;
            anyhow::ensure!(
                f_list.as_deref() == Some(item_list_uid.as_str()),
                "Folder must belong to the same note list as the item"
            );
        }
        let now = Utc::now().to_rfc3339();
        let hlc = self.next_hlc();
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE items SET folder_uid = ?2, updated_at = ?3 WHERE uid = ?1",
            params![item_uid, f_clean, &now],
        )?;
        Self::append_op_tx(
            &tx,
            &hlc,
            "item",
            item_uid,
            OpKind::Patch,
            &serde_json::json!({ "folder_uid": f_clean, "updated_at": now }),
        )?;
        tx.commit()?;
        self.persist_hlc()?;
        self.get_item_detail(item_uid)
    }
}

#[cfg(test)]
mod batch17_tests {
    use super::*;

    fn test_db() -> Database {
        let db = Database::open_in_memory("test_dev").unwrap();
        let _ = db.default_inbox_uid().unwrap();
        db
    }

    #[test]
    fn bl167_cascade_completes_through_completed_mid_child_and_respects_pref() {
        let mut db = test_db();
        let inbox = db.default_inbox_uid().unwrap();
        let parent = db
            .upsert_item(UpsertItemInput {
                uid: None,
                kind: Some("task".into()),
                title: "Parent".into(),
                desc: None,
                content: None,
                list_uid: inbox.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let mid_done = db.create_subtask(&parent.uid, "Mid done").unwrap();
        let grandchild = db.create_subtask(&mid_done.uid, "Grandchild open").unwrap();
        let open_child = db.create_subtask(&parent.uid, "Child open").unwrap();

        // Complete middle child first
        let _ = db.complete_item_with_cascade(&mid_done.uid).unwrap();
        // Reopen grandchild directly to simulate a lingering open descendant under a completed intermediate node
        let _ = db.set_item_status(&grandchild.uid, "open").unwrap();
        assert_eq!(db.get_item_detail(&mid_done.uid).unwrap().unwrap().status, "completed");
        assert_eq!(db.get_item_detail(&grandchild.uid).unwrap().unwrap().status, "open");

        // Completing parent MUST cascade through mid_done to grandchild AND open_child
        let (p_done, cascaded) = db.toggle_complete_with_cascade(&parent.uid).unwrap();
        assert_eq!(p_done.unwrap().status, "completed");
        assert!(cascaded.contains(&open_child.uid), "open_child must cascade");
        assert!(cascaded.contains(&grandchild.uid), "grandchild under completed mid_done must cascade");
        assert_eq!(db.get_item_detail(&grandchild.uid).unwrap().unwrap().status, "completed");

        // Undo restores exact cascaded batch
        let reopened = db.reopen_items_batch(&[parent.uid.clone(), open_child.uid.clone(), grandchild.uid.clone()]).unwrap();
        assert_eq!(reopened, 3);
        assert_eq!(db.get_item_detail(&grandchild.uid).unwrap().unwrap().status, "open");

        // set_item_status("completed") is idempotent and cascades even on already-completed parent
        let _ = db.set_item_status(&parent.uid, "completed").unwrap();
        assert_eq!(db.get_item_detail(&grandchild.uid).unwrap().unwrap().status, "completed");
        let _ = db.set_item_status(&grandchild.uid, "open").unwrap();
        let _ = db.set_item_status(&parent.uid, "completed").unwrap();
        assert_eq!(db.get_item_detail(&grandchild.uid).unwrap().unwrap().status, "completed");

        // bulk_update_items("complete") never reopens an already-completed parent
        let _ = db.bulk_update_items(&BulkItemActionDto {
            uids: vec![parent.uid.clone()],
            action: "complete".into(),
            due_at: None,
            all_day: None,
            list_uid: None,
            priority: None,
            tag: None,
        }).unwrap();
        assert_eq!(db.get_item_detail(&parent.uid).unwrap().unwrap().status, "completed");

        // cascade_parent_changes = false guard
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.cascade_parent_changes = false;
        db.save_app_prefs(&prefs).unwrap();
        let _ = db.set_item_status(&parent.uid, "open").unwrap();
        let _ = db.set_item_status(&open_child.uid, "open").unwrap();
        let (_, cascaded_off) = db.complete_item_with_cascade(&parent.uid).unwrap();
        assert!(cascaded_off.is_empty());
        assert_eq!(db.get_item_detail(&open_child.uid).unwrap().unwrap().status, "open");
    }

    #[test]
    fn bl172_173_174_prefs_and_window_group_reorder() {
        let mut db = test_db();
        let mut prefs = db.get_app_prefs().unwrap();
        assert!(!prefs.popout_hide_top_bar);
        assert!(!prefs.show_completed_global);
        assert!(prefs.popout_toolbar_actions.contains(&"detach_group".to_string()));
        assert!(prefs.window_dock_actions.contains(&"collapse".to_string()));

        prefs.popout_hide_top_bar = true;
        prefs.show_completed_global = true;
        prefs.popout_toolbar_actions = vec!["detach_group".into(), "pin".into()];
        prefs.window_dock_actions = vec!["create_group".into(), "collapse".into()];
        db.save_app_prefs(&prefs).unwrap();

        let loaded = db.get_app_prefs().unwrap();
        assert!(loaded.popout_hide_top_bar);
        assert!(loaded.show_completed_global);
        assert_eq!(loaded.popout_toolbar_actions, vec!["detach_group", "pin"]);
        assert_eq!(loaded.window_dock_actions, vec!["create_group", "collapse"]);

        let g1 = db.save_window_group(WindowGroupDto { id: "g1".into(), name: "First".into(), hotkey: "".into(), sort_order: 100, windows: vec![], created_at: "".into(), updated_at: "".into() }).unwrap();
        let g2 = db.save_window_group(WindowGroupDto { id: "g2".into(), name: "Second".into(), hotkey: "".into(), sort_order: 200, windows: vec![], created_at: "".into(), updated_at: "".into() }).unwrap();
        let g3 = db.save_window_group(WindowGroupDto { id: "g3".into(), name: "Third".into(), hotkey: "".into(), sort_order: 300, windows: vec![], created_at: "".into(), updated_at: "".into() }).unwrap();

        let reordered = db.reorder_window_groups(&[g3.id.clone(), g1.id.clone(), g2.id.clone()]).unwrap();
        assert_eq!(
            reordered.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
            vec!["g3", "g1", "g2"]
        );
        let from_db = db.list_window_groups().unwrap();
        assert_eq!(
            from_db.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(),
            vec!["g3", "g1", "g2"]
        );
    }

    #[test]
    fn bl187_move_tag_nest_unnest_cycle_guard_and_sync() {
        let mut a = test_db();
        let mut b = test_db();
        let parent = a.create_tag("Parent", Some("#9a7ce0"), None).unwrap();
        let child = a.create_tag("Child", None, None).unwrap();
        let grand = a.create_tag("Grand", None, None).unwrap();

        assert!(a.move_tag(&child.uid, Some(&parent.uid), &[child.uid.clone()]).unwrap());
        assert!(a.move_tag(&grand.uid, Some(&child.uid), &[grand.uid.clone()]).unwrap());
        // Cycle guard: parent cannot move into its own descendant
        assert!(a.move_tag(&parent.uid, Some(&grand.uid), &[]).is_err());
        assert!(a.move_tag(&parent.uid, Some(&parent.uid), &[]).is_err());

        // Sync to db B
        let ops: Vec<SyncOp> = a.pending_ops(100).unwrap().into_iter().map(|(_, op)| op).collect();
        b.apply_remote_ops(&ops).unwrap();
        let b_tags = b.get_sidebar_counts(None).unwrap().tags;
        assert_eq!(b_tags.iter().find(|t| t.uid == child.uid).unwrap().parent_uid.as_deref(), Some(parent.uid.as_str()));
        assert_eq!(b_tags.iter().find(|t| t.uid == grand.uid).unwrap().parent_uid.as_deref(), Some(child.uid.as_str()));

        // Un-nest back to root
        assert!(a.move_tag(&child.uid, None, &[parent.uid.clone(), child.uid.clone()]).unwrap());
        let a_tags = a.get_sidebar_counts(None).unwrap().tags;
        assert_eq!(a_tags.iter().find(|t| t.uid == child.uid).unwrap().parent_uid, None);
    }

    #[test]
    fn bl191_note_folders_4_level_tree_cycle_guard_and_sync() {
        let mut a = test_db();
        let mut b = test_db();
        let notes = a.create_list("NOTES", Some("#6366f1"), Some("note")).unwrap();
        let tasks = a.create_list("TASKS", Some("#22c55e"), Some("task")).unwrap();
        // Folders strictly forbidden for task lists
        assert!(a.create_note_folder(&tasks.uid, None, "Bad").is_err());

        let f1 = a.create_note_folder(&notes.uid, None, "1-Projects").unwrap();
        let f2 = a.create_note_folder(&notes.uid, Some(&f1.uid), "2-Context").unwrap();
        let f3 = a.create_note_folder(&notes.uid, Some(&f2.uid), "3-Perplexity").unwrap();
        let f4 = a.create_note_folder(&notes.uid, Some(&f3.uid), "4-Archive").unwrap();

        // Cycle guard
        assert!(a.move_note_folder(&f1.uid, Some(&f4.uid), None).is_err());
        assert!(a.move_note_folder(&f1.uid, Some(&f1.uid), None).is_err());

        let note = a
            .upsert_item(UpsertItemInput {
                uid: None,
                kind: Some("note".into()),
                title: "Spec".into(),
                desc: None,
                content: Some("Body".into()),
                list_uid: notes.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let moved = a.set_item_folder(&note.uid, Some(&f4.uid)).unwrap().unwrap();
        assert_eq!(moved.folder_uid.as_deref(), Some(f4.uid.as_str()));

        // Sync ops to B
        let ops: Vec<SyncOp> = a.pending_ops(100).unwrap().into_iter().map(|(_, op)| op).collect();
        b.apply_remote_ops(&ops).unwrap();
        assert_eq!(b.list_note_folders(Some(&notes.uid)).unwrap().len(), 4);
        assert_eq!(b.get_item_detail(&note.uid).unwrap().unwrap().folder_uid.as_deref(), Some(f4.uid.as_str()));

        // Delete f3 reparents f4 upward without losing it
        assert!(a.delete_note_folder(&f3.uid).unwrap());
        let after = a.list_note_folders(Some(&notes.uid)).unwrap();
        assert_eq!(after.len(), 3);
        assert_eq!(after.iter().find(|f| f.uid == f4.uid).unwrap().parent_uid.as_deref(), Some(f2.uid.as_str()));
    }

    #[test]
    fn bl185_bl186_idempotent_focus_session_prevents_double_count() {
        let mut a = test_db();
        let mut b = test_db();
        let inbox = a.default_inbox_uid().unwrap();
        let task = a
            .upsert_item(UpsertItemInput {
                uid: None,
                kind: Some("task".into()),
                title: "Deep work".into(),
                desc: None,
                content: None,
                list_uid: inbox,
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        // Same session_id recorded twice must increment focus_sessions only ONCE
        a.record_focus_session_with_id(Some("sess_1"), Some(&task.uid), 180, "pomo").unwrap();
        a.record_focus_session_with_id(Some("sess_1"), Some(&task.uid), 180, "pomo").unwrap();
        assert_eq!(a.get_item_detail(&task.uid).unwrap().unwrap().focus_sessions, 1);

        // Sync focus_session op twice to B
        let ops: Vec<SyncOp> = a.pending_ops(100).unwrap().into_iter().map(|(_, op)| op).collect();
        b.apply_remote_ops(&ops).unwrap();
        b.apply_remote_ops(&ops).unwrap();
        assert_eq!(b.get_item_detail(&task.uid).unwrap().unwrap().focus_sessions, 1);
    }

    #[test]
    fn bl198_rebuild_all_pending_reminders_preserves_future_snooze() {
        let mut db = test_db();
        let inbox = db.default_inbox_uid().unwrap();
        let due_soon = Database::fmt_utc_z(Utc::now() + Duration::minutes(10));
        let task = db
            .upsert_item(UpsertItemInput {
                uid: Some("snz_keep".into()),
                kind: Some("task".into()),
                title: "Snooze survival".into(),
                desc: None,
                content: None,
                list_uid: inbox,
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(due_soon.clone()),
                all_day: Some(false),
                timezone: Some("UTC".into()),
                repeat_rrule: None,
                reminders: Some(vec!["TRIGGER:PT0S".into()]),
            })
            .unwrap();
        let rem_id: i64 = db
            .conn
            .query_row(
                "SELECT id FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending' LIMIT 1",
                [&task.uid],
                |r| r.get(0),
            )
            .unwrap();
        let (_, snoozed_iso) = db.snooze_reminder(rem_id, 45).unwrap().unwrap();
        // Verify due_at was NOT mutated (BL-161 invariant)
        assert_eq!(
            db.get_item_detail(&task.uid).unwrap().unwrap().due_at.as_deref(),
            Some(due_soon.as_str())
        );

        let tx = db.conn.transaction().unwrap();
        Database::rebuild_all_pending_reminders_tx(&tx).unwrap();
        tx.commit().unwrap();

        let survived: String = db
            .conn
            .query_row(
                "SELECT snoozed_until FROM reminder_queue WHERE item_uid = ?1 AND status = 'pending' LIMIT 1",
                [&task.uid],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(survived, snoozed_iso);
    }
}
