use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDateTime, Utc};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};
use uuid::Uuid;

use crate::db::{parse_rfc3339_ms, Database, UpsertItemInput};
use crate::models::*;

impl Database {
    /// Streams `entities.ndjson` (Portable Vault v2) inside a single SQLite transaction.
    /// Also imports sibling `../raw/account_meta.json` Pomodoro baseline if present.
    pub fn import_portable_ndjson(&mut self, ndjson_path: impl AsRef<Path>) -> Result<ImportSummary> {
        let t0 = Instant::now();
        let path = ndjson_path.as_ref();
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let reader = BufReader::with_capacity(256 * 1024, file);

        let mut summary = ImportSummary {
            lists: 0,
            sections: 0,
            tags: 0,
            open_items: 0,
            completed_items: 0,
            trash_items: 0,
            habit_sections: 0,
            habits: 0,
            habit_checkins: 0,
            habit_journal: 0,
            focus_sessions: 0,
            task_templates: 0,
            custom_filters: 0,
            search_history: 0,
            total_entities: 0,
            baseline_pomo_count: 0,
            baseline_pomo_minutes: 0,
            elapsed_ms: 0,
            skipped_duplicates: 0,
            source_format: "portable_ndjson".into(),
        };

        let tx = self.conn.transaction()?;
        {
            let mut stmt_list = tx.prepare_cached(
                "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order, icon, folder_name, smart_list_visibility, ai_protected, list_role, is_work_scope)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(uid) DO UPDATE SET name=excluded.name, kind=excluded.kind, color=excluded.color, view_mode=excluded.view_mode, archived=excluded.archived, sort_order=excluded.sort_order, icon=excluded.icon, folder_name=excluded.folder_name, smart_list_visibility=excluded.smart_list_visibility, ai_protected=excluded.ai_protected, list_role=excluded.list_role, is_work_scope=excluded.is_work_scope",
            )?;
            let mut stmt_section = tx.prepare_cached(
                "INSERT INTO sections(uid, list_uid, name, sort_order)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(uid) DO UPDATE SET list_uid=excluded.list_uid, name=excluded.name, sort_order=excluded.sort_order",
            )?;
            let mut stmt_tag = tx.prepare_cached(
                "INSERT INTO tags(uid, name, label, parent_uid, color, sort_order, pinned, ai_protected)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(uid) DO UPDATE SET name=excluded.name, label=excluded.label, parent_uid=excluded.parent_uid, color=excluded.color, sort_order=excluded.sort_order, pinned=CASE WHEN excluded.pinned=1 THEN 1 ELSE tags.pinned END, ai_protected=excluded.ai_protected",
            )?;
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
                 )
                 ON CONFLICT(uid) DO UPDATE SET
                    status=excluded.status, title=excluded.title, desc_text=excluded.desc_text,
                    content=excluded.content, content_sha256=excluded.content_sha256,
                    list_uid=excluded.list_uid, list_name=excluded.list_name,
                    section_uid=excluded.section_uid, section_name=excluded.section_name,
                    parent_uid=excluded.parent_uid, children_uids_json=excluded.children_uids_json,
                    priority=excluded.priority, pinned=excluded.pinned,
                    tags_text=excluded.tags_text, tags_json=excluded.tags_json,
                    start_at=excluded.start_at, due_at=excluded.due_at, due_epoch_ms=excluded.due_epoch_ms, all_day=excluded.all_day,
                    timezone=excluded.timezone, repeat_rrule=excluded.repeat_rrule,
                    reminders_json=excluded.reminders_json, progress=excluded.progress,
                    focus_sessions=excluded.focus_sessions, sort_order=excluded.sort_order,
                    created_at=excluded.created_at, updated_at=excluded.updated_at,
                    completed_at=excluded.completed_at, deleted_at=excluded.deleted_at,
                    vault_rel_path=excluded.vault_rel_path, ai_protected=excluded.ai_protected,
                    jedi_box=excluded.jedi_box, is_green=excluded.is_green, is_project=excluded.is_project,
                    defer_until=excluded.defer_until, last_rephrased_at=excluded.last_rephrased_at,
                    repeat_mode=excluded.repeat_mode, folder_uid=excluded.folder_uid",
            )?;
            let mut stmt_del_chk = tx.prepare_cached("DELETE FROM checklist_items WHERE item_uid = ?1")?;
            let mut stmt_chk = tx.prepare_cached(
                "INSERT INTO checklist_items(id, item_uid, title, completed, sort_order, completed_at, reminder_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            let mut stmt_del_itags = tx.prepare_cached("DELETE FROM item_tags WHERE item_uid = ?1")?;
            let mut stmt_itag = tx.prepare_cached("INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)")?;
            let mut stmt_del_att = tx.prepare_cached("DELETE FROM attachments WHERE item_uid = ?1")?;
            let mut stmt_att = tx.prepare_cached(
                "INSERT INTO attachments(id, item_uid, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            let mut stmt_hsec = tx.prepare_cached(
                "INSERT INTO habit_sections(uid, raw_name, name, sort_order) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(uid) DO UPDATE SET raw_name=excluded.raw_name, name=excluded.name, sort_order=excluded.sort_order",
            )?;
            let mut stmt_habit = tx.prepare_cached(
                "INSERT INTO habits(uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, total_checkins, status, encouragement, created_at, archived_at, icon, color, start_date, target_days, auto_journal, jedi_kind, input_mode)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)
                 ON CONFLICT(uid) DO UPDATE SET name=excluded.name, section_uid=excluded.section_uid, goal=excluded.goal, step=excluded.step, unit=excluded.unit, repeat_rrule=excluded.repeat_rrule, reminders_json=excluded.reminders_json, total_checkins=excluded.total_checkins, status=excluded.status, encouragement=excluded.encouragement, archived_at=excluded.archived_at, icon=excluded.icon, color=excluded.color, start_date=excluded.start_date, target_days=excluded.target_days, auto_journal=excluded.auto_journal, jedi_kind=excluded.jedi_kind, input_mode=excluded.input_mode",
            )?;
            let mut stmt_hchk = tx.prepare_cached(
                "INSERT INTO habit_checkins(uid, habit_uid, stamp, value, goal, status, checkin_at, op_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(uid) DO UPDATE SET value=excluded.value, status=excluded.status",
            )?;

            for (idx, line_res) in reader.lines().enumerate() {
                let line = line_res?;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let entity: PortableEntity = serde_json::from_str(trimmed)
                    .with_context(|| format!("parsing NDJSON line {}", idx + 1))?;
                summary.total_entities += 1;

                match entity {
                    PortableEntity::List(l) => {
                        summary.lists += 1;
                        stmt_list.execute(params![
                            l.uid,
                            l.source,
                            l.source_id,
                            l.name,
                            l.kind,
                            l.color,
                            l.view_mode,
                            if l.archived { 1 } else { 0 },
                            l.sort_order,
                            l.icon,
                            l.folder_name,
                            l.smart_list_visibility,
                            if l.ai_protected { 1 } else { 0 },
                            l.list_role,
                            if l.is_work_scope { 1 } else { 0 }
                        ])?;
                    }
                    PortableEntity::Section(s) => {
                        summary.sections += 1;
                        stmt_section.execute(params![s.uid, s.list_uid, s.name, s.sort_order])?;
                    }
                    PortableEntity::Tag(t) => {
                        summary.tags += 1;
                        stmt_tag.execute(params![
                            t.uid,
                            t.name,
                            t.label,
                            t.parent_uid,
                            t.color,
                            t.sort_order,
                            if t.pinned { 1 } else { 0 },
                            if t.ai_protected { 1 } else { 0 }
                        ])?;
                    }
                    PortableEntity::Item(it) => {
                        match it.status.as_str() {
                            "open" => summary.open_items += 1,
                            "trashed" => summary.trash_items += 1,
                            _ => summary.completed_items += 1,
                        }
                        let children_json = serde_json::to_string(&it.children_uids)?;
                        let tags_json = serde_json::to_string(&it.tags)?;
                        let tags_text = it.tags.join(" ");
                        let rem_json = serde_json::to_string(&it.reminders)?;
                        let prio_int = priority_to_int(&it.priority);
                        let due_ms = it.due_at.as_deref().and_then(parse_rfc3339_ms);

                        stmt_item.execute(params![
                            it.uid,
                            it.source,
                            it.source_id,
                            it.kind,
                            it.status,
                            it.title,
                            it.desc,
                            it.content,
                            it.content_sha256,
                            it.list_uid,
                            it.list_name,
                            it.section_uid,
                            it.section_name,
                            it.parent_uid,
                            children_json,
                            prio_int,
                            if it.pinned { 1 } else { 0 },
                            tags_text,
                            tags_json,
                            it.start_at,
                            it.due_at,
                            due_ms,
                            if it.all_day { 1 } else { 0 },
                            it.timezone,
                            it.repeat_rrule,
                            rem_json,
                            it.progress,
                            it.focus_sessions,
                            it.sort_order,
                            it.created_at,
                            it.updated_at,
                            it.completed_at,
                            it.deleted_at,
                            it.vault_rel_path,
                            if it.ai_protected { 1 } else { 0 },
                            it.jedi_box,
                            if it.is_green { 1 } else { 0 },
                            if it.is_project { 1 } else { 0 },
                            it.defer_until,
                            it.last_rephrased_at,
                            it.repeat_mode,
                            it.folder_uid
                        ])?;

                        stmt_del_chk.execute([&it.uid])?;
                        for c in &it.checklist {
                            stmt_chk.execute(params![
                                c.id,
                                it.uid,
                                c.title,
                                if c.completed { 1 } else { 0 },
                                c.sort_order,
                                c.completed_at,
                                c.reminder_at
                            ])?;
                        }

                        stmt_del_itags.execute([&it.uid])?;
                        for tg in &it.tags {
                            stmt_itag.execute(params![it.uid, tg.to_lowercase()])?;
                        }

                        stmt_del_att.execute([&it.uid])?;
                        for a in &it.attachments {
                            stmt_att.execute(params![
                                a.id,
                                it.uid,
                                a.ref_id,
                                a.file_name,
                                a.file_type,
                                a.size_bytes,
                                a.sha256,
                                a.vault_rel_path,
                                if a.available { 1 } else { 0 }
                            ])?;
                        }
                    }
                    PortableEntity::HabitSection(hs) => {
                        summary.habit_sections += 1;
                        stmt_hsec.execute(params![hs.uid, hs.raw_name, hs.name, hs.sort_order])?;
                    }
                    PortableEntity::Habit(h) => {
                        summary.habits += 1;
                        let rem_json = serde_json::to_string(&h.reminders)?;
                        stmt_habit.execute(params![
                            h.uid,
                            h.name,
                            h.section_uid,
                            h.habit_type,
                            h.goal,
                            h.step,
                            h.unit,
                            h.repeat_rrule,
                            rem_json,
                            h.total_checkins,
                            h.status,
                            h.encouragement,
                            h.created_at,
                            h.archived_at,
                            h.icon,
                            h.color,
                            h.start_date,
                            h.target_days,
                            if h.auto_journal { 1 } else { 0 },
                            h.jedi_kind,
                            h.input_mode
                        ])?;
                    }
                    PortableEntity::HabitCheckin(hc) => {
                        summary.habit_checkins += 1;
                        stmt_hchk.execute(params![
                            hc.uid,
                            hc.habit_uid,
                            hc.stamp,
                            hc.value,
                            hc.goal,
                            hc.status,
                            hc.checkin_at,
                            hc.op_at
                        ])?;
                    }
                    PortableEntity::JediDailyReflection(ref_dto) => {
                        tx.execute(
                            "INSERT INTO jedi_daily_reflections(day_key, gratitude_yesterday, morning_freshness, subjective_minute_sec, inbox_zero_reached, no_list_day, created_at, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                             ON CONFLICT(day_key) DO UPDATE SET
                               gratitude_yesterday = excluded.gratitude_yesterday,
                               morning_freshness = excluded.morning_freshness,
                               subjective_minute_sec = excluded.subjective_minute_sec,
                               inbox_zero_reached = excluded.inbox_zero_reached,
                               no_list_day = excluded.no_list_day,
                               updated_at = excluded.updated_at",
                            params![
                                ref_dto.day_key,
                                ref_dto.gratitude_yesterday,
                                ref_dto.morning_freshness,
                                ref_dto.subjective_minute_sec,
                                if ref_dto.inbox_zero_reached { 1 } else { 0 },
                                if ref_dto.no_list_day { 1 } else { 0 },
                                ref_dto.created_at,
                                ref_dto.updated_at,
                            ],
                        )?;
                    }
                    PortableEntity::NoteFolder(nf) => {
                        tx.execute(
                            "INSERT INTO note_folders(uid, list_uid, parent_uid, name, sort_order, created_at, updated_at)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                             ON CONFLICT(uid) DO UPDATE SET
                               list_uid = excluded.list_uid,
                               parent_uid = excluded.parent_uid,
                               name = excluded.name,
                               sort_order = excluded.sort_order,
                               updated_at = excluded.updated_at",
                            params![
                                nf.uid,
                                nf.list_uid,
                                nf.parent_uid,
                                nf.name,
                                nf.sort_order.as_deref().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0),
                                nf.created_at,
                                nf.updated_at,
                            ],
                        )?;
                    }
                }
            }
        }

        // Check sibling ../raw/account_meta.json for Pomodoro baseline
        if let Some(portable_dir) = path.parent() {
            if let Some(snap_dir) = portable_dir.parent() {
                let meta_path = snap_dir.join("raw").join("account_meta.json");
                if meta_path.exists() {
                    if let Ok(raw_str) = std::fs::read_to_string(&meta_path) {
                        if let Ok(meta) = serde_json::from_str::<AccountMetaRaw>(&raw_str) {
                            if let Some(ps) = meta.pomodoro_stats {
                                tx.execute(
                                    "UPDATE focus_stats_baseline SET total_count = ?1, total_minutes = ?2 WHERE id = 1",
                                    params![ps.total_pomo_count, ps.total_pomo_duration],
                                )?;
                                summary.baseline_pomo_count = ps.total_pomo_count;
                                summary.baseline_pomo_minutes = ps.total_pomo_duration;
                            }
                        }
                    }
                }
                let att_root = snap_dir.join("attachments");
                if att_root.exists() {
                    tx.execute(
                        "INSERT INTO app_settings(key, value) VALUES ('vault_attachments_root', ?1)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        [att_root.to_string_lossy().as_ref()],
                    )?;
                }
            }
        }

        Self::deduplicate_inbox_conn(&tx)?;
        tx.commit()?;
        summary.elapsed_ms = t0.elapsed().as_millis();
        Ok(summary)
    }

    /// Losslessly exports the full SQLite state back to Portable Vault v2 `entities.ndjson`.
    pub fn export_portable_ndjson(&self, out_path: impl AsRef<Path>) -> Result<usize> {
        let out = out_path.as_ref();
        if let Some(parent) = out.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let file = File::create(out)?;
        let mut writer = BufWriter::with_capacity(256 * 1024, file);
        let mut count = 0usize;

        // 1. Lists
        {
            let mut stmt = self.conn.prepare(
                "SELECT uid, source, source_id, name, kind, color, view_mode, archived, sort_order,
                        icon, folder_name, COALESCE(smart_list_visibility, 'all'), COALESCE(ai_protected, 0),
                        COALESCE(list_role, 'standard'), COALESCE(is_work_scope, 0)
                 FROM lists ORDER BY COALESCE(sort_order, 0) ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(PortableEntity::List(ListRecord {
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
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }

        // 2. Sections
        {
            let mut stmt = self.conn.prepare("SELECT uid, list_uid, name, sort_order FROM sections")?;
            let rows = stmt.query_map([], |r| {
                Ok(PortableEntity::Section(SectionRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    list_uid: r.get(1)?,
                    name: r.get(2)?,
                    sort_order: r.get(3)?,
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }

        // 3. Tags
        {
            let mut stmt = self.conn.prepare("SELECT uid, name, label, parent_uid, color, sort_order, pinned, COALESCE(ai_protected, 0) FROM tags")?;
            let rows = stmt.query_map([], |r| {
                Ok(PortableEntity::Tag(TagRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    name: r.get(1)?,
                    label: r.get(2)?,
                    parent_uid: r.get(3)?,
                    color: r.get(4)?,
                    sort_order: r.get(5)?,
                    pinned: r.get::<_, i64>(6)? != 0,
                    ai_protected: r.get::<_, i64>(7).unwrap_or(0) != 0,
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }

        // 4. Items + Checklist + Attachments
        {
            let mut stmt = self.conn.prepare(
                "SELECT uid, source, source_id, kind, status, title, desc_text, content, content_sha256,
                        list_uid, list_name, section_uid, section_name, parent_uid, children_uids_json,
                        priority, pinned, tags_json, start_at, due_at, all_day, timezone,
                        repeat_rrule, reminders_json, progress, focus_sessions, sort_order,
                        created_at, updated_at, completed_at, deleted_at, vault_rel_path, COALESCE(ai_protected, 0),
                        jedi_box, COALESCE(is_green, 0), COALESCE(is_project, 0), defer_until, last_rephrased_at, COALESCE(repeat_mode, 'calendar'),
                        folder_uid
                 FROM items",
            )?;
            let mut chk_stmt = self.conn.prepare(
                "SELECT id, title, completed, sort_order, completed_at, reminder_at FROM checklist_items WHERE item_uid = ?1 ORDER BY sort_order ASC",
            )?;
            let mut att_stmt = self.conn.prepare(
                "SELECT id, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available FROM attachments WHERE item_uid = ?1",
            )?;

            let rows = stmt.query_map([], |r| {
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
            })?;

            for row_res in rows {
                let mut item = row_res?;
                item.checklist = chk_stmt
                    .query_map([&item.uid], |c| {
                        Ok(ChecklistItem {
                            id: c.get(0)?,
                            title: c.get(1)?,
                            completed: c.get::<_, i64>(2)? != 0,
                            sort_order: c.get(3)?,
                            completed_at: c.get(4)?,
                            reminder_at: c.get(5)?,
                        })
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                item.attachments = att_stmt
                    .query_map([&item.uid], |a| {
                        Ok(AttachmentRef {
                            id: a.get(0)?,
                            ref_id: a.get(1)?,
                            file_name: a.get(2)?,
                            file_type: a.get(3)?,
                            size_bytes: a.get(4)?,
                            sha256: a.get(5)?,
                            vault_rel_path: a.get(6)?,
                            available: a.get::<_, i64>(7)? != 0,
                        })
                    })?
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                serde_json::to_writer(&mut writer, &PortableEntity::Item(item))?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }

        // 5. Habit sections, Habits, Habit Checkins
        {
            let mut stmt = self.conn.prepare("SELECT uid, raw_name, name, sort_order FROM habit_sections")?;
            let rows = stmt.query_map([], |r| {
                Ok(PortableEntity::HabitSection(HabitSectionRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    raw_name: r.get(1)?,
                    name: r.get(2)?,
                    sort_order: r.get(3)?,
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }
        {
            let mut stmt = self.conn.prepare(
                "SELECT uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, total_checkins, status, encouragement, created_at, archived_at,
                        icon, color, start_date, target_days, COALESCE(auto_journal, 0),
                        COALESCE(jedi_kind, 'practice'), COALESCE(input_mode, 'boolean')
                 FROM habits",
            )?;
            let rows = stmt.query_map([], |r| {
                let rem_raw: String = r.get(8)?;
                Ok(PortableEntity::Habit(HabitRecord {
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
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }
        {
            let mut stmt = self.conn.prepare(
                "SELECT uid, habit_uid, stamp, value, goal, status, checkin_at, op_at FROM habit_checkins",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(PortableEntity::HabitCheckin(HabitCheckinRecord {
                    schema_version: 2,
                    uid: r.get(0)?,
                    habit_uid: r.get(1)?,
                    stamp: r.get(2)?,
                    value: r.get(3)?,
                    goal: r.get(4)?,
                    status: r.get(5)?,
                    checkin_at: r.get(6)?,
                    op_at: r.get(7)?,
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }

        // 6. Jedi Daily Reflections (local-only, never pushed to op_log)
        {
            let mut stmt = self.conn.prepare(
                "SELECT day_key, gratitude_yesterday, morning_freshness, subjective_minute_sec,
                        inbox_zero_reached, no_list_day, created_at, updated_at
                 FROM jedi_daily_reflections ORDER BY day_key ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(PortableEntity::JediDailyReflection(JediDailyReflectionDto {
                    day_key: r.get(0)?,
                    gratitude_yesterday: r.get(1)?,
                    morning_freshness: r.get(2)?,
                    subjective_minute_sec: r.get(3)?,
                    inbox_zero_reached: r.get::<_, i64>(4).unwrap_or(0) != 0,
                    no_list_day: r.get::<_, i64>(5).unwrap_or(0) != 0,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }

        // 7. Note Folders (BL-191)
        {
            let mut stmt = self.conn.prepare(
                "SELECT uid, list_uid, parent_uid, name, sort_order, created_at, updated_at
                 FROM note_folders ORDER BY list_uid ASC, COALESCE(parent_uid, '') ASC, sort_order ASC, name ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(PortableEntity::NoteFolder(NoteFolderDto {
                    uid: r.get(0)?,
                    list_uid: r.get(1)?,
                    parent_uid: r.get(2)?,
                    name: r.get(3)?,
                    sort_order: r.get::<_, Option<i64>>(4)?.map(|v| v.to_string()),
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                    deleted_at: None,
                }))
            })?;
            for row in rows {
                let entity: PortableEntity = row?;
                serde_json::to_writer(&mut writer, &entity)?;
                writer.write_all(b"\n")?;
                count += 1;
            }
        }

        writer.flush()?;
        Ok(count)
    }

    /// Exports a full, self-contained TickLite backup archive (`.tlbackup`):
    /// gzipped binary container with magic `TLBK0001` + SHA-256 manifest + consistent SQLite DB (`VACUUM INTO`)
    /// + all local attachment blobs (and referenced `vault_attachments_root` files) (BL-163).
    pub fn export_full_backup_archive(
        &self,
        attachments_dir: &Path,
        out_path: &Path,
    ) -> Result<FullBackupSummaryDto> {
        use flate2::{write::GzEncoder, Compression};
        use std::io::Read;

        #[derive(Serialize, Deserialize)]
        struct BackupBlobEntry {
            rel_path: String,
            sha256: String,
            size_bytes: u64,
        }
        #[derive(Serialize, Deserialize)]
        struct BackupManifest {
            format: String,
            created_at: String,
            db_sha256: String,
            db_size_bytes: u64,
            blobs: Vec<BackupBlobEntry>,
        }

        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let stage_dir = std::env::temp_dir().join(format!("ticklite-bak-{}", Uuid::now_v7().simple()));
        std::fs::create_dir_all(&stage_dir)?;
        let temp_db = stage_dir.join("ticklite.db");
        let backup_res = (|| -> Result<FullBackupSummaryDto> {
            self.backup_to_file(&temp_db)?;
            let db_meta = std::fs::metadata(&temp_db)?;
            let db_size_bytes = db_meta.len();
            let db_sha256 = {
                let mut f = File::open(&temp_db)?;
                let mut h = Sha256::new();
                let mut buf = [0u8; 65536];
                loop {
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    h.update(&buf[..n]);
                }
                hex::encode(h.finalize())
            };

            let mut blobs: Vec<(BackupBlobEntry, PathBuf)> = Vec::new();
            let mut seen_rel: HashSet<String> = HashSet::new();
            if attachments_dir.is_dir() {
                for entry in std::fs::read_dir(attachments_dir)? {
                    let entry = entry?;
                    let p = entry.path();
                    if !p.is_file() {
                        continue;
                    }
                    let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    if fname.is_empty() || fname.contains('/') || fname.contains('\\') || fname == "." || fname == ".." {
                        continue;
                    }
                    let rel = fname.to_string();
                    if !seen_rel.insert(rel.clone()) {
                        continue;
                    }
                    let size_bytes = std::fs::metadata(&p)?.len();
                    let sha256 = {
                        let mut f = File::open(&p)?;
                        let mut h = Sha256::new();
                        let mut buf = [0u8; 65536];
                        loop {
                            let n = f.read(&mut buf)?;
                            if n == 0 {
                                break;
                            }
                            h.update(&buf[..n]);
                        }
                        hex::encode(h.finalize())
                    };
                    blobs.push((
                        BackupBlobEntry {
                            rel_path: rel,
                            sha256,
                            size_bytes,
                        },
                        p,
                    ));
                }
            }
            // Also bundle any referenced attachments living in vault_attachments_root (if configured)
            if let Ok(Some(vault_root_str)) = self.get_setting("vault_attachments_root") {
                let vault_root = PathBuf::from(vault_root_str.trim());
                if vault_root.is_dir() {
                    if let Ok(canon_root) = std::fs::canonicalize(&vault_root) {
                        let mut stmt = self.conn.prepare(
                            "SELECT DISTINCT vault_rel_path FROM attachments WHERE vault_rel_path IS NOT NULL AND vault_rel_path != ''",
                        )?;
                        let rel_paths: Vec<String> = stmt
                            .query_map([], |r| r.get(0))?
                            .filter_map(|r| r.ok())
                            .collect();
                        for raw_rel in rel_paths {
                            let candidate = vault_root.join(&raw_rel);
                            if !candidate.is_file() {
                                continue;
                            }
                            // Fail-closed canonicalization guard against symlink/traversal escape
                            let Ok(cc) = std::fs::canonicalize(&candidate) else {
                                continue;
                            };
                            if !cc.starts_with(&canon_root) {
                                continue;
                            }
                            let Some(fname) = candidate.file_name().and_then(|s| s.to_str()) else {
                                continue;
                            };
                            if fname.is_empty() || fname.contains('/') || fname.contains('\\') || fname == "." || fname == ".." {
                                continue;
                            }
                            let rel = fname.to_string();
                            if !seen_rel.insert(rel.clone()) {
                                continue;
                            }
                            let size_bytes = std::fs::metadata(&candidate)?.len();
                            let sha256 = {
                                let mut f = File::open(&candidate)?;
                                let mut h = Sha256::new();
                                let mut buf = [0u8; 65536];
                                loop {
                                    let n = f.read(&mut buf)?;
                                    if n == 0 {
                                        break;
                                    }
                                    h.update(&buf[..n]);
                                }
                                hex::encode(h.finalize())
                            };
                            blobs.push((
                                BackupBlobEntry {
                                    rel_path: rel,
                                    sha256,
                                    size_bytes,
                                },
                                candidate,
                            ));
                        }
                    }
                }
            }
            blobs.sort_by(|a, b| a.0.rel_path.cmp(&b.0.rel_path));
            let total_blob_bytes: u64 = blobs.iter().map(|(e, _)| e.size_bytes).sum();
            let created_at = Utc::now().to_rfc3339();
            let manifest = BackupManifest {
                format: "ticklite-full-backup-v1".into(),
                created_at: created_at.clone(),
                db_sha256,
                db_size_bytes,
                blobs: blobs
                    .iter()
                    .map(|(e, _)| BackupBlobEntry {
                        rel_path: e.rel_path.clone(),
                        sha256: e.sha256.clone(),
                        size_bytes: e.size_bytes,
                    })
                    .collect(),
            };
            let manifest_bytes = serde_json::to_vec(&manifest)?;
            let tmp_out = out_path.with_extension(format!("tlbackup.tmp.{}", Uuid::now_v7().simple()));
            let write_res = (|| -> Result<()> {
                let f = File::create(&tmp_out)?;
                let mut enc = GzEncoder::new(BufWriter::with_capacity(256 * 1024, f), Compression::default());
                enc.write_all(b"TLBK0001")?;
                enc.write_all(&(manifest_bytes.len() as u32).to_le_bytes())?;
                enc.write_all(&manifest_bytes)?;
                enc.write_all(&db_size_bytes.to_le_bytes())?;
                let mut db_f = File::open(&temp_db)?;
                std::io::copy(&mut db_f, &mut enc)?;
                for (entry, path) in &blobs {
                    enc.write_all(&entry.size_bytes.to_le_bytes())?;
                    let mut bf = File::open(path)?;
                    let copied = std::io::copy(&mut bf, &mut enc)?;
                    anyhow::ensure!(
                        copied == entry.size_bytes,
                        "blob size changed during backup: {}",
                        entry.rel_path
                    );
                }
                let mut inner = enc.finish()?;
                inner.flush()?;
                Ok(())
            })();
            if let Err(e) = write_res {
                let _ = std::fs::remove_file(&tmp_out);
                return Err(e);
            }
            if out_path.exists() {
                let bak = out_path.with_extension(format!("tlbackup.old.{}", Uuid::now_v7().simple()));
                if std::fs::rename(out_path, &bak).is_ok() {
                    if let Err(e) = std::fs::rename(&tmp_out, out_path) {
                        let _ = std::fs::rename(&bak, out_path);
                        let _ = std::fs::remove_file(&tmp_out);
                        return Err(e.into());
                    }
                    let _ = std::fs::remove_file(&bak);
                } else {
                    let _ = std::fs::remove_file(&tmp_out);
                    anyhow::bail!("cannot replace existing backup file: {}", out_path.display());
                }
            } else if let Err(e) = std::fs::rename(&tmp_out, out_path) {
                let _ = std::fs::remove_file(&tmp_out);
                return Err(e.into());
            }
            let archive_bytes = std::fs::metadata(out_path)?.len();
            Ok(FullBackupSummaryDto {
                format: manifest.format,
                db_size_bytes,
                blob_count: blobs.len(),
                total_blob_bytes,
                archive_bytes,
                created_at,
            })
        })();
        let _ = std::fs::remove_dir_all(&stage_dir);
        backup_res
    }

    /// Restores a `.tlbackup` archive into `target_db_path` and `target_attachments_dir`.
    /// Validates magic, path traversal, SHA-256 of DB & every blob, and `PRAGMA integrity_check == ok`
    /// BEFORE touching the destination paths (BL-163).
    pub fn restore_full_backup_archive(
        archive_path: &Path,
        target_db_path: &Path,
        target_attachments_dir: &Path,
    ) -> Result<FullBackupSummaryDto> {
        use flate2::read::GzDecoder;
        use std::io::Read;

        #[derive(Deserialize)]
        struct BackupBlobEntry {
            rel_path: String,
            sha256: String,
            size_bytes: u64,
        }
        #[derive(Deserialize)]
        struct BackupManifest {
            format: String,
            created_at: String,
            db_sha256: String,
            db_size_bytes: u64,
            blobs: Vec<BackupBlobEntry>,
        }

        const MAX_DB_BYTES: u64 = 2 * 1024 * 1024 * 1024;
        const MAX_BLOB_BYTES: u64 = 512 * 1024 * 1024;
        const MAX_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
        const MAX_BLOBS: usize = 50_000;

        fn is_safe_blob_name(name: &str) -> bool {
            if name.is_empty()
                || name == "."
                || name == ".."
                || name.contains('/')
                || name.contains('\\')
                || name.contains(':')
                || name.contains('\0')
                || name.ends_with('.')
                || name.ends_with(' ')
            {
                return false;
            }
            let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
            if matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL"
                    | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
                    | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
            ) {
                return false;
            }
            true
        }

        let archive_bytes = std::fs::metadata(archive_path)
            .with_context(|| format!("opening backup {}", archive_path.display()))?
            .len();
        let stage_dir = std::env::temp_dir().join(format!("ticklite-restore-{}", Uuid::now_v7().simple()));
        let stage_blobs = stage_dir.join("attachments");
        std::fs::create_dir_all(&stage_blobs)?;

        let res = (|| -> Result<FullBackupSummaryDto> {
            let f = File::open(archive_path)?;
            let mut dec = GzDecoder::new(BufReader::with_capacity(256 * 1024, f));
            let mut magic = [0u8; 8];
            dec.read_exact(&mut magic).context("invalid backup header")?;
            anyhow::ensure!(&magic == b"TLBK0001", "unsupported backup archive magic");

            let mut mlen_buf = [0u8; 4];
            dec.read_exact(&mut mlen_buf)?;
            let mlen = u32::from_le_bytes(mlen_buf) as usize;
            anyhow::ensure!(mlen > 0 && mlen <= 32 * 1024 * 1024, "invalid manifest length");
            let mut mbytes = vec![0u8; mlen];
            dec.read_exact(&mut mbytes)?;
            let manifest: BackupManifest = serde_json::from_slice(&mbytes).context("invalid backup manifest")?;
            anyhow::ensure!(manifest.format == "ticklite-full-backup-v1", "unsupported backup format");
            anyhow::ensure!(manifest.blobs.len() <= MAX_BLOBS, "too many blobs in backup");
            anyhow::ensure!(manifest.db_size_bytes <= MAX_DB_BYTES, "backup DB exceeds maximum allowed size");

            let mut dlen_buf = [0u8; 8];
            dec.read_exact(&mut dlen_buf)?;
            let dlen = u64::from_le_bytes(dlen_buf);
            anyhow::ensure!(dlen == manifest.db_size_bytes && dlen <= MAX_DB_BYTES, "backup DB size mismatch");
            let stage_db = stage_dir.join("ticklite.db");
            {
                let mut out_f = BufWriter::new(File::create(&stage_db)?);
                let mut limited = (&mut dec).take(dlen);
                let mut h = Sha256::new();
                let mut buf = [0u8; 65536];
                let mut total = 0u64;
                loop {
                    let n = limited.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    h.update(&buf[..n]);
                    out_f.write_all(&buf[..n])?;
                    total += n as u64;
                }
                out_f.flush()?;
                anyhow::ensure!(total == dlen, "truncated DB payload in backup");
                let actual_sha = hex::encode(h.finalize());
                anyhow::ensure!(actual_sha.eq_ignore_ascii_case(&manifest.db_sha256), "DB SHA-256 mismatch");
            }
            let integrity: String = Connection::open_with_flags(&stage_db, OpenFlags::SQLITE_OPEN_READ_ONLY)?
                .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            anyhow::ensure!(integrity.eq_ignore_ascii_case("ok"), "backup DB integrity_check failed: {integrity}");

            let mut total_blob_bytes = 0u64;
            let mut total_uncompressed = dlen;
            let mut seen_blob_names: HashSet<String> = HashSet::new();
            for b in &manifest.blobs {
                anyhow::ensure!(is_safe_blob_name(&b.rel_path), "unsafe blob filename in backup: {}", b.rel_path);
                anyhow::ensure!(seen_blob_names.insert(b.rel_path.to_ascii_lowercase()), "duplicate blob filename in backup: {}", b.rel_path);
                anyhow::ensure!(b.size_bytes <= MAX_BLOB_BYTES, "blob exceeds maximum size: {}", b.rel_path);
                total_uncompressed = total_uncompressed
                    .checked_add(b.size_bytes)
                    .context("backup total size overflow")?;
                anyhow::ensure!(total_uncompressed <= MAX_TOTAL_BYTES, "backup uncompressed size exceeds limit");
                let mut blen_buf = [0u8; 8];
                dec.read_exact(&mut blen_buf)?;
                let blen = u64::from_le_bytes(blen_buf);
                anyhow::ensure!(blen == b.size_bytes, "blob size mismatch: {}", b.rel_path);
                let dst = stage_blobs.join(&b.rel_path);
                let mut out_f = BufWriter::new(File::create(&dst)?);
                let mut limited = (&mut dec).take(blen);
                let mut h = Sha256::new();
                let mut buf = [0u8; 65536];
                let mut copied = 0u64;
                loop {
                    let n = limited.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    h.update(&buf[..n]);
                    out_f.write_all(&buf[..n])?;
                    copied += n as u64;
                }
                out_f.flush()?;
                anyhow::ensure!(copied == blen, "truncated blob in backup: {}", b.rel_path);
                let actual_sha = hex::encode(h.finalize());
                anyhow::ensure!(actual_sha.eq_ignore_ascii_case(&b.sha256), "blob SHA-256 mismatch: {}", b.rel_path);
                total_blob_bytes += copied;
            }

            // Re-point dead vault_attachments_root to restored attachments dir for cross-machine portability.
            if let Ok(fix_conn) = Connection::open(&stage_db) {
                let stored_root: Option<String> = fix_conn
                    .query_row("SELECT value FROM app_settings WHERE key = 'vault_attachments_root'", [], |r| r.get(0))
                    .optional()
                    .unwrap_or(None);
                let needs_repoint = stored_root
                    .as_deref()
                    .map(|p| !p.trim().is_empty() && !Path::new(p.trim()).is_dir())
                    .unwrap_or(false);
                if needs_repoint {
                    let _ = fix_conn.execute(
                        "INSERT INTO app_settings(key, value) VALUES ('vault_attachments_root', ?1)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        [target_attachments_dir.to_string_lossy().as_ref()],
                    );
                }
                if !seen_blob_names.is_empty() {
                    if let Ok(mut stmt) = fix_conn.prepare("SELECT id, vault_rel_path FROM attachments WHERE vault_rel_path IS NOT NULL") {
                        let rows: Vec<(String, String)> = stmt
                            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                            .ok()
                            .into_iter()
                            .flatten()
                            .filter_map(|r| r.ok())
                            .collect();
                        drop(stmt);
                        for (aid, rel) in rows {
                            if !rel.starts_with("attachments/") && !rel.starts_with("attachments\\") {
                                if let Some(fname) = Path::new(&rel).file_name().and_then(|s| s.to_str()) {
                                    if seen_blob_names.contains(&fname.to_ascii_lowercase()) {
                                        let _ = fix_conn.execute(
                                            "UPDATE attachments SET vault_rel_path = ?2 WHERE id = ?1",
                                            params![aid, format!("attachments/{fname}")],
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // All checks passed — perform rollback-safe DB swap BEFORE removing live WAL/SHM.
            if let Some(parent) = target_db_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            let tmp_dest = target_db_path.with_extension(format!("db.restore.{}", Uuid::now_v7().simple()));
            let rollback_db = target_db_path.with_extension(format!("db.pre-restore.{}", Uuid::now_v7().simple()));
            std::fs::copy(&stage_db, &tmp_dest)?;

            let moved_old = if target_db_path.exists() {
                if let Err(e) = std::fs::rename(target_db_path, &rollback_db) {
                    let _ = std::fs::remove_file(&tmp_dest);
                    return Err(e).context("live DB is locked and cannot be replaced");
                }
                true
            } else {
                false
            };
            if let Err(e) = std::fs::rename(&tmp_dest, target_db_path) {
                let _ = std::fs::remove_file(&tmp_dest);
                if moved_old {
                    let _ = std::fs::rename(&rollback_db, target_db_path);
                }
                return Err(e).context("failed to promote restored DB");
            }
            // DB swap succeeded — now remove stale WAL/SHM belonging to the previous DB & promote blobs.
            let wal = PathBuf::from(format!("{}-wal", target_db_path.display()));
            let shm = PathBuf::from(format!("{}-shm", target_db_path.display()));
            if wal.exists() {
                let _ = std::fs::remove_file(&wal);
            }
            if shm.exists() {
                let _ = std::fs::remove_file(&shm);
            }
            std::fs::create_dir_all(target_attachments_dir)?;
            for b in &manifest.blobs {
                std::fs::copy(stage_blobs.join(&b.rel_path), target_attachments_dir.join(&b.rel_path))?;
            }
            if moved_old {
                let _ = std::fs::remove_file(&rollback_db);
            }

            Ok(FullBackupSummaryDto {
                format: manifest.format,
                db_size_bytes: manifest.db_size_bytes,
                blob_count: manifest.blobs.len(),
                total_blob_bytes,
                archive_bytes,
                created_at: manifest.created_at,
            })
        })();

        let _ = std::fs::remove_dir_all(&stage_dir);
        res
    }

    /// Exports active items as atomic Markdown files with YAML Frontmatter `schema_version: 2`
    /// compatible with Portable Vault v2 (`readable/items/tasks` & `notes`).
    pub fn export_markdown_vault(&self, out_dir: impl AsRef<Path>) -> Result<usize> {
        let root = out_dir.as_ref();
        let tasks_dir = root.join("items").join("tasks");
        let notes_dir = root.join("items").join("notes");
        std::fs::create_dir_all(&tasks_dir)?;
        std::fs::create_dir_all(&notes_dir)?;

        let mut stmt = self.conn.prepare(
            "SELECT uid, kind, status, title, desc_text, content, list_uid, list_name, priority, pinned, tags_json, due_at, all_day, timezone, repeat_rrule, created_at, updated_at
             FROM items WHERE status = 'open'",
        )?;
        let rows = stmt.query_map([], |r| {
            let tags_raw: String = r.get(10)?;
            let prio_i: i32 = r.get(8)?;
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, Option<String>>(7)?,
                int_to_priority(prio_i).to_string(),
                r.get::<_, i64>(9)? != 0,
                serde_json::from_str::<Vec<String>>(&tags_raw).unwrap_or_default(),
                r.get::<_, Option<String>>(11)?,
                r.get::<_, i64>(12)? != 0,
                r.get::<_, Option<String>>(13)?,
                r.get::<_, Option<String>>(14)?,
                r.get::<_, Option<String>>(15)?,
                r.get::<_, Option<String>>(16)?,
            ))
        })?;

        let mut written = 0usize;
        for row_res in rows {
            let (uid, kind, status, title, desc, content, list_uid, list_name, prio, pinned, tags, due_at, all_day, tz, rrule, created_at, updated_at) = row_res?;
            let safe_slug: String = title
                .chars()
                .take(48)
                .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' })
                .collect();
            let short_id: String = uid.chars().rev().take(6).collect::<String>().chars().rev().collect();
            let file_name = format!("{}_{}.md", safe_slug.trim(), short_id);
            let target_dir = if kind == "note" { &notes_dir } else { &tasks_dir };

            let mut md = String::new();
            md.push_str("---\nschema_version: 2\n");
            md.push_str(&format!("uid: {uid}\nkind: {kind}\nstatus: {status}\n"));
            md.push_str(&format!("title: {:?}\n", title));
            md.push_str(&format!("list_uid: {list_uid}\n"));
            if let Some(ln) = list_name {
                md.push_str(&format!("list_name: {:?}\n", ln));
            }
            md.push_str(&format!("priority: {prio}\npinned: {pinned}\nall_day: {all_day}\n"));
            if let Some(t) = tz {
                md.push_str(&format!("timezone: {t}\n"));
            }
            if let Some(d) = due_at {
                md.push_str(&format!("due_at: {:?}\n", d));
            }
            if let Some(rr) = rrule {
                md.push_str(&format!("repeat_rrule: {:?}\n", rr));
            }
            if !tags.is_empty() {
                md.push_str("tags:\n");
                for tg in tags {
                    md.push_str(&format!("  - {tg}\n"));
                }
            }
            if let Some(c) = created_at {
                md.push_str(&format!("created_at: {:?}\n", c));
            }
            if let Some(u) = updated_at {
                md.push_str(&format!("updated_at: {:?}\n", u));
            }
            md.push_str("---\n\n");
            md.push_str(&format!("# {title}\n\n"));
            let body_opt: Option<String> = content.or(desc);
            if let Some(body) = body_opt {
                md.push_str(&body);
                md.push('\n');
            }

            std::fs::write(target_dir.join(file_name), md.as_bytes())?;
            written += 1;
        }

        // Export Jedi Daily Reflections to reflections/YYYY-MM-DD.md
        let refl_dir = root.join("reflections");
        let mut rstmt = self.conn.prepare(
            "SELECT day_key, gratitude_yesterday, morning_freshness, subjective_minute_sec,
                    inbox_zero_reached, no_list_day, created_at, updated_at
             FROM jedi_daily_reflections ORDER BY day_key ASC",
        )?;
        let rrows = rstmt
            .query_map([], |r| {
                Ok(JediDailyReflectionDto {
                    day_key: r.get(0)?,
                    gratitude_yesterday: r.get(1)?,
                    morning_freshness: r.get(2)?,
                    subjective_minute_sec: r.get(3)?,
                    inbox_zero_reached: r.get::<_, i64>(4).unwrap_or(0) != 0,
                    no_list_day: r.get::<_, i64>(5).unwrap_or(0) != 0,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if !rrows.is_empty() {
            std::fs::create_dir_all(&refl_dir)?;
            for rf in rrows {
                let safe_day: String = rf
                    .day_key
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                    .collect();
                if safe_day.is_empty() {
                    continue;
                }
                let mut md = String::new();
                md.push_str("---\nschema_version: 2\nkind: jedi_daily_reflection\n");
                md.push_str(&format!("day_key: {safe_day}\n"));
                if let Some(mf) = rf.morning_freshness {
                    md.push_str(&format!("morning_freshness: {mf}\n"));
                }
                if let Some(sm) = rf.subjective_minute_sec {
                    md.push_str(&format!("subjective_minute_sec: {sm:.2}\n"));
                }
                md.push_str(&format!(
                    "inbox_zero_reached: {}\nno_list_day: {}\n",
                    rf.inbox_zero_reached, rf.no_list_day
                ));
                md.push_str("---\n\n");
                md.push_str(&format!("# Рефлексия дня {safe_day}\n\n"));
                if !rf.gratitude_yesterday.trim().is_empty() {
                    md.push_str("## Спасибо вчерашнему себе\n\n");
                    md.push_str(rf.gratitude_yesterday.trim());
                    md.push('\n');
                }
                std::fs::write(refl_dir.join(format!("{safe_day}.md")), md.as_bytes())?;
                written += 1;
            }
        }
        Ok(written)
    }

    // ========================================================================
    // BL-192: Import .md / .txt / .pdf files & recursive folders into Notes
    // ========================================================================

    pub fn preview_note_folder_import(&self, dir_path: impl AsRef<Path>) -> Result<NoteFolderPreviewDto> {
        let root = dir_path.as_ref();
        anyhow::ensure!(root.is_dir(), "Папка не найдена: {}", root.display());
        let mut folders = 0usize;
        let mut md_files = 0usize;
        let mut txt_files = 0usize;
        let mut pdf_files = 0usize;
        let mut skipped_count = 0usize;
        let mut total_bytes = 0u64;
        let mut sample_paths: Vec<String> = Vec::new();
        fn walk(
            root: &Path,
            dir: &Path,
            depth: usize,
            folders: &mut usize,
            md_files: &mut usize,
            txt_files: &mut usize,
            pdf_files: &mut usize,
            skipped_count: &mut usize,
            total_bytes: &mut u64,
            samples: &mut Vec<String>,
        ) {
            if depth > 32 {
                *skipped_count += 1;
                return;
            }
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let p = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if matches!(name.as_str(), ".git" | ".obsidian" | "node_modules" | "__MACOSX") || name.starts_with('.') {
                    *skipped_count += 1;
                    continue;
                }
                let Ok(ft) = entry.file_type() else {
                    *skipped_count += 1;
                    continue;
                };
                if ft.is_symlink() {
                    *skipped_count += 1;
                    continue;
                }
                if ft.is_dir() {
                    *folders += 1;
                    walk(root, &p, depth + 1, folders, md_files, txt_files, pdf_files, skipped_count, total_bytes, samples);
                } else if ft.is_file() {
                    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                    if matches!(ext.as_str(), "md" | "markdown" | "txt" | "pdf") {
                        match ext.as_str() {
                            "md" | "markdown" => *md_files += 1,
                            "txt" => *txt_files += 1,
                            "pdf" => *pdf_files += 1,
                            _ => {}
                        }
                        if let Ok(m) = std::fs::metadata(&p) {
                            *total_bytes += m.len();
                        }
                        if samples.len() < 12 {
                            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                            samples.push(rel);
                        }
                    } else {
                        *skipped_count += 1;
                    }
                }
            }
        }
        walk(root, root, 0, &mut folders, &mut md_files, &mut txt_files, &mut pdf_files, &mut skipped_count, &mut total_bytes, &mut sample_paths);
        Ok(NoteFolderPreviewDto {
            root_dir: root.to_string_lossy().to_string(),
            folder_count: folders,
            md_count: md_files,
            txt_count: txt_files,
            pdf_count: pdf_files,
            skipped_count,
            total_bytes,
            sample_paths,
        })
    }

    fn parse_simple_frontmatter(raw: &str) -> (Option<String>, Vec<String>, String) {
        let normalized = raw.strip_prefix('\u{feff}').unwrap_or(raw).replace("\r\n", "\n");
        if !normalized.starts_with("---\n") {
            return (None, Vec::new(), normalized);
        }
        let rest = &normalized[4..];
        let Some(end_idx) = rest.find("\n---\n").or_else(|| rest.strip_suffix("\n---").map(|_| rest.len() - 4)) else {
            return (None, Vec::new(), normalized);
        };
        let fm = &rest[..end_idx];
        let body = if end_idx + 5 <= rest.len() {
            rest[end_idx + 5..].trim_start_matches('\n').to_string()
        } else {
            String::new()
        };
        let mut title: Option<String> = None;
        let mut tags: Vec<String> = Vec::new();
        let mut in_tags = false;
        for line in fm.lines() {
            let trimmed = line.trim();
            if in_tags {
                if let Some(item) = trimmed.strip_prefix("- ") {
                    let tg = item.trim().trim_matches('"').trim_matches('\'').trim_start_matches('#').trim();
                    if !tg.is_empty() {
                        tags.push(tg.to_string());
                    }
                    continue;
                } else if !trimmed.is_empty() {
                    in_tags = false;
                }
            }
            if let Some(v) = trimmed.strip_prefix("title:") {
                let tv = v.trim().trim_matches('"').trim_matches('\'').trim();
                if !tv.is_empty() {
                    title = Some(tv.to_string());
                }
            } else if let Some(v) = trimmed.strip_prefix("tags:") {
                let tv = v.trim();
                if tv.is_empty() {
                    in_tags = true;
                } else if tv.starts_with('[') && tv.ends_with(']') {
                    for part in tv[1..tv.len() - 1].split(',') {
                        let tg = part.trim().trim_matches('"').trim_matches('\'').trim_start_matches('#').trim();
                        if !tg.is_empty() {
                            tags.push(tg.to_string());
                        }
                    }
                } else {
                    for part in tv.split(',') {
                        let tg = part.trim().trim_matches('"').trim_matches('\'').trim_start_matches('#').trim();
                        if !tg.is_empty() {
                            tags.push(tg.to_string());
                        }
                    }
                }
            }
        }
        (title, tags, body)
    }

    fn resolve_note_import_target_list(&mut self, list_uid: Option<&str>) -> Result<String> {
        if let Some(luid) = list_uid.map(str::trim).filter(|s| !s.is_empty()) {
            let kind: Option<String> = self
                .conn
                .query_row("SELECT kind FROM lists WHERE uid = ?1", [luid], |r| r.get(0))
                .optional()?;
            if kind.as_deref() == Some("note") {
                return Ok(luid.to_string());
            }
        }
        let existing_note_list: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM lists WHERE kind = 'note' ORDER BY COALESCE(sort_order, 0) ASC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(uid) = existing_note_list {
            return Ok(uid);
        }
        let created = self.create_list("NOTES", Some("#6366f1"), Some("note"))?;
        Ok(created.uid)
    }

    fn import_single_note_file(
        &mut self,
        file_path: &Path,
        target_list_uid: &str,
        target_folder_uid: Option<&str>,
        data_dir: &Path,
        extra_tags: &[String],
        dup_policy: &str,
        summary: &mut NoteImportSummaryDto,
    ) -> Result<()> {
        let ext = file_path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "md" | "markdown" | "txt" | "pdf") {
            return Ok(());
        }
        let stem = file_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .trim()
            .to_string();

        let (title, mut tags, content, is_pdf) = if ext == "pdf" {
            (stem.clone(), Vec::new(), None, true)
        } else {
            let bytes = std::fs::read(file_path)
                .with_context(|| format!("reading note file {}", file_path.display()))?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let (fm_title, fm_tags, body) = Self::parse_simple_frontmatter(&text);
            (fm_title.unwrap_or_else(|| stem.clone()), fm_tags, Some(body), false)
        };
        for tg in extra_tags {
            let clean = tg.trim().trim_start_matches('#');
            if !clean.is_empty() && !tags.iter().any(|x| x.eq_ignore_ascii_case(clean)) {
                tags.push(clean.to_string());
            }
        }

        let existing_uid: Option<String> = self
            .conn
            .query_row(
                "SELECT uid FROM items
                 WHERE list_uid = ?1 AND COALESCE(folder_uid, '') = ?2 AND status = 'open' AND title = ?3
                 LIMIT 1",
                params![target_list_uid, target_folder_uid.unwrap_or(""), &title],
                |r| r.get(0),
            )
            .optional()?;

        let (effective_uid, effective_title) = match (existing_uid, dup_policy) {
            (Some(_), "skip") => {
                summary.skipped += 1;
                return Ok(());
            }
            (Some(uid), "overwrite") => {
                summary.notes_updated += 1;
                (Some(uid), title)
            }
            (Some(_), _) => (None, format!("{title} (copy)")),
            (None, _) => (None, title),
        };

        let is_new = effective_uid.is_none();
        let saved = self.upsert_item(UpsertItemInput {
            uid: effective_uid,
            kind: Some("note".into()),
            title: effective_title,
            desc: None,
            content,
            list_uid: target_list_uid.to_string(),
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(false),
            tags,
            start_at: None,
            due_at: None,
            all_day: Some(false),
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })?;
        if let Some(fuid) = target_folder_uid {
            let _ = self.set_item_folder(&saved.uid, Some(fuid))?;
        }
        if is_new {
            summary.notes_created += 1;
        }
        if is_pdf {
            self.attach_file_to_item(&saved.uid, file_path, data_dir)?;
            summary.pdfs_imported += 1;
        }
        summary.created_uids.push(saved.uid);
        Ok(())
    }

    pub fn import_note_files(
        &mut self,
        file_paths: &[PathBuf],
        list_uid: Option<&str>,
        folder_uid: Option<&str>,
        data_dir: &Path,
        extra_tags: &[String],
        dup_policy: &str,
    ) -> Result<NoteImportSummaryDto> {
        let target_list = self.resolve_note_import_target_list(list_uid)?;
        let mut summary = NoteImportSummaryDto {
            target_list_uid: target_list.clone(),
            ..Default::default()
        };
        for p in file_paths {
            if let Err(e) = self.import_single_note_file(
                p,
                &target_list,
                folder_uid,
                data_dir,
                extra_tags,
                dup_policy,
                &mut summary,
            ) {
                summary.errors.push(format!("{}: {e}", p.display()));
            }
        }
        Ok(summary)
    }

    pub fn import_note_folder(
        &mut self,
        dir_path: impl AsRef<Path>,
        list_uid: Option<&str>,
        parent_folder_uid: Option<&str>,
        data_dir: &Path,
        extra_tags: &[String],
        dup_policy: &str,
    ) -> Result<NoteImportSummaryDto> {
        let root = dir_path.as_ref();
        anyhow::ensure!(root.is_dir(), "Папка не найдена: {}", root.display());
        let target_list = self.resolve_note_import_target_list(list_uid)?;
        let mut summary = NoteImportSummaryDto {
            target_list_uid: target_list.clone(),
            ..Default::default()
        };
        let mut folder_cache: HashMap<(Option<String>, String), String> = HashMap::new();
        for f in self.list_note_folders(Some(&target_list))? {
            folder_cache.insert((f.parent_uid, f.name.to_lowercase()), f.uid);
        }

        let root_name = root
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Imported");
        let root_key = (parent_folder_uid.map(str::to_string), root_name.to_lowercase());
        let root_folder_uid = if let Some(u) = folder_cache.get(&root_key) {
            u.clone()
        } else {
            let nf = self.create_note_folder(&target_list, parent_folder_uid, root_name)?;
            folder_cache.insert(root_key, nf.uid.clone());
            summary.folders_created += 1;
            nf.uid
        };

        fn walk_import(
            db: &mut Database,
            dir: &Path,
            depth: usize,
            cur_folder_uid: &str,
            target_list: &str,
            folder_cache: &mut HashMap<(Option<String>, String), String>,
            data_dir: &Path,
            extra_tags: &[String],
            dup_policy: &str,
            summary: &mut NoteImportSummaryDto,
        ) -> Result<()> {
            if depth > 32 {
                summary.skipped += 1;
                return Ok(());
            }
            let Ok(rd) = std::fs::read_dir(dir) else { return Ok(()) };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let p = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                if matches!(name.as_str(), ".git" | ".obsidian" | "node_modules" | "__MACOSX") || name.starts_with('.') {
                    continue;
                }
                let Ok(ft) = entry.file_type() else {
                    summary.skipped += 1;
                    continue;
                };
                if ft.is_symlink() {
                    summary.skipped += 1;
                    continue;
                }
                if ft.is_dir() {
                    let key = (Some(cur_folder_uid.to_string()), name.to_lowercase());
                    let next_uid = if let Some(u) = folder_cache.get(&key) {
                        u.clone()
                    } else {
                        let nf = db.create_note_folder(target_list, Some(cur_folder_uid), &name)?;
                        folder_cache.insert(key, nf.uid.clone());
                        summary.folders_created += 1;
                        nf.uid
                    };
                    walk_import(db, &p, depth + 1, &next_uid, target_list, folder_cache, data_dir, extra_tags, dup_policy, summary)?;
                } else if ft.is_file() {
                    if let Err(e) = db.import_single_note_file(
                        &p,
                        target_list,
                        Some(cur_folder_uid),
                        data_dir,
                        extra_tags,
                        dup_policy,
                        summary,
                    ) {
                        summary.errors.push(format!("{}: {e}", p.display()));
                    }
                }
            }
            Ok(())
        }

        walk_import(
            self,
            root,
            0,
            &root_folder_uid,
            &target_list,
            &mut folder_cache,
            data_dir,
            extra_tags,
            dup_policy,
            &mut summary,
        )?;
        Ok(summary)
    }

    pub fn import_note_text(
        &mut self,
        title: Option<&str>,
        raw_text: &str,
        list_uid: Option<&str>,
        folder_uid: Option<&str>,
        extra_tags: &[String],
    ) -> Result<ItemDetailDto> {
        let target_list = self.resolve_note_import_target_list(list_uid)?;
        let (fm_title, mut tags, body) = Self::parse_simple_frontmatter(raw_text);
        for tg in extra_tags {
            let clean = tg.trim().trim_start_matches('#');
            if !clean.is_empty() && !tags.iter().any(|x| x.eq_ignore_ascii_case(clean)) {
                tags.push(clean.to_string());
            }
        }
        let derived_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or(fm_title)
            .or_else(|| {
                body.lines()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.trim().trim_start_matches('#').trim().chars().take(80).collect::<String>())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| "Новая заметка".into());
        let saved = self.upsert_item(UpsertItemInput {
            uid: None,
            kind: Some("note".into()),
            title: derived_title,
            desc: None,
            content: Some(body),
            list_uid: target_list,
            section_uid: None,
            parent_uid: None,
            priority: Some("none".into()),
            pinned: Some(false),
            tags,
            start_at: None,
            due_at: None,
            all_day: Some(false),
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })?;
        if let Some(fuid) = folder_uid.map(str::trim).filter(|s| !s.is_empty()) {
            return Ok(self.set_item_folder(&saved.uid, Some(fuid))?.unwrap_or(saved));
        }
        Ok(saved)
    }

    /// Formats any single task or note (including YAML frontmatter, body, checklists, subtasks, attachments)
    /// into clean, human-readable Markdown (`.md`).
    pub fn format_item_markdown(&self, uid: &str) -> Result<String> {
        let det = self
            .get_item_detail(uid)?
            .with_context(|| format!("item not found: {uid}"))?;
        let mut md = String::new();
        md.push_str("---\nschema_version: 2\n");
        md.push_str(&format!("uid: {}\nkind: {}\nstatus: {}\n", det.uid, det.kind, det.status));
        md.push_str(&format!("title: {:?}\n", det.title));
        if let Some(ln) = &det.list_name {
            md.push_str(&format!("list: {:?}\n", ln));
        }
        md.push_str(&format!("priority: {}\npinned: {}\n", det.priority, det.pinned));
        if let Some(st) = &det.start_at {
            md.push_str(&format!("start_at: {:?}\n", st));
        }
        if let Some(due) = &det.due_at {
            md.push_str(&format!("due_at: {:?}\nall_day: {}\n", due, det.all_day));
        }
        if let Some(rr) = &det.repeat_rrule {
            md.push_str(&format!("repeat_rrule: {:?}\n", rr));
        }
        if det.repeat_mode != "calendar" {
            md.push_str(&format!("repeat_mode: {}\n", det.repeat_mode));
        }
        if let Some(jb) = &det.jedi_box {
            md.push_str(&format!("jedi_box: {jb}\n"));
        }
        if det.is_green {
            md.push_str("is_green: true\n");
        }
        if det.is_project {
            md.push_str("is_project: true\n");
        }
        if let Some(du) = det.defer_until {
            md.push_str(&format!("defer_until: {du}\n"));
        }
        if !det.tags.is_empty() {
            md.push_str("tags:\n");
            for t in &det.tags {
                md.push_str(&format!("  - {t}\n"));
            }
        }
        md.push_str("---\n\n");
        md.push_str(&format!("# {}\n\n", det.title));

        let mut meta_parts: Vec<String> = Vec::new();
        if let Some(ln) = &det.list_name {
            meta_parts.push(format!("**Список:** {ln}"));
        }
        meta_parts.push(format!("**Статус:** {}", det.status));
        if det.priority != "none" {
            meta_parts.push(format!("**Приоритет:** {}", det.priority));
        }
        if let Some(due) = &det.due_at {
            meta_parts.push(format!("**Срок:** {due}"));
        }
        if det.focus_sessions > 0 {
            meta_parts.push(format!("**Помодоро:** {}", det.focus_sessions));
        }
        if !det.tags.is_empty() {
            let tg: Vec<String> = det.tags.iter().map(|t| format!("#{t}")).collect();
            meta_parts.push(format!("**Метки:** {}", tg.join(" ")));
        }
        if !meta_parts.is_empty() {
            md.push_str(&meta_parts.join(" · "));
            md.push_str("\n\n");
        }

        if let Some(body) = det.content.as_deref().or(det.desc.as_deref()) {
            let trimmed = body.trim();
            if !trimmed.is_empty() {
                md.push_str(trimmed);
                md.push_str("\n\n");
            }
        }

        if !det.checklist.is_empty() {
            md.push_str("## Чек-лист\n\n");
            for chk in &det.checklist {
                let mark = if chk.completed { "x" } else { " " };
                md.push_str(&format!("- [{mark}] {}\n", chk.title));
            }
            md.push('\n');
        }

        if !det.subtasks.is_empty() {
            md.push_str("## Подзадачи\n\n");
            self.append_subtasks_md(&det.uid, 0, &mut md)?;
            md.push('\n');
        }

        if !det.attachments.is_empty() {
            md.push_str("## Вложения\n\n");
            for att in &det.attachments {
                let name = att.file_name.as_deref().unwrap_or(&att.id);
                md.push_str(&format!("- `{name}` ({})\n", att.file_type));
            }
            md.push('\n');
        }

        Ok(md)
    }

    fn append_subtasks_md(&self, parent_uid: &str, depth: usize, md: &mut String) -> Result<()> {
        if depth > 6 {
            return Ok(());
        }
        let mut stmt = self.conn.prepare(
            "SELECT uid, title, status, due_at FROM items WHERE parent_uid = ?1 AND status != 'trashed' ORDER BY COALESCE(sort_order, 0) ASC, created_at ASC",
        )?;
        let rows = stmt
            .query_map([parent_uid], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        drop(stmt);

        let indent = "  ".repeat(depth);
        for (uid, title, status, due_at) in rows {
            let mark = if status == "completed" { "x" } else { " " };
            if let Some(d) = due_at {
                md.push_str(&format!("{indent}- [{mark}] {title} *(срок: {d})*\n"));
            } else {
                md.push_str(&format!("{indent}- [{mark}] {title}\n"));
            }
            self.append_subtasks_md(&uid, depth + 1, md)?;
        }
        Ok(())
    }

    /// Formats an entire list, smart view, or tag group as a structured Markdown document.
    pub fn format_view_markdown(
        &self,
        view: &SmartView,
        title: &str,
        tz_name: Option<&str>,
    ) -> Result<String> {
        let items = self.query_smart_view(view, 2000, 0, tz_name)?;
        let mut md = String::new();
        md.push_str(&format!("# {title}\n\n"));
        md.push_str(&format!(
            "> Экспорт TickLite · {} · Элементов: {}\n\n",
            chrono::Utc::now().to_rfc3339(),
            items.len()
        ));

        for summary in items {
            let mark = match summary.status.as_str() {
                "completed" => "x",
                "cancelled" => "-",
                _ => " ",
            };
            let mut badges: Vec<String> = Vec::new();
            if summary.priority != "none" {
                badges.push(format!("!{}", summary.priority));
            }
            if let Some(ln) = &summary.list_name {
                badges.push(ln.clone());
            }
            if let Some(d) = &summary.due_at {
                badges.push(d.clone());
            }
            for t in &summary.tags {
                badges.push(format!("#{t}"));
            }
            let suffix = if badges.is_empty() {
                String::new()
            } else {
                format!(" — *{}*", badges.join(" · "))
            };
            md.push_str(&format!("- [{mark}] **{}**{suffix}\n", summary.title));

            if let Ok(Some(det)) = self.get_item_detail(&summary.uid) {
                if let Some(body) = det.content.as_deref().or(det.desc.as_deref()) {
                    for line in body.trim().lines().take(20) {
                        md.push_str(&format!("  > {line}\n"));
                    }
                }
                for chk in &det.checklist {
                    let cm = if chk.completed { "x" } else { " " };
                    md.push_str(&format!("  - [{cm}] {}\n", chk.title));
                }
                for sub in &det.subtasks {
                    let sm = if sub.status == "completed" { "x" } else { " " };
                    md.push_str(&format!("  - [{sm}] {}\n", sub.title));
                }
            }
        }
        Ok(md)
    }

    /// Exports a single task or note directly into its list/folder directory inside an Obsidian Vault,
    /// updating `.ticklite-obsidian-manifest.json` so bidirectional sync stays consistent.
    pub fn export_item_to_obsidian(
        &self,
        uid: &str,
        vault_dir: impl AsRef<Path>,
        data_dir: &Path,
        prefs: &ObsidianSyncPrefsDto,
    ) -> Result<PathBuf> {
        let vault_root = vault_dir.as_ref();
        std::fs::create_dir_all(vault_root)?;
        let det = self
            .get_item_detail(uid)?
            .with_context(|| format!("Задача не найдена: {uid}"))?;
        let sb = self.get_sidebar_counts(None)?;
        let list_map: HashMap<String, ListDto> = sb.lists.into_iter().map(|l| (l.uid.clone(), l)).collect();
        let mut manifest = load_obsidian_manifest(vault_root);
        let mut used_paths: HashSet<String> = manifest
            .entries
            .iter()
            .filter(|(k, _)| k.as_str() != uid)
            .map(|(_, v)| v.rel_path.to_lowercase())
            .collect();

        let rel_path = compute_obsidian_rel_path(
            &det,
            list_map.get(&det.list_uid),
            prefs,
            &mut used_paths,
        );
        let (md, _copied) = render_obsidian_item_md(self, &det, list_map.get(&det.list_uid), vault_root, data_dir, prefs)?;
        let target_path = vault_root.join(rel_path_to_pathbuf(&rel_path));
        if let Some(prev) = manifest.entries.get(uid) {
            let prev_path = vault_root.join(rel_path_to_pathbuf(&prev.rel_path));
            if prev_path.is_file() {
                if let Ok(existing_bytes) = std::fs::read(&prev_path) {
                    let existing_sha = sha256_hex(&existing_bytes);
                    if existing_sha != prev.file_sha256 {
                        save_conflict_backup(vault_root, &prev.rel_path, "obsidian", &existing_bytes)?;
                    }
                }
            }
        }
        // Write new file atomically BEFORE removing the old path to prevent data loss on crash/error.
        atomic_write_file(&target_path, md.as_bytes())?;
        if let Some(prev) = manifest.entries.get(uid) {
            if prev.rel_path != rel_path {
                let old_path = vault_root.join(rel_path_to_pathbuf(&prev.rel_path));
                if old_path.is_file() {
                    let _ = std::fs::remove_file(old_path);
                }
            }
        }
        let sha = sha256_hex(md.as_bytes());
        let mtime_ms = file_mtime_ms(&target_path);
        manifest.entries.insert(
            uid.to_string(),
            ObsidianManifestEntry {
                rel_path,
                file_sha256: sha,
                file_mtime_ms: mtime_ms,
                item_updated_at: det.updated_at.clone().unwrap_or_default(),
            },
        );
        save_obsidian_manifest(vault_root, &manifest)?;
        Ok(target_path)
    }

    /// Two-way (bidirectional) synchronization between TickLite SQLite and an Obsidian Vault folder.
    /// Mirrors list/folder structure (`<Folder>/<List>/<Item>.md`), detects local Obsidian edits via SHA-256 + manifest,
    /// pulls edits back into SQLite + op_log, creates new items for `.md` files created in Obsidian,
    /// and preserves conflicts inside `_conflicts/`.
    pub fn sync_obsidian_vault(
        &mut self,
        vault_dir: impl AsRef<Path>,
        data_dir: &Path,
        prefs: &ObsidianSyncPrefsDto,
    ) -> Result<ObsidianSyncReportDto> {
        let vault_root = vault_dir.as_ref();
        std::fs::create_dir_all(vault_root)?;

        let mut report = ObsidianSyncReportDto {
            vault_dir: vault_root.to_string_lossy().to_string(),
            ..Default::default()
        };

        let mut manifest = load_obsidian_manifest(vault_root);
        let sb = self.get_sidebar_counts(None)?;
        let mut lists_by_uid: HashMap<String, ListDto> = HashMap::new();
        let mut lists_by_name_lower: HashMap<String, ListDto> = HashMap::new();
        for l in sb.lists {
            lists_by_name_lower.insert(l.name.to_lowercase(), l.clone());
            lists_by_name_lower.insert(sanitize_obsidian_segment(&l.name).to_lowercase(), l.clone());
            lists_by_uid.insert(l.uid.clone(), l);
        }

        let status_filter = if prefs.include_completed {
            "status IN ('open', 'completed')"
        } else {
            "status = 'open'"
        };
        let uids: Vec<String> = {
            let sql = format!("SELECT uid FROM items WHERE {status_filter} ORDER BY COALESCE(sort_order, 0) ASC, created_at ASC");
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };

        let mut active_items: HashMap<String, ItemDetailDto> = HashMap::with_capacity(uids.len());
        for uid in uids {
            if let Ok(Some(det)) = self.get_item_detail(&uid) {
                active_items.insert(uid, det);
            }
        }

        // Scan markdown files currently inside Obsidian vault
        let scanned_files = scan_obsidian_markdown_files(vault_root)?;
        let mut rel_to_uid_in_manifest: HashMap<String, String> = HashMap::new();
        for (uid, ent) in &manifest.entries {
            rel_to_uid_in_manifest.insert(ent.rel_path.to_lowercase(), uid.clone());
        }

        struct DiskMd {
            rel_path: String,
            abs_path: PathBuf,
            raw: String,
            sha: String,
            mtime_ms: i64,
            parsed: ParsedObsidianNote,
        }
        let mut disk_by_uid: HashMap<String, DiskMd> = HashMap::new();
        let mut new_disk_files: Vec<DiskMd> = Vec::new();

        for (rel_path, abs_path) in scanned_files {
            let Ok(raw) = std::fs::read_to_string(&abs_path) else {
                continue;
            };
            let sha = sha256_hex(raw.as_bytes());
            let mtime_ms = file_mtime_ms(&abs_path);
            let parsed = parse_obsidian_markdown(&raw);
            let resolved_uid = parsed
                .uid
                .clone()
                .or_else(|| rel_to_uid_in_manifest.get(&rel_path.to_lowercase()).cloned());
            let rec = DiskMd {
                rel_path,
                abs_path,
                raw,
                sha,
                mtime_ms,
                parsed,
            };
            if let Some(uid) = resolved_uid {
                disk_by_uid.insert(uid, rec);
            } else {
                new_disk_files.push(rec);
            }
        }

        let mut used_paths: HashSet<String> = HashSet::new();
        let mut path_owners: HashMap<String, String> = HashMap::new();
        for (item_uid, d) in &disk_by_uid {
            let key = d.rel_path.to_lowercase();
            used_paths.insert(key.clone());
            path_owners.insert(key, item_uid.clone());
        }

        // 1. Handle items tracked in manifest or present on disk with a known ticklite_uid
        let mut handled_uids: HashSet<String> = HashSet::new();
        let existing_db_uids: Vec<String> = active_items.keys().cloned().collect();
        for uid in existing_db_uids {
            let Some(det) = active_items.get(&uid).cloned() else {
                continue;
            };
            let man_entry = manifest.entries.get(&uid).cloned();
            let disk_opt = disk_by_uid.remove(&uid);

            match (man_entry, disk_opt) {
                (Some(man), Some(disk)) => {
                    handled_uids.insert(uid.clone());
                    let file_changed = disk.sha != man.file_sha256;
                    let cur_db_upd = det.updated_at.clone().unwrap_or_default();
                    let db_changed = cur_db_upd != man.item_updated_at;

                    if prefs.bidirectional_enabled && file_changed && !db_changed {
                        let moved_list_uid = infer_list_from_rel_path(
                            &disk.rel_path,
                            &man.rel_path,
                            &lists_by_name_lower,
                        );
                        let updated_det = apply_obsidian_pull_to_db(
                            self,
                            &det,
                            &disk.parsed,
                            moved_list_uid.as_deref(),
                        )?;
                        report.pulled += 1;
                        if disk.rel_path != man.rel_path {
                            report.moved += 1;
                        }
                        manifest.entries.insert(
                            uid,
                            ObsidianManifestEntry {
                                rel_path: disk.rel_path,
                                file_sha256: disk.sha,
                                file_mtime_ms: disk.mtime_ms,
                                item_updated_at: updated_det.updated_at.unwrap_or(cur_db_upd),
                            },
                        );
                    } else if prefs.bidirectional_enabled && file_changed && db_changed {
                        let db_ms = det.updated_at.as_deref().and_then(parse_rfc3339_ms).unwrap_or(0);
                        report.conflicts += 1;
                        if disk.mtime_ms > db_ms {
                            // Backup DB version to _conflicts and accept Obsidian version
                            let (db_md, _) = render_obsidian_item_md(
                                self,
                                &det,
                                lists_by_uid.get(&det.list_uid),
                                vault_root,
                                data_dir,
                                prefs,
                            )?;
                            save_conflict_backup(vault_root, &disk.rel_path, "db", db_md.as_bytes())?;
                            let moved_list_uid = infer_list_from_rel_path(
                                &disk.rel_path,
                                &man.rel_path,
                                &lists_by_name_lower,
                            );
                            let updated_det = apply_obsidian_pull_to_db(
                                self,
                                &det,
                                &disk.parsed,
                                moved_list_uid.as_deref(),
                            )?;
                            report.pulled += 1;
                            manifest.entries.insert(
                                uid,
                                ObsidianManifestEntry {
                                    rel_path: disk.rel_path,
                                    file_sha256: disk.sha,
                                    file_mtime_ms: disk.mtime_ms,
                                    item_updated_at: updated_det.updated_at.unwrap_or_default(),
                                },
                            );
                        } else {
                            // Backup Obsidian version to _conflicts and push DB version
                            save_conflict_backup(vault_root, &disk.rel_path, "obsidian", disk.raw.as_bytes())?;
                            let own_key = disk.rel_path.to_lowercase();
                            if path_owners.get(&own_key).map(String::as_str) == Some(uid.as_str()) {
                                used_paths.remove(&own_key);
                            }
                            let target_rel = compute_obsidian_rel_path(
                                &det,
                                lists_by_uid.get(&det.list_uid),
                                prefs,
                                &mut used_paths,
                            );
                            path_owners.insert(target_rel.to_lowercase(), uid.clone());
                            let (md, copied) = render_obsidian_item_md(
                                self,
                                &det,
                                lists_by_uid.get(&det.list_uid),
                                vault_root,
                                data_dir,
                                prefs,
                            )?;
                            report.attachments_copied += copied;
                            let target_abs = vault_root.join(rel_path_to_pathbuf(&target_rel));
                            atomic_write_file(&target_abs, md.as_bytes())?;
                            if target_rel != disk.rel_path {
                                let _ = std::fs::remove_file(&disk.abs_path);
                                report.moved += 1;
                            }
                            report.pushed += 1;
                            manifest.entries.insert(
                                uid,
                                ObsidianManifestEntry {
                                    rel_path: target_rel,
                                    file_sha256: sha256_hex(md.as_bytes()),
                                    file_mtime_ms: file_mtime_ms(&target_abs),
                                    item_updated_at: cur_db_upd,
                                },
                            );
                        }
                    } else if db_changed {
                        let own_key = disk.rel_path.to_lowercase();
                        if path_owners.get(&own_key).map(String::as_str) == Some(uid.as_str()) {
                            used_paths.remove(&own_key);
                        }
                        let target_rel = compute_obsidian_rel_path(
                            &det,
                            lists_by_uid.get(&det.list_uid),
                            prefs,
                            &mut used_paths,
                        );
                        path_owners.insert(target_rel.to_lowercase(), uid.clone());
                        let (md, copied) = render_obsidian_item_md(
                            self,
                            &det,
                            lists_by_uid.get(&det.list_uid),
                            vault_root,
                            data_dir,
                            prefs,
                        )?;
                        report.attachments_copied += copied;
                        let target_abs = vault_root.join(rel_path_to_pathbuf(&target_rel));
                        atomic_write_file(&target_abs, md.as_bytes())?;
                        if target_rel != disk.rel_path {
                            let _ = std::fs::remove_file(&disk.abs_path);
                            report.moved += 1;
                        }
                        report.pushed += 1;
                        manifest.entries.insert(
                            uid,
                            ObsidianManifestEntry {
                                rel_path: target_rel,
                                file_sha256: sha256_hex(md.as_bytes()),
                                file_mtime_ms: file_mtime_ms(&target_abs),
                                item_updated_at: cur_db_upd,
                            },
                        );
                    } else {
                        // Nothing changed, check if file moved between folders in Obsidian cleanly
                        if disk.rel_path != man.rel_path {
                            if prefs.bidirectional_enabled {
                                if let Some(moved_list_uid) = infer_list_from_rel_path(
                                    &disk.rel_path,
                                    &man.rel_path,
                                    &lists_by_name_lower,
                                ) {
                                    let updated_det = apply_obsidian_pull_to_db(
                                        self,
                                        &det,
                                        &disk.parsed,
                                        Some(&moved_list_uid),
                                    )?;
                                    report.moved += 1;
                                    report.pulled += 1;
                                    manifest.entries.insert(
                                        uid,
                                        ObsidianManifestEntry {
                                            rel_path: disk.rel_path,
                                            file_sha256: disk.sha,
                                            file_mtime_ms: disk.mtime_ms,
                                            item_updated_at: updated_det.updated_at.unwrap_or(cur_db_upd),
                                        },
                                    );
                                    continue;
                                }
                            }
                            manifest.entries.insert(
                                uid,
                                ObsidianManifestEntry {
                                    rel_path: disk.rel_path,
                                    file_sha256: disk.sha,
                                    file_mtime_ms: disk.mtime_ms,
                                    item_updated_at: cur_db_upd,
                                },
                            );
                        }
                        report.unchanged += 1;
                    }
                }
                (Some(_man), None) => {
                    // File was removed from Obsidian folder -> if DB wasn't updated newer, leave manifest cleanup or recreate if DB changed
                    // To avoid accidental data loss from Google Drive sync hiccups, recreate on push
                    handled_uids.insert(uid.clone());
                    let target_rel = compute_obsidian_rel_path(
                        &det,
                        lists_by_uid.get(&det.list_uid),
                        prefs,
                        &mut used_paths,
                    );
                    let (md, copied) = render_obsidian_item_md(
                        self,
                        &det,
                        lists_by_uid.get(&det.list_uid),
                        vault_root,
                        data_dir,
                        prefs,
                    )?;
                    report.attachments_copied += copied;
                    let target_abs = vault_root.join(rel_path_to_pathbuf(&target_rel));
                    atomic_write_file(&target_abs, md.as_bytes())?;
                    report.pushed += 1;
                    manifest.entries.insert(
                        uid,
                        ObsidianManifestEntry {
                            rel_path: target_rel,
                            file_sha256: sha256_hex(md.as_bytes()),
                            file_mtime_ms: file_mtime_ms(&target_abs),
                            item_updated_at: det.updated_at.unwrap_or_default(),
                        },
                    );
                }
                (None, Some(disk)) => {
                    // Existing DB item matches a file on disk by ticklite_uid without manifest
                    handled_uids.insert(uid.clone());
                    let file_mtime = disk.mtime_ms;
                    let db_ms = det.updated_at.as_deref().and_then(parse_rfc3339_ms).unwrap_or(0);
                    if prefs.bidirectional_enabled && file_mtime > db_ms + 2000 {
                        let updated_det = apply_obsidian_pull_to_db(self, &det, &disk.parsed, None)?;
                        report.pulled += 1;
                        manifest.entries.insert(
                            uid,
                            ObsidianManifestEntry {
                                rel_path: disk.rel_path,
                                file_sha256: disk.sha,
                                file_mtime_ms: disk.mtime_ms,
                                item_updated_at: updated_det.updated_at.unwrap_or_default(),
                            },
                        );
                    } else {
                        let (md, copied) = render_obsidian_item_md(
                            self,
                            &det,
                            lists_by_uid.get(&det.list_uid),
                            vault_root,
                            data_dir,
                            prefs,
                        )?;
                        report.attachments_copied += copied;
                        atomic_write_file(&disk.abs_path, md.as_bytes())?;
                        report.pushed += 1;
                        manifest.entries.insert(
                            uid,
                            ObsidianManifestEntry {
                                rel_path: disk.rel_path,
                                file_sha256: sha256_hex(md.as_bytes()),
                                file_mtime_ms: file_mtime_ms(&disk.abs_path),
                                item_updated_at: det.updated_at.unwrap_or_default(),
                            },
                        );
                    }
                }
                (None, None) => {
                    // Brand new DB item not yet in Obsidian
                    handled_uids.insert(uid.clone());
                    let target_rel = compute_obsidian_rel_path(
                        &det,
                        lists_by_uid.get(&det.list_uid),
                        prefs,
                        &mut used_paths,
                    );
                    let (md, copied) = render_obsidian_item_md(
                        self,
                        &det,
                        lists_by_uid.get(&det.list_uid),
                        vault_root,
                        data_dir,
                        prefs,
                    )?;
                    report.attachments_copied += copied;
                    let target_abs = vault_root.join(rel_path_to_pathbuf(&target_rel));
                    atomic_write_file(&target_abs, md.as_bytes())?;
                    report.pushed += 1;
                    manifest.entries.insert(
                        uid,
                        ObsidianManifestEntry {
                            rel_path: target_rel,
                            file_sha256: sha256_hex(md.as_bytes()),
                            file_mtime_ms: file_mtime_ms(&target_abs),
                            item_updated_at: det.updated_at.unwrap_or_default(),
                        },
                    );
                }
            }
        }

        // 2. Remove stale manifest entries whose DB items were trashed or completed (when !include_completed)
        let stale_uids: Vec<String> = manifest
            .entries
            .keys()
            .filter(|uid| !handled_uids.contains(*uid))
            .cloned()
            .collect();
        for suid in stale_uids {
            if let Some(ent) = manifest.entries.remove(&suid) {
                let abs = vault_root.join(rel_path_to_pathbuf(&ent.rel_path));
                if abs.is_file() {
                    if let Ok(cur_bytes) = std::fs::read(&abs) {
                        if sha256_hex(&cur_bytes) == ent.file_sha256 {
                            let _ = std::fs::remove_file(&abs);
                            report.removed += 1;
                        }
                    }
                }
            }
        }

        // 3. Create new TickLite items from brand-new `.md` files created in Obsidian
        if prefs.bidirectional_enabled {
            for disk in new_disk_files {
                let Some(title) = derive_title_from_disk(&disk.rel_path, &disk.parsed) else {
                    continue;
                };
                let (list_uid, kind) = resolve_or_create_list_from_obsidian_path(
                    self,
                    &disk.rel_path,
                    disk.parsed.kind.as_deref(),
                    &mut lists_by_uid,
                    &mut lists_by_name_lower,
                )?;
                let created = self.upsert_item(UpsertItemInput {
                    uid: None,
                    kind: Some(kind),
                    title,
                    desc: None,
                    content: disk.parsed.body.clone(),
                    list_uid,
                    section_uid: None,
                    parent_uid: None,
                    priority: disk.parsed.priority.clone(),
                    pinned: disk.parsed.pinned,
                    tags: disk.parsed.tags.clone(),
                    start_at: disk.parsed.start_at.clone(),
                    due_at: disk.parsed.due_at.clone(),
                    all_day: disk.parsed.all_day,
                    timezone: None,
                    repeat_rrule: disk.parsed.repeat_rrule.clone(),
                    reminders: None,
                })?;
                if !disk.parsed.checklist.is_empty() {
                    let chk_items: Vec<ChecklistItem> = disk
                        .parsed
                        .checklist
                        .iter()
                        .enumerate()
                        .map(|(idx, (t, done))| ChecklistItem {
                            id: format!("chk_{idx}_{}", Uuid::now_v7().simple()),
                            title: t.clone(),
                            completed: *done,
                            sort_order: idx as i64 * 1024,
                            completed_at: if *done { Some(Utc::now().to_rfc3339()) } else { None },
                            reminder_at: None,
                        })
                        .collect();
                    self.set_checklist(&created.uid, &chk_items)?;
                }
                let final_det = self.get_item_detail(&created.uid)?.unwrap_or(created);
                let (md, _) = render_obsidian_item_md(
                    self,
                    &final_det,
                    lists_by_uid.get(&final_det.list_uid),
                    vault_root,
                    data_dir,
                    prefs,
                )?;
                atomic_write_file(&disk.abs_path, md.as_bytes())?;
                manifest.entries.insert(
                    final_det.uid.clone(),
                    ObsidianManifestEntry {
                        rel_path: disk.rel_path,
                        file_sha256: sha256_hex(md.as_bytes()),
                        file_mtime_ms: file_mtime_ms(&disk.abs_path),
                        item_updated_at: final_det.updated_at.unwrap_or_default(),
                    },
                );
                report.created_from_obsidian += 1;
            }
        }

        save_obsidian_manifest(vault_root, &manifest)?;
        Ok(report)
    }

    /// Detects the standard TickTick Desktop SQLite database (`%APPDATA%\Tick_Tick\TickTick.db`).
    pub fn detect_ticktick_desktop_db() -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(appdata) = std::env::var_os("APPDATA") {
            candidates.push(PathBuf::from(appdata).join("Tick_Tick").join("TickTick.db"));
        }
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            candidates.push(
                PathBuf::from(home)
                    .join("AppData")
                    .join("Roaming")
                    .join("Tick_Tick")
                    .join("TickTick.db"),
            );
        }
        candidates.into_iter().find(|p| p.is_file())
    }

    /// Imports full multi-layer data directly from TickTick Desktop (`TickTick.db`)
    /// without external scripts or AI agents: lists & colors, sections, hierarchical tags & colors,
    /// tasks/notes/pinned/reminders/subtasks/checklists/attachments, habits & checkins, and focus stats.
    pub fn import_ticktick_desktop_db(&mut self, ticktick_db_path: impl AsRef<Path>) -> Result<ImportSummary> {
        let t0 = Instant::now();
        let src_path = ticktick_db_path.as_ref();
        anyhow::ensure!(
            src_path.is_file(),
            "Файл TickTick.db не найден: {}",
            src_path.display()
        );

        struct TempDirGuard(PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tmp_dir = std::env::temp_dir().join(format!("ticklite_tt_import_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp_dir)?;
        let _guard = TempDirGuard(tmp_dir.clone());

        let db_name = src_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("TickTick.db");
        let snap_db_path = tmp_dir.join(db_name);
        std::fs::copy(src_path, &snap_db_path)
            .with_context(|| format!("copying {}", src_path.display()))?;
        for suffix in ["-wal", "-shm"] {
            let sidecar = PathBuf::from(format!("{}{}", src_path.display(), suffix));
            if sidecar.is_file() {
                let _ = std::fs::copy(&sidecar, tmp_dir.join(format!("{db_name}{suffix}")));
            }
        }

        let src_conn = Connection::open_with_flags(
            &snap_db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .context("opening TickTick.db snapshot")?;

        let mut summary = ImportSummary {
            source_format: "ticktick_desktop_db".into(),
            ..Default::default()
        };

        let tx = self.conn.transaction()?;
        {
            let mut stmt_list = tx.prepare_cached(
                "INSERT INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order, folder_name, smart_list_visibility)
                 VALUES (?1, 'ticktick_db', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(uid) DO UPDATE SET name=excluded.name, kind=excluded.kind, color=COALESCE(excluded.color, lists.color), view_mode=COALESCE(excluded.view_mode, lists.view_mode), archived=excluded.archived, sort_order=COALESCE(excluded.sort_order, lists.sort_order), folder_name=COALESCE(excluded.folder_name, lists.folder_name), smart_list_visibility=excluded.smart_list_visibility",
            )?;
            let mut stmt_section = tx.prepare_cached(
                "INSERT INTO sections(uid, list_uid, name, sort_order) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(uid) DO UPDATE SET list_uid=excluded.list_uid, name=excluded.name, sort_order=excluded.sort_order",
            )?;
            let mut stmt_tag = tx.prepare_cached(
                "INSERT INTO tags(uid, name, label, parent_uid, color, sort_order, pinned)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
                 ON CONFLICT(uid) DO UPDATE SET name=excluded.name, label=excluded.label, parent_uid=COALESCE(excluded.parent_uid, tags.parent_uid), color=COALESCE(excluded.color, tags.color), sort_order=COALESCE(excluded.sort_order, tags.sort_order)",
            )?;
            let mut stmt_item = tx.prepare_cached(
                "INSERT INTO items(
                    uid, source, source_id, kind, status, title, desc_text, content, content_sha256,
                    list_uid, list_name, section_uid, section_name, parent_uid, children_uids_json,
                    priority, pinned, tags_text, tags_json, start_at, due_at, due_epoch_ms, all_day, timezone,
                    repeat_rrule, reminders_json, progress, focus_sessions, sort_order,
                    created_at, updated_at, completed_at, deleted_at, vault_rel_path
                 ) VALUES (
                    ?1, 'ticktick_db', ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                    ?8, ?9, ?10, ?11, ?12, ?13,
                    ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22,
                    ?23, ?24, ?25, ?26, ?27,
                    ?28, ?29, ?30, ?31, NULL
                 )
                 ON CONFLICT(uid) DO UPDATE SET
                    kind=excluded.kind, status=excluded.status, title=excluded.title,
                    desc_text=COALESCE(excluded.desc_text, items.desc_text),
                    content=COALESCE(excluded.content, items.content),
                    list_uid=excluded.list_uid, list_name=excluded.list_name,
                    section_uid=excluded.section_uid, section_name=excluded.section_name,
                    parent_uid=excluded.parent_uid, priority=excluded.priority,
                    pinned=CASE WHEN excluded.pinned=1 THEN 1 ELSE items.pinned END,
                    tags_text=excluded.tags_text, tags_json=excluded.tags_json,
                    start_at=excluded.start_at, due_at=excluded.due_at, due_epoch_ms=excluded.due_epoch_ms,
                    all_day=excluded.all_day, timezone=excluded.timezone,
                    repeat_rrule=excluded.repeat_rrule,
                    reminders_json=CASE WHEN excluded.reminders_json != '[]' THEN excluded.reminders_json ELSE items.reminders_json END,
                    focus_sessions=MAX(items.focus_sessions, excluded.focus_sessions),
                    updated_at=excluded.updated_at, completed_at=excluded.completed_at, deleted_at=excluded.deleted_at",
            )?;
            let mut stmt_del_chk = tx.prepare_cached("DELETE FROM checklist_items WHERE item_uid = ?1")?;
            let mut stmt_chk = tx.prepare_cached(
                "INSERT OR REPLACE INTO checklist_items(id, item_uid, title, completed, sort_order, completed_at, reminder_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            let mut stmt_del_itags = tx.prepare_cached("DELETE FROM item_tags WHERE item_uid = ?1")?;
            let mut stmt_itag = tx.prepare_cached("INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)")?;
            let mut stmt_del_att = tx.prepare_cached("DELETE FROM attachments WHERE item_uid = ?1")?;
            let mut stmt_att = tx.prepare_cached(
                "INSERT OR REPLACE INTO attachments(id, item_uid, ref_id, file_name, file_type, size_bytes, sha256, vault_rel_path, available) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8)",
            )?;

            // 1. Lists (ProjectModel + optional ProjectGroupModel folders)
            let mut folder_names: HashMap<String, String> = HashMap::new();
            if table_exists(&src_conn, "ProjectGroupModel") {
                if let Ok(mut s) = src_conn.prepare(
                    "SELECT COALESCE(CAST(id AS TEXT), ''), COALESCE(CAST(name AS TEXT), '') FROM ProjectGroupModel",
                ) {
                    if let Ok(rows) = s.query_map([], |r| {
                        Ok((
                            r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                            r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        ))
                    }) {
                        for row in rows.flatten() {
                            if !row.0.trim().is_empty() && !row.1.trim().is_empty() {
                                folder_names.insert(row.0, row.1);
                            }
                        }
                    }
                }
            }
            let has_proj_in_all = column_exists(&src_conn, "ProjectModel", "inAll");
            let has_proj_is_hide = column_exists(&src_conn, "ProjectModel", "Ishide");
            let has_proj_group_id = column_exists(&src_conn, "ProjectModel", "groupId");
            let mut list_names: HashMap<String, String> = HashMap::new();
            if table_exists(&src_conn, "ProjectModel") {
                let in_all_expr = if has_proj_in_all { "COALESCE(CAST(inAll AS INTEGER), 1)" } else { "1" };
                let is_hide_expr = if has_proj_is_hide { "COALESCE(CAST(Ishide AS INTEGER), 0)" } else { "0" };
                let group_expr = if has_proj_group_id { "CAST(groupId AS TEXT)" } else { "NULL" };
                let sql = format!(
                    "SELECT COALESCE(CAST(id AS TEXT), ''), COALESCE(CAST(name AS TEXT), 'Список'), COALESCE(CAST(Isinbox AS INTEGER), 0), color, viewMode, COALESCE(CAST(closed AS INTEGER), 0), sortOrder, kind, COALESCE(CAST(delete_status AS INTEGER), 0), {in_all_expr}, {is_hide_expr}, {group_expr} FROM ProjectModel"
                );
                let mut s = src_conn.prepare(&sql)?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_else(|| "Список".into()),
                        r.get::<_, Option<i64>>(2)?.unwrap_or(0) != 0,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<i64>>(5)?.unwrap_or(0) != 0,
                        r.get::<_, Option<i64>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, Option<i64>>(8)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(9)?.unwrap_or(1),
                        r.get::<_, Option<i64>>(10)?.unwrap_or(0),
                        r.get::<_, Option<String>>(11)?,
                    ))
                })?;
                for row_res in rows {
                    let (id, name, is_inbox, color, view_mode, closed, sort_order, kind_raw, deleted, in_all, is_hide, group_id) = row_res?;
                    if deleted != 0 || id.trim().is_empty() {
                        continue;
                    }
                    let kind = if kind_raw.as_deref().map(|k| k.eq_ignore_ascii_case("NOTE")).unwrap_or(false) {
                        "note"
                    } else {
                        "task"
                    };
                    let clean_name = if is_inbox && name == "Входящие" {
                        "Входящие (Inbox)".to_string()
                    } else if name.trim().is_empty() {
                        "Список".to_string()
                    } else {
                        name
                    };
                    let color_clean = color.filter(|c| !c.trim().is_empty());
                    let folder_name = group_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|g| !g.is_empty())
                        .and_then(|g| folder_names.get(g).cloned());
                    let smart_vis = if is_hide != 0 {
                        "hide_all"
                    } else if in_all == 0 {
                        "hide_in_all"
                    } else {
                        "all"
                    };
                    stmt_list.execute(params![
                        id,
                        clean_name,
                        kind,
                        color_clean,
                        view_mode,
                        if closed { 1 } else { 0 },
                        sort_order,
                        folder_name,
                        smart_vis
                    ])?;
                    list_names.insert(id, clean_name);
                    summary.lists += 1;
                    summary.total_entities += 1;
                }
            }

            // 2. Sections (ColumnModel)
            let mut section_names: HashMap<String, String> = HashMap::new();
            if table_exists(&src_conn, "ColumnModel") {
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(id AS TEXT), ''), COALESCE(CAST(projectId AS TEXT), ''), COALESCE(CAST(name AS TEXT), 'Секция'), sortOrder, COALESCE(CAST(deleted AS INTEGER), 0) FROM ColumnModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(2)?.unwrap_or_else(|| "Секция".into()),
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    ))
                })?;
                for row_res in rows {
                    let (id, list_uid, name, sort_order, deleted) = row_res?;
                    if deleted != 0 || id.trim().is_empty() || list_uid.trim().is_empty() {
                        continue;
                    }
                    stmt_section.execute(params![id, list_uid, name, sort_order])?;
                    section_names.insert(id, name);
                    summary.sections += 1;
                    summary.total_entities += 1;
                }
            }

            // 3. Tags (TagModel — preserves parent_uid and color)
            if table_exists(&src_conn, "TagModel") {
                let mut s = src_conn.prepare(
                    "SELECT name, label, parent, color, sortOrder, COALESCE(CAST(deleted AS INTEGER), 0) FROM TagModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                    ))
                })?;
                for row_res in rows {
                    let (name, label_raw, parent, color, sort_order, deleted) = row_res?;
                    if deleted != 0 || name.trim().is_empty() {
                        continue;
                    }
                    let label = if label_raw.trim().is_empty() {
                        name.clone()
                    } else {
                        label_raw
                    };
                    let uid = name.trim().to_lowercase();
                    let parent_uid = parent
                        .as_deref()
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                        .map(|p| p.to_lowercase());
                    let color_clean = color.filter(|c| !c.trim().is_empty());
                    stmt_tag.execute(params![uid, name, label, parent_uid, color_clean, sort_order])?;
                    summary.tags += 1;
                    summary.total_entities += 1;
                }
            }

            // Preload Checklist items, Reminders, Attachments, and Pomodoro counts by Task id
            let mut chk_map: HashMap<String, Vec<(String, String, bool, i64, Option<String>, Option<String>)>> = HashMap::new();
            if table_exists(&src_conn, "TaskDetailItemModel") {
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(id AS TEXT), ''), COALESCE(CAST(TaskServerId AS TEXT), ''), title, COALESCE(CAST(status AS INTEGER), 0), COALESCE(CAST(sortOrder AS INTEGER), 0), completedTime, snoozeReminderTime
                     FROM TaskDetailItemModel WHERE TaskServerId IS NOT NULL AND CAST(TaskServerId AS TEXT) != ''",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0,
                        r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                    ))
                })?;
                for row_res in rows {
                    let (mut id, tid, title, done, so, cat, rat) = row_res?;
                    if tid.trim().is_empty() {
                        continue;
                    }
                    if id.trim().is_empty() {
                        id = format!("chk_{}", Uuid::now_v7().simple());
                    }
                    chk_map.entry(tid).or_default().push((
                        id,
                        title,
                        done,
                        so,
                        cat.as_deref().and_then(normalize_ticktick_dt),
                        rat.as_deref().and_then(normalize_ticktick_dt),
                    ));
                }
            }

            let mut rem_map: HashMap<String, Vec<String>> = HashMap::new();
            if table_exists(&src_conn, "TaskReminderModel") {
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(taskserverid AS TEXT), ''), trigger FROM TaskReminderModel WHERE taskserverid IS NOT NULL AND CAST(taskserverid AS TEXT) != ''",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?,
                    ))
                })?;
                for row_res in rows {
                    let (tid, trig_opt) = row_res?;
                    if !tid.trim().is_empty() {
                        if let Some(trig) = trig_opt.filter(|t| !t.trim().is_empty()) {
                            rem_map.entry(tid).or_default().push(trig);
                        }
                    }
                }
            }

            let mut att_map: HashMap<String, Vec<(String, Option<String>, Option<String>, String, Option<i64>, Option<String>)>> = HashMap::new();
            if table_exists(&src_conn, "AttachmentModel") {
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(id AS TEXT), ''), refId, fileName, COALESCE(CAST(fileType AS TEXT), 'FILE'), size, localPath, COALESCE(CAST(taskId AS TEXT), ''), COALESCE(CAST(deleted AS INTEGER), 0)
                     FROM AttachmentModel WHERE taskId IS NOT NULL AND CAST(taskId AS TEXT) != ''",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?.unwrap_or_else(|| "FILE".into()),
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                        r.get::<_, Option<i64>>(7)?.unwrap_or(0),
                    ))
                })?;
                for row_res in rows {
                    let (mut id, ref_id, fname, ftype, size, lpath, tid, del) = row_res?;
                    if del == 0 && !tid.trim().is_empty() {
                        if id.trim().is_empty() {
                            id = format!("att_{}", Uuid::now_v7().simple());
                        }
                        att_map.entry(tid).or_default().push((id, ref_id, fname, ftype, size, lpath));
                    }
                }
            }

            let mut pomo_by_task: HashMap<String, i64> = HashMap::new();
            let mut total_pomo_cnt = 0i64;
            let mut total_pomo_secs = 0i64;
            if table_exists(&src_conn, "PomodoroSummaryModel") {
                let mut s = src_conn.prepare(
                    "SELECT taskId, COALESCE(CAST(count AS INTEGER), 0), COALESCE(CAST(PomoDuration AS INTEGER), 0), COALESCE(CAST(duration AS INTEGER), 0) FROM PomodoroSummaryModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    ))
                })?;
                for row_res in rows {
                    let (tid_opt, cnt, pdur, dur) = row_res?;
                    let secs = if pdur > 0 { pdur } else { dur };
                    total_pomo_cnt += cnt.max(0);
                    total_pomo_secs += secs.max(0);
                    if let Some(tid) = tid_opt.filter(|t| !t.trim().is_empty()) {
                        let est = if cnt > 0 { cnt } else if secs > 0 { (secs / 1500).max(1) } else { 0 };
                        if est > 0 {
                            *pomo_by_task.entry(tid).or_insert(0) += est;
                        }
                    }
                }
            }
            if total_pomo_cnt > 0 || total_pomo_secs > 0 {
                let total_min = total_pomo_secs / 60;
                tx.execute(
                    "UPDATE focus_stats_baseline SET total_count = MAX(total_count, ?1), total_minutes = MAX(total_minutes, ?2) WHERE id = 1",
                    params![total_pomo_cnt, total_min],
                )?;
                summary.baseline_pomo_count = total_pomo_cnt;
                summary.baseline_pomo_minutes = total_min;
            }

            // 4. Tasks & Notes (TaskModel)
            if table_exists(&src_conn, "TaskModel") {
                let mut s = src_conn.prepare(
                    "SELECT id, projectId, columnId, parentId, COALESCE(CAST(priority AS INTEGER), 0), COALESCE(CAST(title AS TEXT), ''),
                            desc, content, tag, startDate, dueDate, COALESCE(CAST(isAllDay AS INTEGER), 0), timeZone,
                            repeatFlag, reminder, progress, sortOrder, createdTime, modifiedTime,
                            completedTime, pinnedTime, COALESCE(CAST(status AS INTEGER), 0), COALESCE(CAST(deleted AS INTEGER), 0),
                            COALESCE(CAST(kind AS TEXT), 'TEXT'), childrenString
                     FROM TaskModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_else(|| "inbox".into()),
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<String>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                        r.get::<_, Option<i64>>(11)?.unwrap_or(0) != 0,
                        r.get::<_, Option<String>>(12)?,
                        r.get::<_, Option<String>>(13)?,
                        r.get::<_, Option<String>>(14)?,
                        r.get::<_, Option<i64>>(15)?,
                        r.get::<_, Option<i64>>(16)?,
                        r.get::<_, Option<String>>(17)?,
                        r.get::<_, Option<String>>(18)?,
                        r.get::<_, Option<String>>(19)?,
                        r.get::<_, Option<String>>(20)?,
                        r.get::<_, Option<i64>>(21)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(22)?.unwrap_or(0),
                        r.get::<_, Option<String>>(23)?.unwrap_or_else(|| "TEXT".into()),
                        r.get::<_, Option<String>>(24)?,
                    ))
                })?;

                for row_res in rows {
                    let (
                        uid,
                        mut list_uid,
                        col_id,
                        parent_id,
                        prio_tt,
                        title,
                        desc,
                        content,
                        tag_raw,
                        start_raw,
                        due_raw,
                        all_day,
                        tz,
                        repeat_rrule,
                        rem_single,
                        progress,
                        sort_order,
                        created_raw,
                        modified_raw,
                        completed_raw,
                        pinned_raw,
                        status_num,
                        deleted_num,
                        kind_raw,
                        children_raw,
                    ) = row_res?;

                    if uid.trim().is_empty() {
                        continue;
                    }
                    if list_uid.trim().is_empty() {
                        list_uid = "inbox".into();
                    }

                    let status = if deleted_num != 0 {
                        summary.trash_items += 1;
                        "trashed"
                    } else if status_num == 2 {
                        summary.completed_items += 1;
                        "completed"
                    } else if status_num == -1 {
                        summary.completed_items += 1;
                        "cancelled"
                    } else {
                        summary.open_items += 1;
                        "open"
                    };

                    let kind = match kind_raw.to_uppercase().as_str() {
                        "NOTE" => "note",
                        "CHECKLIST" => "checklist",
                        _ => "task",
                    };
                    let prio_int = match prio_tt {
                        5 => 3,
                        3 => 2,
                        1 => 1,
                        _ => 0,
                    };
                    let pinned = pinned_raw.as_deref().map(|p| !p.trim().is_empty()).unwrap_or(false);
                    let tags: Vec<String> = parse_ticktick_tag_field(tag_raw.as_deref());
                    let tags_json = serde_json::to_string(&tags)?;
                    let tags_text = tags.join(" ");

                    let mut reminders = rem_map.remove(&uid).unwrap_or_default();
                    if reminders.is_empty() {
                        if let Some(r1) = rem_single.filter(|s| !s.trim().is_empty()) {
                            reminders.push(r1);
                        }
                    }
                    let rem_json = serde_json::to_string(&reminders)?;

                    let start_at = start_raw.as_deref().and_then(normalize_ticktick_dt);
                    let due_at = due_raw.as_deref().and_then(normalize_ticktick_dt);
                    let due_ms = due_at.as_deref().and_then(parse_rfc3339_ms);
                    let created_at = created_raw.as_deref().and_then(normalize_ticktick_dt);
                    let updated_at = modified_raw.as_deref().and_then(normalize_ticktick_dt);
                    let completed_at = completed_raw.as_deref().and_then(normalize_ticktick_dt);
                    let deleted_at = if deleted_num != 0 { updated_at.clone() } else { None };
                    let section_uid = col_id.filter(|s| !s.trim().is_empty());
                    let section_name = section_uid.as_ref().and_then(|s| section_names.get(s)).cloned();
                    let list_name = list_names.get(&list_uid).cloned();
                    let parent_uid = parent_id.filter(|s| !s.trim().is_empty());
                    let children_json = children_raw
                        .as_deref()
                        .filter(|s| s.trim().starts_with('['))
                        .unwrap_or("[]")
                        .to_string();
                    let focus_sessions = pomo_by_task.get(&uid).copied().unwrap_or(0);
                    let content_sha = content
                        .as_deref()
                        .map(|c| hex::encode(Sha256::digest(c.as_bytes())));

                    stmt_item.execute(params![
                        uid,
                        kind,
                        status,
                        title,
                        desc,
                        content,
                        content_sha,
                        list_uid,
                        list_name,
                        section_uid,
                        section_name,
                        parent_uid,
                        children_json,
                        prio_int,
                        if pinned { 1 } else { 0 },
                        tags_text,
                        tags_json,
                        start_at,
                        due_at,
                        due_ms,
                        if all_day { 1 } else { 0 },
                        tz,
                        repeat_rrule.filter(|r| !r.trim().is_empty()),
                        rem_json,
                        progress,
                        focus_sessions,
                        sort_order,
                        created_at,
                        updated_at,
                        completed_at,
                        deleted_at
                    ])?;

                    if let Some(chks) = chk_map.remove(&uid) {
                        stmt_del_chk.execute([&uid])?;
                        for (cid, ctitle, cdone, cso, ccat, crat) in chks {
                            stmt_chk.execute(params![
                                cid,
                                uid,
                                ctitle,
                                if cdone { 1 } else { 0 },
                                cso,
                                ccat,
                                crat
                            ])?;
                        }
                    }

                    stmt_del_itags.execute([&uid])?;
                    for tg in &tags {
                        stmt_itag.execute(params![uid, tg.to_lowercase()])?;
                    }

                    if let Some(atts) = att_map.remove(&uid) {
                        stmt_del_att.execute([&uid])?;
                        for (aid, aref, afname, aftype, asize, alpath) in atts {
                            let avail = alpath
                                .as_deref()
                                .map(|p| Path::new(p).exists())
                                .unwrap_or(false);
                            stmt_att.execute(params![
                                aid,
                                uid,
                                aref,
                                afname,
                                aftype,
                                asize,
                                alpath,
                                if avail { 1 } else { 0 }
                            ])?;
                        }
                    }

                    summary.total_entities += 1;
                }
            }

            // 5. Habit sections, Habits & Checkins
            if table_exists(&src_conn, "HabitSectionModel") {
                let mut stmt_hs = tx.prepare_cached(
                    "INSERT INTO habit_sections(uid, raw_name, name, sort_order) VALUES (?1, ?2, ?2, ?3)
                     ON CONFLICT(uid) DO UPDATE SET name=excluded.name, sort_order=excluded.sort_order",
                )?;
                let mut s = src_conn.prepare("SELECT COALESCE(CAST(Id AS TEXT), ''), Name, SortOrder FROM HabitSectionModel")?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_else(|| "Привычки".into()),
                        r.get::<_, Option<i64>>(2)?,
                    ))
                })?;
                for row_res in rows {
                    let (id, raw_name, so) = row_res?;
                    if id.trim().is_empty() {
                        continue;
                    }
                    let clean_name = raw_name.trim_start_matches('_').to_string();
                    stmt_hs.execute(params![id, clean_name, so])?;
                    summary.habit_sections += 1;
                    summary.total_entities += 1;
                }
            }

            if table_exists(&src_conn, "HabitModel") {
                let has_h_icon = column_exists(&src_conn, "HabitModel", "IconRes");
                let has_h_color = column_exists(&src_conn, "HabitModel", "Color");
                let has_h_target = column_exists(&src_conn, "HabitModel", "TargetDays");
                let has_h_rec = column_exists(&src_conn, "HabitModel", "RecordEnable");
                let mut stmt_h = tx.prepare_cached(
                    "INSERT INTO habits(uid, name, section_uid, habit_type, goal, step, unit, repeat_rrule, reminders_json, total_checkins, status, encouragement, created_at, archived_at, icon, color, target_days, auto_journal)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                     ON CONFLICT(uid) DO UPDATE SET name=excluded.name, total_checkins=MAX(habits.total_checkins, excluded.total_checkins), status=excluded.status, icon=COALESCE(excluded.icon, habits.icon), color=COALESCE(excluded.color, habits.color), target_days=COALESCE(excluded.target_days, habits.target_days), auto_journal=excluded.auto_journal",
                )?;
                let icon_expr = if has_h_icon { "CAST(IconRes AS TEXT)" } else { "NULL" };
                let color_expr = if has_h_color { "CAST(Color AS TEXT)" } else { "NULL" };
                let target_expr = if has_h_target { "CAST(TargetDays AS INTEGER)" } else { "NULL" };
                let rec_expr = if has_h_rec { "COALESCE(CAST(RecordEnable AS INTEGER), 0)" } else { "0" };
                let sql = format!(
                    "SELECT COALESCE(CAST(Id AS TEXT), ''), Name, SectionId, Type, Goal, Step, Unit, RepeatRule, Reminder, COALESCE(CAST(TotalCheckIns AS INTEGER), 0), COALESCE(CAST(Status AS INTEGER), 0), Encouragement, CreatedTime, ArchivedTime, {icon_expr}, {color_expr}, {target_expr}, {rec_expr} FROM HabitModel"
                );
                let mut s = src_conn.prepare(&sql)?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_else(|| "Привычка".into()),
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<f64>>(4)?,
                        r.get::<_, Option<f64>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, Option<i64>>(9)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(10)?.unwrap_or(0),
                        r.get::<_, Option<String>>(11)?,
                        r.get::<_, Option<String>>(12)?,
                        r.get::<_, Option<String>>(13)?,
                        r.get::<_, Option<String>>(14)?,
                        r.get::<_, Option<String>>(15)?,
                        r.get::<_, Option<i64>>(16)?,
                        r.get::<_, Option<i64>>(17)?.unwrap_or(0),
                    ))
                })?;
                for row_res in rows {
                    let (id, name, sec_id, htype, goal, step, unit, rrule, rem_raw, tot, st_num, enc, cr_raw, ar_raw, icon_res, color_raw, target_days, rec_en) = row_res?;
                    if id.trim().is_empty() {
                        continue;
                    }
                    let rems: Vec<String> = rem_raw
                        .unwrap_or_default()
                        .split(',')
                        .map(str::trim)
                        .filter(|x| !x.is_empty())
                        .map(String::from)
                        .collect();
                    let rem_json = serde_json::to_string(&rems)?;
                    let status = if st_num == 0 { "active" } else { "archived" };
                    let mapped_icon = icon_res.as_deref().and_then(map_habit_icon_res);
                    let color_clean = color_raw.filter(|c| !c.trim().is_empty());
                    let td_clean = target_days.filter(|&d| d > 0);
                    stmt_h.execute(params![
                        id,
                        name,
                        sec_id,
                        htype,
                        goal,
                        step,
                        unit,
                        rrule,
                        rem_json,
                        tot,
                        status,
                        enc,
                        cr_raw.as_deref().and_then(normalize_ticktick_dt),
                        ar_raw.as_deref().and_then(normalize_ticktick_dt),
                        mapped_icon,
                        color_clean,
                        td_clean,
                        if rec_en != 0 { 1 } else { 0 },
                    ])?;
                    summary.habits += 1;
                    summary.total_entities += 1;
                }
            }

            if table_exists(&src_conn, "HabitCheckInModel") {
                let mut stmt_hc = tx.prepare_cached(
                    "INSERT INTO habit_checkins(uid, habit_uid, stamp, value, goal, status, checkin_at, op_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(uid) DO UPDATE SET value=excluded.value, status=excluded.status",
                )?;
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(Id AS TEXT), ''), COALESCE(CAST(HabitId AS TEXT), ''), COALESCE(CAST(CheckinStamp AS INTEGER), 0), COALESCE(CAST(Value AS REAL), 1.0), COALESCE(CAST(Goal AS REAL), 1.0), COALESCE(CAST(Status AS INTEGER), 2), CheckinTime, opTime FROM HabitCheckInModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        r.get::<_, Option<f64>>(3)?.unwrap_or(1.0),
                        r.get::<_, Option<f64>>(4)?.unwrap_or(1.0),
                        r.get::<_, Option<i64>>(5)?.unwrap_or(2),
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, Option<String>>(7)?,
                    ))
                })?;
                for row_res in rows {
                    let (id, hid, stamp, val, goal, st, cat, opat) = row_res?;
                    if id.trim().is_empty() || hid.trim().is_empty() {
                        continue;
                    }
                    stmt_hc.execute(params![
                        id,
                        hid,
                        stamp,
                        val,
                        goal,
                        st,
                        cat.as_deref().and_then(normalize_ticktick_dt),
                        opat.as_deref().and_then(normalize_ticktick_dt),
                    ])?;
                    summary.habit_checkins += 1;
                    summary.total_entities += 1;
                }
            }

            // 6. Habit Journal (HabitRecordModel)
            if table_exists(&src_conn, "HabitRecordModel") {
                let mut stmt_hj = tx.prepare_cached(
                    "INSERT INTO habit_journal(uid, habit_uid, stamp, mood, note, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
                     ON CONFLICT(uid) DO UPDATE SET note=excluded.note, mood=COALESCE(excluded.mood, habit_journal.mood), updated_at=excluded.updated_at",
                )?;
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(Id AS TEXT), ''), COALESCE(CAST(HabitId AS TEXT), ''), COALESCE(CAST(Stamp AS INTEGER), 0), Emoji, COALESCE(CAST(Content AS TEXT), ''), opTime, COALESCE(CAST(Deleted AS INTEGER), 0)
                     FROM HabitRecordModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<i64>>(6)?.unwrap_or(0),
                    ))
                })?;
                let now_fallback = Utc::now().to_rfc3339();
                for row_res in rows {
                    let (id, hid, stamp, emoji_num, content, op_time, deleted) = row_res?;
                    if deleted != 0 || id.trim().is_empty() || hid.trim().is_empty() {
                        continue;
                    }
                    let mood = emoji_num.and_then(|n| match n {
                        50..=59 => Some("😊".to_string()),
                        40..=49 => Some("🙂".to_string()),
                        30..=39 => Some("😐".to_string()),
                        20..=29 => Some("😔".to_string()),
                        1..=19 => Some("😫".to_string()),
                        _ => None,
                    });
                    let ts = op_time
                        .as_deref()
                        .and_then(normalize_ticktick_dt)
                        .unwrap_or_else(|| now_fallback.clone());
                    stmt_hj.execute(params![id, hid, stamp, mood, content, ts])?;
                    summary.habit_journal += 1;
                    summary.total_entities += 1;
                }
            }

            // 7. Detailed Focus Sessions (PomodoroModel + PomoTask)
            if table_exists(&src_conn, "PomodoroModel") {
                let mut pomo_task_map: HashMap<String, String> = HashMap::new();
                if table_exists(&src_conn, "PomoTask") {
                    if let Ok(mut s) = src_conn.prepare(
                        "SELECT COALESCE(CAST(PomoId AS TEXT), ''), COALESCE(CAST(TaskId AS TEXT), '') FROM PomoTask",
                    ) {
                        if let Ok(rows) = s.query_map([], |r| {
                            Ok((
                                r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                                r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                            ))
                        }) {
                            for (pid, tid) in rows.flatten() {
                                if !pid.trim().is_empty() && !tid.trim().is_empty() {
                                    pomo_task_map.entry(pid).or_insert(tid);
                                }
                            }
                        }
                    }
                }
                let mut stmt_fs = tx.prepare_cached(
                    "INSERT OR IGNORE INTO focus_sessions_log(id, item_uid, started_at, ended_at, duration_sec, mode, completed)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
                )?;
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(Id AS TEXT), ''), TaskSid, COALESCE(CAST(Status AS INTEGER), 0), StartTime, EndTime, COALESCE(CAST(Type AS INTEGER), 0), COALESCE(CAST(PauseDuration AS INTEGER), 0)
                     FROM PomodoroModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        r.get::<_, Option<i64>>(6)?.unwrap_or(0),
                    ))
                })?;
                for row_res in rows {
                    let (pid, task_sid, status, start_raw, end_raw, ptype, pause_sec) = row_res?;
                    if pid.trim().is_empty() || status != 1 {
                        continue;
                    }
                    let Some(started_at) = start_raw.as_deref().and_then(normalize_ticktick_dt) else {
                        continue;
                    };
                    let Some(ended_at) = end_raw.as_deref().and_then(normalize_ticktick_dt) else {
                        continue;
                    };
                    let s_ms = parse_rfc3339_ms(&started_at).unwrap_or(0);
                    let e_ms = parse_rfc3339_ms(&ended_at).unwrap_or(0);
                    let dur_sec = ((e_ms - s_ms) / 1000 - pause_sec.max(0)).max(60);
                    let item_uid = task_sid
                        .filter(|t| !t.trim().is_empty())
                        .or_else(|| pomo_task_map.get(&pid).cloned());
                    let mode = if ptype == 1 { "stopwatch" } else { "pomo" };
                    let changed = stmt_fs.execute(params![pid, item_uid, started_at, ended_at, dur_sec, mode])?;
                    if changed > 0 {
                        summary.focus_sessions += 1;
                        summary.total_entities += 1;
                    }
                }
            }

            // 8. Task Templates (TaskTemplateModel)
            if table_exists(&src_conn, "TaskTemplateModel") {
                let mut stmt_tpl = tx.prepare_cached(
                    "INSERT INTO task_templates(id, title, content, priority, tags_json, checklist_json, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 'none', ?4, ?5, ?6, ?6)
                     ON CONFLICT(id) DO UPDATE SET title=excluded.title, content=COALESCE(excluded.content, task_templates.content), tags_json=excluded.tags_json, checklist_json=excluded.checklist_json",
                )?;
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(Id AS TEXT), ''), COALESCE(CAST(Title AS TEXT), ''), Content, Desc, ItemsToString, TagsToString, CreatedTime
                     FROM TaskTemplateModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                    ))
                })?;
                let now_fallback = Utc::now().to_rfc3339();
                for row_res in rows {
                    let (id, title, content_opt, desc_opt, items_raw, tags_raw, cr_raw) = row_res?;
                    if id.trim().is_empty() || title.trim().is_empty() {
                        continue;
                    }
                    let combined_content = content_opt
                        .filter(|c| !c.trim().is_empty())
                        .or_else(|| desc_opt.filter(|d| !d.trim().is_empty()));
                    let checklist: Vec<String> = items_raw
                        .as_deref()
                        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|x| !x.trim().is_empty())
                        .collect();
                    let tags = parse_ticktick_tag_field(tags_raw.as_deref());
                    let cr = cr_raw
                        .as_deref()
                        .and_then(normalize_ticktick_dt)
                        .unwrap_or_else(|| now_fallback.clone());
                    stmt_tpl.execute(params![
                        id,
                        title.trim(),
                        combined_content,
                        serde_json::to_string(&tags)?,
                        serde_json::to_string(&checklist)?,
                        cr
                    ])?;
                    summary.task_templates += 1;
                    summary.total_entities += 1;
                }
            }

            // 9. Custom Filters (FilterModel)
            if table_exists(&src_conn, "FilterModel") {
                let mut stmt_flt = tx.prepare_cached(
                    "INSERT INTO custom_filters(id, name, color, list_uids_json, tags_json, priorities_json, date_scope, only_with_attachments, kind)
                     VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, 0, 'all')
                     ON CONFLICT(id) DO UPDATE SET name=excluded.name, list_uids_json=excluded.list_uids_json, tags_json=excluded.tags_json, priorities_json=excluded.priorities_json, date_scope=excluded.date_scope",
                )?;
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(id AS TEXT), ''), COALESCE(CAST(name AS TEXT), ''), rule, COALESCE(CAST(deleted AS INTEGER), 0)
                     FROM FilterModel",
                )?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    ))
                })?;
                for row_res in rows {
                    let (id, name, rule_raw, deleted) = row_res?;
                    if deleted != 0 || id.trim().is_empty() || name.trim().is_empty() {
                        continue;
                    }
                    let (list_uids, tags, priorities, date_scope) = parse_filter_rule_json(rule_raw.as_deref());
                    stmt_flt.execute(params![
                        id,
                        name.trim(),
                        serde_json::to_string(&list_uids)?,
                        serde_json::to_string(&tags)?,
                        serde_json::to_string(&priorities)?,
                        date_scope
                    ])?;
                    summary.custom_filters += 1;
                    summary.total_entities += 1;
                }
            }

            // 10. Search History (SearchHistoryModel)
            if table_exists(&src_conn, "SearchHistoryModel") {
                let mut stmt_sh = tx.prepare_cached(
                    "INSERT OR IGNORE INTO search_history(query, used_at) VALUES (?1, ?2)",
                )?;
                let mut s = src_conn.prepare(
                    "SELECT COALESCE(CAST(keyText AS TEXT), '') FROM SearchHistoryModel",
                )?;
                let rows = s.query_map([], |r| Ok(r.get::<_, Option<String>>(0)?.unwrap_or_default()))?;
                let now_iso = Utc::now().to_rfc3339();
                for row_res in rows {
                    let q = row_res?.trim().to_string();
                    if q.is_empty() {
                        continue;
                    }
                    let changed = stmt_sh.execute(params![q, now_iso])?;
                    if changed > 0 {
                        summary.search_history += 1;
                    }
                }
            }
        }

        Self::deduplicate_inbox_conn(&tx)?;
        tx.commit()?;
        summary.elapsed_ms = t0.elapsed().as_millis();
        Ok(summary)
    }

    /// Native RFC 4180 importer for official TickTick `backup.csv` exports (v7.x).
    /// Handles 6-line preamble, multiline `Content`, `▫`/`▪` checklist extraction, `parentId` linking,
    /// `Column Name` sections, `Tags`, and safe deduplication (`merge_preserve_rich = true`)
    /// so richer metadata already imported via `TickTick.db` or `entities.ndjson` is never clobbered.
    pub fn import_ticktick_csv(
        &mut self,
        csv_path: impl AsRef<Path>,
        merge_preserve_rich: bool,
    ) -> Result<ImportSummary> {
        let t0 = Instant::now();
        let path = csv_path.as_ref();
        let raw_bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let text_all = String::from_utf8_lossy(&raw_bytes);
        let stripped = text_all.trim_start_matches('\u{feff}');

        // Advance past official TickTick preamble to actual header row
        let mut header_byte_offset: Option<usize> = None;
        let mut offset = 0usize;
        for line in stripped.split_inclusive('\n') {
            let trimmed = line.trim();
            if trimmed.starts_with("\"Folder Name\"") || trimmed.starts_with("Folder Name,") {
                header_byte_offset = Some(offset);
                break;
            }
            offset += line.len();
        }
        let csv_slice = match header_byte_offset {
            Some(pos) => &stripped[pos..],
            None => anyhow::bail!("Не найдена шапка CSV формата TickTick (колонка Folder Name)"),
        };

        let mut rdr = csv::ReaderBuilder::new()
            .has_headers(true)
            .flexible(true)
            .from_reader(csv_slice.as_bytes());
        let headers = rdr.headers()?.clone();
        let col_idx = |name: &str| -> Option<usize> { headers.iter().position(|h| h == name) };

        let i_list = col_idx("List Name");
        let i_title = col_idx("Title").context("CSV missing Title column")?;
        let i_kind = col_idx("Kind");
        let i_tags = col_idx("Tags");
        let i_content = col_idx("Content");
        let i_is_chk = col_idx("Is Check list");
        let i_start = col_idx("Start Date");
        let i_due = col_idx("Due Date");
        let i_rem = col_idx("Reminder");
        let i_repeat = col_idx("Repeat");
        let i_prio = col_idx("Priority");
        let i_status = col_idx("Status");
        let i_created = col_idx("Created Time");
        let i_completed = col_idx("Completed Time");
        let i_order = col_idx("Order");
        let i_tz = col_idx("Timezone");
        let i_allday = col_idx("Is All Day");
        let i_col_name = col_idx("Column Name");
        let i_col_order = col_idx("Column Order");
        let i_view_mode = col_idx("View Mode");
        let i_task_id = col_idx("taskId");
        let i_parent_id = col_idx("parentId");
        let i_proj_kind = col_idx("projectKind");

        struct ParsedCsvRow {
            list_name: String,
            proj_kind: String,
            view_mode: Option<String>,
            col_name: Option<String>,
            col_order: Option<i64>,
            title: String,
            kind: String,
            tags: Vec<String>,
            content: Option<String>,
            checklist: Vec<(String, bool)>,
            start_at: Option<String>,
            due_at: Option<String>,
            reminders: Vec<String>,
            repeat_rrule: Option<String>,
            priority: i32,
            status: String,
            created_at: Option<String>,
            completed_at: Option<String>,
            sort_order: Option<i64>,
            timezone: Option<String>,
            all_day: bool,
            csv_task_id: String,
            csv_parent_id: String,
        }

        let mut parsed_rows: Vec<ParsedCsvRow> = Vec::new();
        for rec_res in rdr.records() {
            let rec = rec_res?;
            let get = |idx_opt: Option<usize>| -> &str {
                idx_opt.and_then(|i| rec.get(i)).unwrap_or("")
            };
            let title_raw = get(Some(i_title));
            let list_raw = get(i_list).trim().to_string();
            let csv_task_id = get(i_task_id).trim().to_string();
            let csv_parent_id = get(i_parent_id).trim().to_string();
            let kind_str = get(i_kind).trim();
            let proj_kind = get(i_proj_kind).trim().to_string();
            let kind = if kind_str.eq_ignore_ascii_case("NOTE") || proj_kind.eq_ignore_ascii_case("NOTE") {
                "note".to_string()
            } else if kind_str.eq_ignore_ascii_case("CHECKLIST") || get(i_is_chk).trim().eq_ignore_ascii_case("Y") {
                "checklist".to_string()
            } else {
                "task".to_string()
            };

            let tags: Vec<String> = get(i_tags)
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();

            let raw_content = get(i_content);
            let is_chk_flag = get(i_is_chk).trim().eq_ignore_ascii_case("Y")
                || kind == "checklist"
                || raw_content.lines().any(|l| {
                    let s = l.trim_start();
                    s.starts_with('\u{25ab}') || s.starts_with('\u{25aa}')
                });
            let (clean_content, checklist) = if is_chk_flag && !raw_content.is_empty() {
                split_csv_checklist_content(raw_content)
            } else if raw_content.trim().is_empty() {
                (None, Vec::new())
            } else {
                (Some(raw_content.to_string()), Vec::new())
            };

            let status = match get(i_status).trim() {
                "2" => "completed",
                "-1" => "cancelled",
                _ => "open",
            }
            .to_string();
            let priority = match get(i_prio).trim() {
                "5" => 3,
                "3" => 2,
                "1" => 1,
                _ => 0,
            };
            let reminders: Vec<String> = get(i_rem)
                .split(&['\n', ','][..])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();

            parsed_rows.push(ParsedCsvRow {
                list_name: if list_raw.is_empty() { "Inbox".into() } else { list_raw },
                proj_kind: if proj_kind.eq_ignore_ascii_case("NOTE") { "note".into() } else { "task".into() },
                view_mode: Some(get(i_view_mode).trim().to_string()).filter(|s| !s.is_empty()),
                col_name: Some(get(i_col_name).trim().to_string()).filter(|s| !s.is_empty()),
                col_order: get(i_col_order).trim().parse::<i64>().ok(),
                title: title_raw.replace('\r', "\n").trim().to_string(),
                kind,
                tags,
                content: clean_content,
                checklist,
                start_at: normalize_ticktick_dt(get(i_start)),
                due_at: normalize_ticktick_dt(get(i_due)),
                reminders,
                repeat_rrule: Some(get(i_repeat).trim().to_string()).filter(|s| !s.is_empty()),
                priority,
                status,
                created_at: normalize_ticktick_dt(get(i_created)),
                completed_at: normalize_ticktick_dt(get(i_completed)),
                sort_order: get(i_order).trim().parse::<i64>().ok(),
                timezone: Some(get(i_tz).trim().to_string()).filter(|s| !s.is_empty()),
                all_day: get(i_allday).trim().eq_ignore_ascii_case("true"),
                csv_task_id,
                csv_parent_id,
            });
        }

        let mut summary = ImportSummary {
            source_format: "ticktick_csv".into(),
            ..Default::default()
        };
        let default_inbox = self.default_inbox_uid()?;

        let tx = self.conn.transaction()?;
        {
            // Existing lists by lowercase name -> uid
            let mut list_by_name: HashMap<String, String> = HashMap::new();
            {
                let mut s = tx.prepare("SELECT uid, name FROM lists")?;
                let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                for r in rows {
                    let (u, n) = r?;
                    list_by_name.insert(n.to_lowercase(), u);
                }
            }
            list_by_name.entry("inbox".into()).or_insert_with(|| default_inbox.clone());
            list_by_name
                .entry("входящие".into())
                .or_insert_with(|| default_inbox.clone());
            list_by_name
                .entry("входящие (inbox)".into())
                .or_insert_with(|| default_inbox.clone());

            // Existing items index for safe merge deduplication: (norm_title, created_19, list_uid) -> uid
            let mut existing_key_to_uid: HashMap<(String, String, String), String> = HashMap::new();
            {
                let mut s = tx.prepare("SELECT uid, title, created_at, list_uid FROM items")?;
                let rows = s.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })?;
                for r in rows {
                    let (u, t, ca, luid) = r?;
                    let c19 = ca.unwrap_or_default().chars().take(19).collect::<String>();
                    existing_key_to_uid.insert((t.replace('\r', "\n").trim().to_string(), c19, luid), u);
                }
            }

            let mut section_by_key: HashMap<(String, String), String> = HashMap::new();
            {
                let mut s = tx.prepare("SELECT uid, list_uid, name FROM sections")?;
                let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
                for r in rows {
                    let (u, lu, n) = r?;
                    section_by_key.insert((lu, n.to_lowercase()), u);
                }
            }

            let mut existing_tags: HashSet<String> = HashSet::new();
            {
                let mut s = tx.prepare("SELECT uid FROM tags")?;
                let rows = s.query_map([], |r| r.get::<_, String>(0))?;
                for r in rows {
                    existing_tags.insert(r?.to_lowercase());
                }
            }

            // First pass: assign/resolve list UIDs & item UIDs so parentId links resolve in pass 2
            let mut list_uids_for_rows: Vec<String> = Vec::with_capacity(parsed_rows.len());
            let mut item_uids_for_rows: Vec<Option<String>> = Vec::with_capacity(parsed_rows.len());
            let mut csv_id_to_uid: HashMap<String, String> = HashMap::new();

            let mut stmt_ins_list = tx.prepare_cached(
                "INSERT OR IGNORE INTO lists(uid, source, source_id, name, kind, color, view_mode, archived, sort_order)
                 VALUES (?1, 'ticktick_csv', ?1, ?2, ?3, NULL, ?4, 0, 0)",
            )?;
            let mut stmt_ins_sec = tx.prepare_cached(
                "INSERT OR IGNORE INTO sections(uid, list_uid, name, sort_order) VALUES (?1, ?2, ?3, ?4)",
            )?;
            let mut stmt_ins_tag = tx.prepare_cached(
                "INSERT OR IGNORE INTO tags(uid, name, label, parent_uid, color, sort_order, pinned) VALUES (?1, ?2, ?2, NULL, NULL, 0, 0)",
            )?;

            for r in &parsed_rows {
                let l_key = r.list_name.to_lowercase();
                let list_uid = if let Some(u) = list_by_name.get(&l_key) {
                    u.clone()
                } else {
                    let new_luid = format!("csv_list_{}", short_sha(&l_key));
                    stmt_ins_list.execute(params![new_luid, r.list_name, r.proj_kind, r.view_mode])?;
                    list_by_name.insert(l_key, new_luid.clone());
                    summary.lists += 1;
                    summary.total_entities += 1;
                    new_luid
                };
                list_uids_for_rows.push(list_uid.clone());

                if let Some(ref sec_name) = r.col_name {
                    let s_key = (list_uid.clone(), sec_name.to_lowercase());
                    if !section_by_key.contains_key(&s_key) {
                        let new_suid = format!("csv_sec_{}", short_sha(&format!("{list_uid}:{sec_name}")));
                        stmt_ins_sec.execute(params![new_suid, list_uid, sec_name, r.col_order])?;
                        section_by_key.insert(s_key, new_suid);
                        summary.sections += 1;
                        summary.total_entities += 1;
                    }
                }

                for tg in &r.tags {
                    let tg_uid = tg.to_lowercase();
                    if existing_tags.insert(tg_uid.clone()) {
                        stmt_ins_tag.execute(params![tg_uid, tg])?;
                        summary.tags += 1;
                        summary.total_entities += 1;
                    }
                }

                let c19 = r
                    .created_at
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .take(19)
                    .collect::<String>();
                let dedup_key = (r.title.clone(), c19, list_uid.clone());
                if let Some(existing_uid) = existing_key_to_uid.get(&dedup_key) {
                    if !r.csv_task_id.is_empty() {
                        csv_id_to_uid.insert(r.csv_task_id.clone(), existing_uid.clone());
                    }
                    if merge_preserve_rich {
                        summary.skipped_duplicates += 1;
                        item_uids_for_rows.push(None);
                        continue;
                    }
                    item_uids_for_rows.push(Some(existing_uid.clone()));
                } else {
                    let uid = format!(
                        "csv_{}",
                        short_sha(&format!(
                            "{}:{}:{}:{}",
                            r.csv_task_id,
                            r.title,
                            r.created_at.as_deref().unwrap_or(""),
                            list_uid
                        ))
                    );
                    if !r.csv_task_id.is_empty() {
                        csv_id_to_uid.insert(r.csv_task_id.clone(), uid.clone());
                    }
                    existing_key_to_uid.insert(dedup_key, uid.clone());
                    item_uids_for_rows.push(Some(uid));
                }
            }

            let mut stmt_item = tx.prepare_cached(
                "INSERT INTO items(
                    uid, source, source_id, kind, status, title, desc_text, content, content_sha256,
                    list_uid, list_name, section_uid, section_name, parent_uid, children_uids_json,
                    priority, pinned, tags_text, tags_json, start_at, due_at, due_epoch_ms, all_day, timezone,
                    repeat_rrule, reminders_json, progress, focus_sessions, sort_order,
                    created_at, updated_at, completed_at, deleted_at, vault_rel_path
                 ) VALUES (
                    ?1, 'ticktick_csv', ?2, ?3, ?4, ?5, NULL, ?6, ?7,
                    ?8, ?9, ?10, ?11, ?12, '[]',
                    ?13, 0, ?14, ?15, ?16, ?17, ?18, ?19, ?20,
                    ?21, ?22, NULL, 0, ?23,
                    ?24, ?25, ?26, NULL, NULL
                 )
                 ON CONFLICT(uid) DO UPDATE SET
                    status=excluded.status, title=excluded.title, content=excluded.content,
                    list_uid=excluded.list_uid, list_name=excluded.list_name,
                    section_uid=excluded.section_uid, section_name=excluded.section_name,
                    parent_uid=excluded.parent_uid, priority=excluded.priority,
                    tags_text=excluded.tags_text, tags_json=excluded.tags_json,
                    start_at=excluded.start_at, due_at=excluded.due_at, due_epoch_ms=excluded.due_epoch_ms,
                    all_day=excluded.all_day, timezone=excluded.timezone,
                    repeat_rrule=excluded.repeat_rrule, reminders_json=excluded.reminders_json,
                    completed_at=excluded.completed_at",
            )?;
            let mut stmt_chk = tx.prepare_cached(
                "INSERT OR REPLACE INTO checklist_items(id, item_uid, title, completed, sort_order, completed_at, reminder_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL)",
            )?;
            let mut stmt_itag = tx.prepare_cached("INSERT OR IGNORE INTO item_tags(item_uid, tag_uid) VALUES (?1, ?2)")?;

            let now_iso = Utc::now().to_rfc3339();
            for ((r, list_uid), uid_opt) in parsed_rows
                .into_iter()
                .zip(list_uids_for_rows.into_iter())
                .zip(item_uids_for_rows.into_iter())
            {
                let Some(uid) = uid_opt else {
                    continue;
                };
                match r.status.as_str() {
                    "open" => summary.open_items += 1,
                    _ => summary.completed_items += 1,
                }
                summary.total_entities += 1;

                let sec_uid = r
                    .col_name
                    .as_ref()
                    .and_then(|sn| section_by_key.get(&(list_uid.clone(), sn.to_lowercase())).cloned());
                let parent_uid = if r.csv_parent_id.is_empty() {
                    None
                } else {
                    csv_id_to_uid.get(&r.csv_parent_id).cloned()
                };
                let tags_json = serde_json::to_string(&r.tags)?;
                let tags_text = r.tags.join(" ");
                let rem_json = serde_json::to_string(&r.reminders)?;
                let due_ms = r.due_at.as_deref().and_then(parse_rfc3339_ms);
                let content_sha = r
                    .content
                    .as_deref()
                    .map(|c| hex::encode(Sha256::digest(c.as_bytes())));

                stmt_item.execute(params![
                    uid,
                    r.csv_task_id,
                    r.kind,
                    r.status,
                    r.title,
                    r.content,
                    content_sha,
                    list_uid,
                    r.list_name,
                    sec_uid,
                    r.col_name,
                    parent_uid,
                    r.priority,
                    tags_text,
                    tags_json,
                    r.start_at,
                    r.due_at,
                    due_ms,
                    if r.all_day { 1 } else { 0 },
                    r.timezone,
                    r.repeat_rrule,
                    rem_json,
                    r.sort_order,
                    r.created_at,
                    now_iso,
                    r.completed_at
                ])?;

                for (idx, (ctitle, cdone)) in r.checklist.into_iter().enumerate() {
                    let cid = format!("{uid}_chk_{idx}");
                    stmt_chk.execute(params![
                        cid,
                        uid,
                        ctitle,
                        if cdone { 1 } else { 0 },
                        (idx as i64) * 1024
                    ])?;
                }
                for tg in &r.tags {
                    stmt_itag.execute(params![uid, tg.to_lowercase()])?;
                }
            }
        }

        Self::deduplicate_inbox_conn(&tx)?;
        tx.commit()?;
        summary.elapsed_ms = t0.elapsed().as_millis();
        Ok(summary)
    }
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
        != 0
}

fn column_exists(conn: &Connection, table: &str, col: &str) -> bool {
    let Ok(mut stmt) = conn.prepare(&format!("PRAGMA table_info([{table}])")) else {
        return false;
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) else {
        return false;
    };
    let found = rows.flatten().any(|name| name.eq_ignore_ascii_case(col));
    found
}

fn map_habit_icon_res(raw: &str) -> Option<String> {
    let key = raw.trim().to_lowercase();
    if key.is_empty() {
        return None;
    }
    let emoji = if key.contains("early_to_bed") || key.contains("sleep") {
        "🛌"
    } else if key.contains("plan") || key.contains("check") || key.contains("task") {
        "✅"
    } else if key.contains("quit") || key.contains("drink") || key.contains("smoke") {
        "🚫"
    } else if key.contains("water") || key.contains("hydrat") {
        "💧"
    } else if key.contains("run") || key.contains("walk") || key.contains("step") {
        "🏃"
    } else if key.contains("read") || key.contains("book") || key.contains("study") {
        "📖"
    } else if key.contains("meditat") || key.contains("yoga") || key.contains("breath") {
        "🧘"
    } else if key.contains("gym") || key.contains("exercise") || key.contains("workout") || key.contains("sport") {
        "💪"
    } else if key.contains("music") || key.contains("guitar") {
        "🎵"
    } else if key.contains("write") || key.contains("journal") || key.contains("diary") {
        "📝"
    } else if key.contains("medicine") || key.contains("pill") || key.contains("vitamin") {
        "💊"
    } else {
        return None;
    };
    Some(emoji.to_string())
}

fn parse_filter_rule_json(raw: Option<&str>) -> (Vec<String>, Vec<String>, Vec<String>, String) {
    let mut lists = Vec::new();
    let mut tags = Vec::new();
    let mut prios = Vec::new();
    let mut date_scope = "any".to_string();
    let Some(s) = raw.map(str::trim).filter(|s| s.starts_with('{')) else {
        return (lists, tags, prios, date_scope);
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(s) else {
        return (lists, tags, prios, date_scope);
    };
    let collect_arr = |node: &serde_json::Value, key: &str| -> Vec<String> {
        node.get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from).or_else(|| x.as_i64().map(|n| n.to_string())))
                    .collect()
            })
            .unwrap_or_default()
    };
    if let Some(conds) = val.get("and").or_else(|| val.get("or")).and_then(|v| v.as_array()) {
        for c in conds {
            match c.get("conditionName").and_then(|v| v.as_str()).unwrap_or("") {
                "project" => lists.extend(collect_arr(c, "or")),
                "tag" => tags.extend(collect_arr(c, "or")),
                "priority" => {
                    for p in collect_arr(c, "or") {
                        let mapped = match p.as_str() {
                            "5" | "high" => "high",
                            "3" | "medium" => "medium",
                            "1" | "low" => "low",
                            _ => continue,
                        };
                        prios.push(mapped.to_string());
                    }
                }
                "dueDate" => {
                    let or_vals = collect_arr(c, "or");
                    if or_vals.iter().any(|x| x == "today") {
                        date_scope = "today".into();
                    } else if or_vals.iter().any(|x| x == "overdue") {
                        date_scope = "overdue".into();
                    } else if or_vals.iter().any(|x| x.contains("7") || x == "week") {
                        date_scope = "next7".into();
                    } else if or_vals.iter().any(|x| x == "noDate") {
                        date_scope = "nodate".into();
                    }
                }
                _ => {}
            }
        }
    }
    (lists, tags, prios, date_scope)
}

fn short_sha(input: &str) -> String {
    let hex = hex::encode(Sha256::digest(input.as_bytes()));
    hex.chars().take(16).collect()
}

pub fn normalize_ticktick_dt(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.with_timezone(&Utc).to_rfc3339());
    }
    // Format like 2025-11-15T09:00:00+0000 or 2025-11-15T09:00:00.000+0000
    for fmt in [
        "%Y-%m-%dT%H:%M:%S%z",
        "%Y-%m-%dT%H:%M:%S%.f%z",
        "%Y-%m-%d %H:%M:%S%z",
    ] {
        if let Ok(dt) = DateTime::parse_from_str(s, fmt) {
            return Some(dt.with_timezone(&Utc).to_rfc3339());
        }
    }
    // SQLite UTC naive strings in TickTick.db
    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(ndt.and_utc().to_rfc3339());
        }
    }
    None
}

fn parse_ticktick_tag_field(raw: Option<&str>) -> Vec<String> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    if s.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<Vec<String>>(s) {
            return v.into_iter().filter(|x| !x.trim().is_empty()).collect();
        }
    }
    s.split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(String::from)
        .collect()
}

fn split_csv_checklist_content(raw: &str) -> (Option<String>, Vec<(String, bool)>) {
    let mut prose: Vec<String> = Vec::new();
    let mut checks: Vec<(String, bool)> = Vec::new();
    for line in raw.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix('\u{25ab}') {
            let t = rest.trim();
            if !t.is_empty() {
                checks.push((t.to_string(), false));
            }
        } else if let Some(rest) = trimmed.strip_prefix('\u{25aa}') {
            let t = rest.trim();
            if !t.is_empty() {
                checks.push((t.to_string(), true));
            }
        } else if !line.trim().is_empty() {
            prose.push(line.to_string());
        }
    }
    let content_opt = if prose.is_empty() {
        None
    } else {
        Some(prose.join("\n"))
    };
    (content_opt, checks)
}

// ---------------------------------------------------------------------------
// Bidirectional Obsidian Vault Sync Helpers
// ---------------------------------------------------------------------------

const OBSIDIAN_MANIFEST_FILE: &str = ".ticklite-obsidian-manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct ObsidianManifestFile {
    version: u32,
    entries: HashMap<String, ObsidianManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct ObsidianManifestEntry {
    rel_path: String,
    file_sha256: String,
    file_mtime_ms: i64,
    item_updated_at: String,
}

#[derive(Debug, Clone, Default)]
struct ParsedObsidianNote {
    uid: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    title: Option<String>,
    priority: Option<String>,
    pinned: Option<bool>,
    start_at: Option<String>,
    due_at: Option<String>,
    all_day: Option<bool>,
    repeat_rrule: Option<String>,
    tags: Vec<String>,
    body: Option<String>,
    checklist: Vec<(String, bool)>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn file_mtime_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn rel_path_to_pathbuf(rel: &str) -> PathBuf {
    let mut pb = PathBuf::new();
    for seg in rel.split('/').filter(|s| !s.is_empty()) {
        pb.push(seg);
    }
    pb
}

pub fn sanitize_obsidian_segment(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .take(72)
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace()).to_string();
    let upper = trimmed.to_ascii_uppercase();
    if trimmed.is_empty() {
        return "Untitled".into();
    }
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "LPT1" | "LPT2" | "LPT3"
    ) {
        return format!("_{trimmed}");
    }
    trimmed
}

fn load_obsidian_manifest(vault_root: &Path) -> ObsidianManifestFile {
    let p = vault_root.join(OBSIDIAN_MANIFEST_FILE);
    if let Ok(raw) = std::fs::read_to_string(p) {
        if let Ok(parsed) = serde_json::from_str::<ObsidianManifestFile>(&raw) {
            return parsed;
        }
    }
    ObsidianManifestFile {
        version: 1,
        entries: HashMap::new(),
    }
}

fn save_obsidian_manifest(vault_root: &Path, manifest: &ObsidianManifestFile) -> Result<()> {
    let mut copy = manifest.clone();
    copy.version = 1;
    let bytes = serde_json::to_vec_pretty(&copy)?;
    atomic_write_file(&vault_root.join(OBSIDIAN_MANIFEST_FILE), &bytes)
}

fn atomic_write_file(target: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp_name = format!(
        ".{}.tmp_{}",
        target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("obsidian"),
        Uuid::now_v7().simple()
    );
    let tmp_path = target.with_file_name(tmp_name);
    std::fs::write(&tmp_path, bytes)?;
    let mut last_err = None;
    for attempt in 0..4 {
        match std::fs::rename(&tmp_path, target) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if target.exists() {
                    let _ = std::fs::remove_file(target);
                }
                if attempt < 3 {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            }
        }
    }
    let _ = std::fs::remove_file(&tmp_path);
    Err(anyhow::anyhow!(
        "Не удалось записать файл {}: {:?}",
        target.display(),
        last_err
    ))
}

fn save_conflict_backup(vault_root: &Path, rel_path: &str, side: &str, bytes: &[u8]) -> Result<()> {
    let ts = Utc::now().format("%Y%m%d_%H%M%S");
    let stem = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(sanitize_obsidian_segment)
        .unwrap_or_else(|| "item".into());
    let conflict_path = vault_root
        .join("_conflicts")
        .join(format!("{stem}_{side}_{ts}.md"));
    atomic_write_file(&conflict_path, bytes)
}

fn compute_obsidian_rel_path(
    det: &ItemDetailDto,
    list_opt: Option<&ListDto>,
    prefs: &ObsidianSyncPrefsDto,
    used_paths: &mut HashSet<String>,
) -> String {
    let mut segments: Vec<String> = Vec::new();
    if det.status == "completed" {
        segments.push("_Completed".into());
    }
    if let Some(lst) = list_opt {
        if prefs.preserve_folder_hierarchy {
            if let Some(folder) = lst.folder_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                segments.push(sanitize_obsidian_segment(folder));
            }
        }
        segments.push(sanitize_obsidian_segment(&lst.name));
    } else if det.kind == "note" {
        segments.push("Notes".into());
    } else {
        segments.push(sanitize_obsidian_segment(
            det.list_name.as_deref().unwrap_or("Inbox"),
        ));
    }

    let base_title = sanitize_obsidian_segment(&det.title);
    let prefix = segments.join("/");
    let candidate = format!("{prefix}/{base_title}.md");
    let chosen = if used_paths.contains(&candidate.to_lowercase()) {
        let short_id: String = det.uid.chars().rev().take(6).collect::<String>().chars().rev().collect();
        format!("{prefix}/{base_title} [{short_id}].md")
    } else {
        candidate
    };
    used_paths.insert(chosen.to_lowercase());
    chosen
}

fn render_obsidian_item_md(
    db: &Database,
    det: &ItemDetailDto,
    list_opt: Option<&ListDto>,
    vault_root: &Path,
    data_dir: &Path,
    prefs: &ObsidianSyncPrefsDto,
) -> Result<(String, usize)> {
    let mut md = String::new();
    let list_name = list_opt
        .map(|l| l.name.as_str())
        .or(det.list_name.as_deref())
        .unwrap_or("Inbox");
    let folder_name = list_opt.and_then(|l| l.folder_name.as_deref()).map(str::trim).filter(|s| !s.is_empty());

    md.push_str("---\nschema_version: 2\n");
    md.push_str(&format!("ticklite_uid: {}\nkind: {}\nstatus: {}\n", det.uid, det.kind, det.status));
    md.push_str(&format!("title: {:?}\n", det.title));
    md.push_str(&format!("list: {:?}\n", list_name));
    if let Some(fnm) = folder_name {
        md.push_str(&format!("folder: {:?}\n", fnm));
    }
    md.push_str(&format!("priority: {}\npinned: {}\n", det.priority, det.pinned));
    if let Some(st) = &det.start_at {
        md.push_str(&format!("start_at: {:?}\n", st));
    }
    if let Some(due) = &det.due_at {
        md.push_str(&format!("due_at: {:?}\nall_day: {}\n", due, det.all_day));
    }
    if let Some(rr) = &det.repeat_rrule {
        md.push_str(&format!("repeat_rrule: {:?}\n", rr));
    }
    if !det.tags.is_empty() {
        md.push_str("tags:\n");
        for tg in &det.tags {
            md.push_str(&format!("  - {}\n", tg.trim().trim_start_matches('#')));
        }
    }
    if let Some(upd) = &det.updated_at {
        md.push_str(&format!("updated_at: {:?}\n", upd));
    }
    md.push_str("---\n\n");
    md.push_str(&format!("# {}\n\n", det.title));

    if let Some(body) = det.content.as_deref().or(det.desc.as_deref()) {
        let trimmed = body.trim();
        if !trimmed.is_empty() {
            md.push_str(trimmed);
            md.push_str("\n\n");
        }
    }

    if !det.checklist.is_empty() {
        md.push_str("## Чек-лист\n\n");
        for chk in &det.checklist {
            let mark = if chk.completed { "x" } else { " " };
            md.push_str(&format!("- [{mark}] {}\n", chk.title));
        }
        md.push('\n');
    }

    if !det.subtasks.is_empty() {
        md.push_str("## Подзадачи\n\n");
        db.append_subtasks_md(&det.uid, 0, &mut md)?;
        md.push('\n');
    }

    let mut copied_att = 0usize;
    if !det.attachments.is_empty() {
        md.push_str("## Вложения\n\n");
        let att_dest_dir = vault_root.join("_attachments");
        for att in &det.attachments {
            let fname = att.file_name.as_deref().unwrap_or(&att.id);
            let mut copied_rel: Option<String> = None;
            if prefs.copy_attachments {
                if let Some(ref src_rel) = att.vault_rel_path {
                    let src_abs = data_dir.join(src_rel);
                    if src_abs.is_file() {
                        std::fs::create_dir_all(&att_dest_dir)?;
                        let prefix = att.sha256.as_deref().unwrap_or(&att.id);
                        let pfx: String = prefix.chars().take(8).collect();
                        let safe_att_name = format!("{pfx}_{}", sanitize_obsidian_segment(fname));
                        let dest_abs = att_dest_dir.join(&safe_att_name);
                        if !dest_abs.is_file() {
                            if std::fs::copy(&src_abs, &dest_abs).is_ok() {
                                copied_att += 1;
                            }
                        }
                        copied_rel = Some(format!("_attachments/{safe_att_name}"));
                    }
                }
            }
            if let Some(rel) = copied_rel {
                let is_img = matches!(
                    att.file_type.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
                );
                if is_img {
                    md.push_str(&format!("![[{rel}]]\n"));
                } else {
                    md.push_str(&format!("- [[{rel}|{fname}]]\n"));
                }
            } else {
                md.push_str(&format!("- `{fname}` ({})\n", att.file_type));
            }
        }
        md.push('\n');
    }

    Ok((md, copied_att))
}

fn unquote_yaml_val(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\''))) {
        if t.starts_with('"') {
            if let Ok(parsed) = serde_json::from_str::<String>(t) {
                return parsed;
            }
        }
        return t[1..t.len() - 1].to_string();
    }
    t.to_string()
}

fn parse_obsidian_markdown(raw: &str) -> ParsedObsidianNote {
    let norm = raw.replace("\r\n", "\n");
    let mut out = ParsedObsidianNote::default();
    let mut body_start_idx = 0usize;

    if let Some(after_open) = norm.strip_prefix("---\n") {
        if let Some(end_idx) = after_open.find("\n---\n") {
            let fm = &after_open[..end_idx];
            body_start_idx = 4 + end_idx + 5;
            let mut in_tags = false;
            for line in fm.lines() {
                let trimmed = line.trim();
                if in_tags && (line.starts_with("  -") || line.starts_with("- ")) {
                    let tg = trimmed.trim_start_matches('-').trim();
                    let clean = unquote_yaml_val(tg).trim_start_matches('#').to_string();
                    if !clean.is_empty() {
                        out.tags.push(clean);
                    }
                    continue;
                }
                in_tags = false;
                let Some((k, v)) = trimmed.split_once(':') else {
                    continue;
                };
                let key = k.trim();
                let val_raw = v.trim();
                match key {
                    "ticklite_uid" | "uid" => {
                        let s = unquote_yaml_val(val_raw);
                        if !s.is_empty() {
                            out.uid = Some(s);
                        }
                    }
                    "kind" => out.kind = Some(unquote_yaml_val(val_raw)),
                    "status" => out.status = Some(unquote_yaml_val(val_raw)),
                    "title" => out.title = Some(unquote_yaml_val(val_raw)),
                    "priority" => out.priority = Some(unquote_yaml_val(val_raw)),
                    "pinned" => out.pinned = val_raw.parse::<bool>().ok(),
                    "start_at" => out.start_at = Some(unquote_yaml_val(val_raw)),
                    "due_at" => out.due_at = Some(unquote_yaml_val(val_raw)),
                    "all_day" => out.all_day = val_raw.parse::<bool>().ok(),
                    "repeat_rrule" => out.repeat_rrule = Some(unquote_yaml_val(val_raw)),
                    "tags" => {
                        if val_raw.is_empty() {
                            in_tags = true;
                        } else if val_raw.starts_with('[') && val_raw.ends_with(']') {
                            for part in val_raw[1..val_raw.len() - 1].split(',') {
                                let clean = unquote_yaml_val(part).trim_start_matches('#').to_string();
                                if !clean.is_empty() {
                                    out.tags.push(clean);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let rest = &norm[body_start_idx..];
    let mut prose_lines: Vec<String> = Vec::new();
    let mut section = "body";
    let mut skipped_h1 = false;

    for line in rest.lines() {
        let tr = line.trim();
        if !skipped_h1 && prose_lines.iter().all(|l| l.trim().is_empty()) && tr.starts_with("# ") {
            let h1 = tr.trim_start_matches("# ").trim().to_string();
            if !h1.is_empty() {
                out.title = Some(h1);
            }
            prose_lines.clear();
            skipped_h1 = true;
            continue;
        }
        if tr == "## Чек-лист" || tr == "## Checklist" {
            section = "checklist";
            continue;
        }
        if tr == "## Подзадачи" || tr == "## Subtasks" || tr == "## Вложения" || tr == "## Attachments" {
            section = "other";
            continue;
        }
        if section == "checklist" {
            if let Some(item) = tr.strip_prefix("- [x] ").or_else(|| tr.strip_prefix("- [X] ")) {
                let t = item.trim();
                if !t.is_empty() {
                    out.checklist.push((t.to_string(), true));
                }
            } else if let Some(item) = tr.strip_prefix("- [ ] ") {
                let t = item.trim();
                if !t.is_empty() {
                    out.checklist.push((t.to_string(), false));
                }
            }
            continue;
        }
        if section == "body" {
            if let Some(item) = tr.strip_prefix("- [x] ").or_else(|| tr.strip_prefix("- [X] ")) {
                if !item.trim().is_empty() {
                    out.checklist.push((item.trim().to_string(), true));
                    continue;
                }
            } else if let Some(item) = tr.strip_prefix("- [ ] ") {
                if !item.trim().is_empty() {
                    out.checklist.push((item.trim().to_string(), false));
                    continue;
                }
            }
            prose_lines.push(line.to_string());
        }
    }

    let joined = prose_lines.join("\n").trim().to_string();
    out.body = if joined.is_empty() { None } else { Some(joined) };
    out
}

fn scan_obsidian_markdown_files(vault_root: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut results = Vec::new();
    let mut stack = vec![(String::new(), vault_root.to_path_buf())];
    while let Some((rel_prefix, dir)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for ent_res in entries {
            let Ok(ent) = ent_res else {
                continue;
            };
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "_attachments" || name == "_conflicts" {
                continue;
            }
            let path = ent.path();
            let next_rel = if rel_prefix.is_empty() {
                name.clone()
            } else {
                format!("{rel_prefix}/{name}")
            };
            if path.is_dir() {
                stack.push((next_rel, path));
            } else if path
                .extension()
                .and_then(|s| s.to_str())
                .map(|e| e.eq_ignore_ascii_case("md"))
                .unwrap_or(false)
            {
                results.push((next_rel, path));
            }
        }
    }
    Ok(results)
}

fn infer_list_from_rel_path(
    new_rel: &str,
    old_rel: &str,
    lists_by_name_lower: &HashMap<String, ListDto>,
) -> Option<String> {
    let new_dir = Path::new(new_rel).parent().and_then(|p| p.to_str()).unwrap_or("");
    let old_dir = Path::new(old_rel).parent().and_then(|p| p.to_str()).unwrap_or("");
    if new_dir.eq_ignore_ascii_case(old_dir) {
        return None;
    }
    let last_seg = new_dir.rsplit('/').next().unwrap_or("").trim().to_lowercase();
    if last_seg.is_empty() {
        return None;
    }
    lists_by_name_lower.get(&last_seg).map(|l| l.uid.clone())
}

fn apply_obsidian_pull_to_db(
    db: &mut Database,
    existing: &ItemDetailDto,
    parsed: &ParsedObsidianNote,
    moved_list_uid: Option<&str>,
) -> Result<ItemDetailDto> {
    let next_title = parsed
        .title
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| existing.title.clone());
    let next_list = moved_list_uid
        .map(str::to_string)
        .unwrap_or_else(|| existing.list_uid.clone());
    let next_tags = if parsed.tags.is_empty() {
        existing.tags.clone()
    } else {
        parsed.tags.clone()
    };

    let mut updated = db.upsert_item(UpsertItemInput {
        uid: Some(existing.uid.clone()),
        kind: Some(parsed.kind.clone().unwrap_or_else(|| existing.kind.clone())),
        title: next_title,
        desc: None,
        content: parsed.body.clone(),
        list_uid: next_list,
        section_uid: existing.section_uid.clone(),
        parent_uid: existing.parent_uid.clone(),
        priority: Some(parsed.priority.clone().unwrap_or_else(|| existing.priority.clone())),
        pinned: Some(parsed.pinned.unwrap_or(existing.pinned)),
        tags: next_tags,
        start_at: parsed.start_at.clone().or_else(|| existing.start_at.clone()),
        due_at: parsed.due_at.clone().or_else(|| existing.due_at.clone()),
        all_day: Some(parsed.all_day.unwrap_or(existing.all_day)),
        timezone: existing.timezone.clone(),
        repeat_rrule: parsed
            .repeat_rrule
            .clone()
            .or_else(|| existing.repeat_rrule.clone()),
        reminders: Some(existing.reminders.clone()),
    })?;

    // Sync status if changed in Obsidian frontmatter
    if let Some(ref next_st) = parsed.status {
        if matches!(next_st.as_str(), "open" | "completed" | "cancelled") && next_st != &updated.status {
            if let Ok(Some(det_st)) = db.set_item_status(&existing.uid, next_st) {
                updated = det_st;
            }
        }
    }

    // Sync checklist lines
    let mut existing_by_title: HashMap<String, ChecklistItem> = HashMap::new();
    for c in &existing.checklist {
        existing_by_title.insert(c.title.trim().to_lowercase(), c.clone());
    }
    let next_chk: Vec<ChecklistItem> = parsed
        .checklist
        .iter()
        .enumerate()
        .map(|(idx, (t, done))| {
            if let Some(prev) = existing_by_title.get(&t.trim().to_lowercase()) {
                ChecklistItem {
                    id: prev.id.clone(),
                    title: t.clone(),
                    completed: *done,
                    sort_order: idx as i64 * 1024,
                    completed_at: if *done {
                        prev.completed_at.clone().or_else(|| Some(Utc::now().to_rfc3339()))
                    } else {
                        None
                    },
                    reminder_at: prev.reminder_at.clone(),
                }
            } else {
                ChecklistItem {
                    id: format!("chk_{idx}_{}", Uuid::now_v7().simple()),
                    title: t.clone(),
                    completed: *done,
                    sort_order: idx as i64 * 1024,
                    completed_at: if *done { Some(Utc::now().to_rfc3339()) } else { None },
                    reminder_at: None,
                }
            }
        })
        .collect();
    if next_chk != existing.checklist {
        db.set_checklist(&existing.uid, &next_chk)?;
        if let Ok(Some(refetched)) = db.get_item_detail(&existing.uid) {
            updated = refetched;
        }
    }

    Ok(updated)
}

fn derive_title_from_disk(rel_path: &str, parsed: &ParsedObsidianNote) -> Option<String> {
    if let Some(ref t) = parsed.title {
        if !t.trim().is_empty() {
            return Some(t.trim().to_string());
        }
    }
    Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn resolve_or_create_list_from_obsidian_path(
    db: &mut Database,
    rel_path: &str,
    hint_kind: Option<&str>,
    lists_by_uid: &mut HashMap<String, ListDto>,
    lists_by_name_lower: &mut HashMap<String, ListDto>,
) -> Result<(String, String)> {
    let parts: Vec<&str> = rel_path.split('/').filter(|s| !s.is_empty()).collect();
    let dir_parts = if parts.len() > 1 {
        &parts[..parts.len() - 1]
    } else {
        &parts[..0]
    };
    let last_dir = dir_parts.last().copied().unwrap_or("");
    let parent_dir = if dir_parts.len() >= 2 {
        Some(dir_parts[dir_parts.len() - 2])
    } else {
        None
    };

    if last_dir.is_empty() {
        let inbox = db.default_inbox_uid()?;
        let kind = hint_kind.unwrap_or("task").to_string();
        return Ok((inbox, kind));
    }
    if last_dir.eq_ignore_ascii_case("notes") {
        let inbox = db.default_inbox_uid()?;
        return Ok((inbox, hint_kind.unwrap_or("note").to_string()));
    }
    if let Some(found) = lists_by_name_lower.get(&last_dir.to_lowercase()) {
        let kind = hint_kind.unwrap_or(&found.kind).to_string();
        return Ok((found.uid.clone(), kind));
    }
    // Create missing list preserving optional parent folder
    let list_kind = if hint_kind == Some("note") { "note" } else { "task" };
    let created = db.create_list(last_dir, Some("#BC13FE"), Some(list_kind))?;
    let final_list = if let Some(folder) = parent_dir {
        db.save_list_full(&ListSaveInputDto {
            uid: Some(created.uid.clone()),
            name: created.name.clone(),
            icon: created.icon.clone(),
            color: created.color.clone(),
            kind: list_kind.into(),
            view_mode: created.view_mode.clone(),
            folder_name: Some(folder.to_string()),
            smart_list_visibility: "all".into(),
            ..Default::default()
        })
        .unwrap_or(created)
    } else {
        created
    };
    lists_by_name_lower.insert(final_list.name.to_lowercase(), final_list.clone());
    lists_by_uid.insert(final_list.uid.clone(), final_list.clone());
    Ok((final_list.uid, hint_kind.unwrap_or(list_kind).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_official_ticktick_csv_and_preserves_existing_on_merge() {
        let tmp = std::env::temp_dir().join(format!("ticklite_csv_test_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let csv_path = tmp.join("backup.csv");
        let csv_body = "\u{feff}\"Date: 2026-12-17+0000\"\n\"Version: 7.2\"\n\"Status: \n0 Normal\n-1 Abandoned\n2 Completed\"\n\"Folder Name\",\"List Name\",\"Title\",\"Kind\",\"Tags\",\"Content\",\"Is Check list\",\"Start Date\",\"Due Date\",\"Reminder\",\"Repeat\",\"Priority\",\"Status\",\"Created Time\",\"Completed Time\",\"Order\",\"Timezone\",\"Is All Day\",\"Is Floating\",\"Column Name\",\"Column Order\",\"View Mode\",\"taskId\",\"parentId\",\"projectKind\"\n\"\",\"Inbox\",\"Родительская задача\",\"CHECKLIST\",\"работа, важный\",\"▫Первый пункт\n▪Второй пункт\",\"Y\",\"2026-12-17T09:00:00+0000\",\"2026-12-17T09:00:00+0000\",\"TRIGGER:PT0S\",\"\",\"5\",\"0\",\"2026-12-10T08:00:00+0000\",\"\",\"100\",\"Europe/Moscow\",\"false\",\"false\",\"В работе\",\"1\",\"list\",\"1\",\"\",\"TASK\"\n\"\",\"Inbox\",\"Подзадача к первой\",\"TEXT\",\"\",\"Детали подзадачи\",\"N\",\"\",\"\",\"\",\"\",\"1\",\"0\",\"2026-12-10T08:05:00+0000\",\"\",\"200\",\"Europe/Moscow\",\"true\",\"false\",\"\",\"\",\"list\",\"2\",\"1\",\"TASK\"\n\"\",\"Заметки проект\",\"Идея статьи\",\"NOTE\",\"\",\"Многострочная\nзаметка\",\"N\",\"\",\"\",\"\",\"\",\"0\",\"0\",\"2026-12-11T10:00:00+0000\",\"\",\"300\",\"Europe/Moscow\",\"false\",\"false\",\"\",\"\",\"note\",\"3\",\"\",\"NOTE\"\n";
        std::fs::write(&csv_path, csv_body).unwrap();

        let mut db = Database::open_in_memory("csv-test").unwrap();
        db.ensure_default_inbox().unwrap();

        let s1 = db.import_ticktick_csv(&csv_path, true).unwrap();
        assert_eq!(s1.open_items, 3);
        assert_eq!(s1.skipped_duplicates, 0);

        let all = db
            .query_smart_view(&crate::models::SmartView::AllOpen, 50, 0, Some("Europe/Moscow"))
            .unwrap();
        assert_eq!(all.len(), 3);
        let parent = all.iter().find(|x| x.title == "Родительская задача").unwrap();
        assert_eq!(parent.checklist_total, 2);
        assert_eq!(parent.checklist_done, 1);
        assert_eq!(parent.priority, "high");
        let child = all.iter().find(|x| x.title == "Подзадача к первой").unwrap();
        assert_eq!(child.parent_uid.as_deref(), Some(parent.uid.as_str()));
        let note = all.iter().find(|x| x.title == "Идея статьи").unwrap();
        assert_eq!(note.kind, "note");

        // Re-importing same CSV with merge_preserve_rich skips duplicates without duplicating rows
        let s2 = db.import_ticktick_csv(&csv_path, true).unwrap();
        assert_eq!(s2.open_items, 0);
        assert_eq!(s2.skipped_duplicates, 3);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn imports_synthetic_ticktick_desktop_db() {
        let tmp = std::env::temp_dir().join(format!("ticklite_ttdb_test_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let src_db = tmp.join("TickTick.db");
        {
            let c = Connection::open(&src_db).unwrap();
            c.execute_batch(
                "CREATE TABLE ProjectGroupModel (id TEXT, name TEXT);
                 CREATE TABLE ProjectModel (id TEXT, name TEXT, Isinbox INTEGER, color TEXT, viewMode TEXT, closed INTEGER, sortOrder INTEGER, kind TEXT, delete_status INTEGER, inAll INTEGER, Ishide INTEGER, groupId TEXT);
                 CREATE TABLE ColumnModel (id TEXT, projectId TEXT, name TEXT, sortOrder INTEGER, deleted INTEGER);
                 CREATE TABLE TagModel (name TEXT, label TEXT, parent TEXT, color TEXT, sortOrder INTEGER, deleted INTEGER);
                 CREATE TABLE TaskModel (id TEXT, projectId TEXT, columnId TEXT, parentId TEXT, priority INTEGER, title TEXT, desc TEXT, content TEXT, tag TEXT, startDate TEXT, dueDate TEXT, isAllDay INTEGER, timeZone TEXT, repeatFlag TEXT, reminder TEXT, progress INTEGER, sortOrder INTEGER, createdTime TEXT, modifiedTime TEXT, completedTime TEXT, pinnedTime TEXT, status INTEGER, deleted INTEGER, kind TEXT, childrenString TEXT);
                 CREATE TABLE TaskDetailItemModel (id TEXT, TaskServerId TEXT, title TEXT, status INTEGER, sortOrder INTEGER, completedTime TEXT, snoozeReminderTime TEXT);
                 CREATE TABLE TaskReminderModel (taskserverid TEXT, trigger TEXT);
                 CREATE TABLE AttachmentModel (id TEXT, refId TEXT, fileName TEXT, fileType TEXT, size INTEGER, localPath TEXT, taskId TEXT, deleted INTEGER);
                 CREATE TABLE PomodoroSummaryModel (taskId TEXT, count INTEGER, PomoDuration INTEGER, duration INTEGER);
                 CREATE TABLE PomodoroModel (Id TEXT, TaskSid TEXT, Status INTEGER, StartTime TEXT, EndTime TEXT, Type INTEGER, PauseDuration INTEGER);
                 CREATE TABLE PomoTask (PomoId TEXT, TaskId TEXT);
                 CREATE TABLE TaskTemplateModel (Id TEXT, Title TEXT, Content TEXT, Desc TEXT, ItemsToString TEXT, TagsToString TEXT, CreatedTime TEXT);
                 CREATE TABLE FilterModel (id TEXT, name TEXT, rule TEXT, deleted INTEGER);
                 CREATE TABLE SearchHistoryModel (keyText TEXT);
                 CREATE TABLE HabitSectionModel (Id TEXT, Name TEXT, SortOrder INTEGER);
                 CREATE TABLE HabitModel (Id TEXT, Name TEXT, SectionId TEXT, Type TEXT, Goal REAL, Step REAL, Unit TEXT, RepeatRule TEXT, Reminder TEXT, TotalCheckIns INTEGER, Status INTEGER, Encouragement TEXT, CreatedTime TEXT, ArchivedTime TEXT, IconRes TEXT, Color TEXT, TargetDays INTEGER, RecordEnable INTEGER);
                 CREATE TABLE HabitCheckInModel (Id TEXT, HabitId TEXT, CheckinStamp TEXT, Value REAL, Goal REAL, Status INTEGER, CheckinTime TEXT, opTime TEXT);
                 CREATE TABLE HabitRecordModel (Id TEXT, HabitId TEXT, Stamp INTEGER, Emoji INTEGER, Content TEXT, opTime TEXT, Deleted INTEGER);

                 INSERT INTO ProjectGroupModel VALUES ('g1', 'Жизнь');
                 INSERT INTO ProjectModel VALUES ('p1', 'Работа', 0, '#BC13FE', 'list', 0, 10, 'TASK', 0, 0, 0, 'g1');
                 INSERT INTO TagModel VALUES ('health', 'Health', '', '#EF4444', 1, 0);
                 INSERT INTO TagModel VALUES ('бады', 'БАДы', 'health', '#2EC4B6', 2, 0);
                 INSERT INTO TaskModel VALUES ('t1', 'p1', NULL, NULL, 5, 'Витамин D', NULL, 'Принять утром', '[\"бады\"]', '2026-12-17 09:00:00', '2026-12-17 09:00:00', 0, 'Europe/Moscow', '', NULL, NULL, 100, '2026-12-01 08:00:00', '2026-12-17 08:00:00', NULL, '2026-12-17 08:00:00', 0, 0, 'TEXT', '[]');
                 INSERT INTO TaskDetailItemModel VALUES ('c1', 't1', '2000 МЕ', 1, 0, '2026-12-17 08:30:00', NULL);
                 INSERT INTO TaskReminderModel VALUES ('t1', 'TRIGGER:PT0S');
                 INSERT INTO PomodoroSummaryModel VALUES ('t1', 3, 4500, 0);
                 INSERT INTO PomodoroModel VALUES ('pm1', NULL, 1, '2026-12-17 10:00:00', '2026-12-17 10:25:00', 0, 0);
                 INSERT INTO PomoTask VALUES ('pm1', 't1');
                 INSERT INTO TaskTemplateModel VALUES ('tpl1', 'Шаблон спринта', 'Описание', NULL, '[\"Шаг 1\",\"Шаг 2\"]', '[\"health\"]', '2026-12-01 10:00:00');
                 INSERT INTO FilterModel VALUES ('flt1', 'Высокий сегодня', '{\"and\":[{\"conditionName\":\"priority\",\"or\":[5]},{\"conditionName\":\"dueDate\",\"or\":[\"today\"]}]}', 0);
                 INSERT INTO SearchHistoryModel VALUES ('витамины');
                 INSERT INTO HabitSectionModel VALUES ('hs1', '_Morning', 1);
                 INSERT INTO HabitModel VALUES ('h1', 'Вода', 'hs1', 'Boolean', 1.0, 1.0, 'ст', 'RRULE:FREQ=DAILY', '08:00', 12, 0, '', '2026-12-01 00:00:00', NULL, 'habit_water', '#7BC4FA', 30, 1);
                 INSERT INTO HabitCheckInModel VALUES ('hc1', 'h1', '20261217', 1.0, 1.0, 2, '2026-12-17 08:00:00', '2026-12-17 08:00:00');
                 INSERT INTO HabitRecordModel VALUES ('hr1', 'h1', 20261217, 50, 'Отличный день', '2026-12-17 09:00:00', 0);",
            ).unwrap();
        }

        let mut db = Database::open_in_memory("ttdb-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let sum = db.import_ticktick_desktop_db(&src_db).unwrap();
        assert_eq!(sum.lists, 1);
        assert_eq!(sum.tags, 2);
        assert_eq!(sum.open_items, 1);
        assert_eq!(sum.habits, 1);
        assert_eq!(sum.habit_checkins, 1);
        assert_eq!(sum.habit_journal, 1);
        assert_eq!(sum.focus_sessions, 1);
        assert_eq!(sum.task_templates, 1);
        assert_eq!(sum.custom_filters, 1);
        assert_eq!(sum.search_history, 1);

        let det = db.get_item_detail("t1").unwrap().unwrap();
        assert!(det.pinned);
        assert_eq!(det.focus_sessions, 3);
        assert_eq!(det.checklist.len(), 1);
        assert_eq!(det.reminders, vec!["TRIGGER:PT0S"]);
        let sb = db.get_sidebar_counts(Some("Europe/Moscow")).unwrap();
        let proj = sb.lists.iter().find(|l| l.uid == "p1").unwrap();
        assert_eq!(proj.folder_name.as_deref(), Some("Жизнь"));
        assert_eq!(proj.smart_list_visibility, "hide_in_all");
        let h_list = db.list_habits().unwrap();
        let h1 = h_list.iter().find(|h| h.uid == "h1").unwrap();
        assert_eq!(h1.icon.as_deref(), Some("💧"));
        assert_eq!(h1.color.as_deref(), Some("#7BC4FA"));
        assert_eq!(h1.target_days, Some(30));
        assert!(h1.auto_journal);
        let flt_cnt: i64 = db.conn.query_row("SELECT COUNT(*) FROM custom_filters WHERE id = 'flt1'", [], |r| r.get(0)).unwrap();
        assert_eq!(flt_cnt, 1);
        let child_tag = sb.tags.iter().find(|t| t.uid == "бады").unwrap();
        assert_eq!(child_tag.parent_uid.as_deref(), Some("health"));
        assert_eq!(child_tag.color.as_deref(), Some("#2EC4B6"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn imports_ticktick_desktop_db_with_dirty_nulls() {
        let tmp = std::env::temp_dir().join(format!("ticklite_ttdb_dirty_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let src_db = tmp.join("TickTickDirty.db");
        {
            let c = Connection::open(&src_db).unwrap();
            c.execute_batch(
                "CREATE TABLE ProjectModel (id TEXT, name TEXT, Isinbox INTEGER, color TEXT, viewMode TEXT, closed INTEGER, sortOrder INTEGER, kind TEXT, delete_status INTEGER);
                 CREATE TABLE ColumnModel (id TEXT, projectId TEXT, name TEXT, sortOrder INTEGER, deleted INTEGER);
                 CREATE TABLE TagModel (name TEXT, label TEXT, parent TEXT, color TEXT, sortOrder INTEGER, deleted INTEGER);
                 CREATE TABLE TaskModel (id TEXT, projectId TEXT, columnId TEXT, parentId TEXT, priority INTEGER, title TEXT, desc TEXT, content TEXT, tag TEXT, startDate TEXT, dueDate TEXT, isAllDay INTEGER, timeZone TEXT, repeatFlag TEXT, reminder TEXT, progress INTEGER, sortOrder INTEGER, createdTime TEXT, modifiedTime TEXT, completedTime TEXT, pinnedTime TEXT, status INTEGER, deleted INTEGER, kind TEXT, childrenString TEXT);
                 CREATE TABLE HabitSectionModel (Id TEXT, Name TEXT, SortOrder INTEGER);
                 CREATE TABLE HabitModel (Id TEXT, Name TEXT, SectionId TEXT, Type TEXT, Goal REAL, Step REAL, Unit TEXT, RepeatRule TEXT, Reminder TEXT, TotalCheckIns INTEGER, Status INTEGER, Encouragement TEXT, CreatedTime TEXT, ArchivedTime TEXT);
                 CREATE TABLE HabitCheckInModel (Id TEXT, HabitId TEXT, CheckinStamp TEXT, Value REAL, Goal REAL, Status INTEGER, CheckinTime TEXT, opTime TEXT);

                 INSERT INTO ProjectModel VALUES ('p_null', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
                 INSERT INTO ColumnModel VALUES ('col1', 'p_null', NULL, NULL, NULL);
                 INSERT INTO TagModel VALUES ('tg1', NULL, NULL, NULL, NULL, NULL);
                 INSERT INTO TaskModel VALUES ('t_null', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
                 INSERT INTO HabitSectionModel VALUES ('hs_null', NULL, NULL);
                 INSERT INTO HabitModel VALUES ('h_null', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);
                 INSERT INTO HabitCheckInModel VALUES ('hc_null', 'h_null', NULL, NULL, NULL, NULL, NULL, NULL);",
            ).unwrap();
        }
        let mut db = Database::open_in_memory("ttdb-dirty").unwrap();
        db.ensure_default_inbox().unwrap();
        let sum = db.import_ticktick_desktop_db(&src_db).unwrap();
        assert_eq!(sum.lists, 1);
        assert_eq!(sum.sections, 1);
        assert_eq!(sum.tags, 1);
        assert_eq!(sum.open_items, 1);
        assert_eq!(sum.habits, 1);
        assert_eq!(sum.habit_checkins, 1);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bidirectional_obsidian_sync_roundtrip_updates_sqlite_and_preserves_hierarchy() {
        let tmp = std::env::temp_dir().join(format!("ticklite_obs_test_{}", Uuid::new_v4().simple()));
        let data_dir = tmp.join("data");
        let vault_dir = tmp.join("ObsidianVault");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&vault_dir).unwrap();

        let mut db = Database::open_in_memory("obs-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let list = db.create_list("wealth", Some("#22C55E"), Some("task")).unwrap();
        db.save_list_full(&ListSaveInputDto {
            uid: Some(list.uid.clone()),
            name: list.name.clone(),
            icon: None,
            color: list.color.clone(),
            kind: "task".into(),
            view_mode: None,
            folder_name: Some("Работа".into()),
            smart_list_visibility: "all".into(),
            ..Default::default()
        })
        .unwrap();

        let created = db
            .upsert_item(UpsertItemInput {
                uid: None,
                kind: Some("task".into()),
                title: "Подготовить бюджет".into(),
                desc: None,
                content: Some("Исходный текст".into()),
                list_uid: list.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: Some("medium".into()),
                pinned: Some(false),
                tags: vec!["финансы".into()],
                start_at: None,
                due_at: None,
                all_day: Some(false),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.add_checklist_item(&created.uid, "Проверить счета").unwrap();

        let prefs = ObsidianSyncPrefsDto {
            vault_dir: vault_dir.to_string_lossy().to_string(),
            default_md_export_dir: String::new(),
            bidirectional_enabled: true,
            auto_sync_enabled: true,
            include_completed: false,
            preserve_folder_hierarchy: true,
            copy_attachments: true,
        };

        // 1. Initial Push TickLite -> Obsidian
        let rep1 = db.sync_obsidian_vault(&vault_dir, &data_dir, &prefs).unwrap();
        assert_eq!(rep1.pushed, 1);
        let expected_path = vault_dir.join("Работа").join("wealth").join("Подготовить бюджет.md");
        assert!(expected_path.is_file(), "expected file at {}", expected_path.display());

        // 2. User edits the note & checklist directly in Obsidian
        let raw_md = std::fs::read_to_string(&expected_path).unwrap();
        let edited_md = raw_md
            .replace("Исходный текст", "Обновлённый текст из Obsidian")
            .replace("- [ ] Проверить счета", "- [x] Проверить счета\n- [ ] Новый пункт из Obsidian");
        std::fs::write(&expected_path, edited_md.as_bytes()).unwrap();

        let rep2 = db.sync_obsidian_vault(&vault_dir, &data_dir, &prefs).unwrap();
        assert_eq!(rep2.pulled, 1);
        assert_eq!(rep2.pushed, 0);

        let after_pull = db.get_item_detail(&created.uid).unwrap().unwrap();
        assert_eq!(after_pull.content.as_deref(), Some("Обновлённый текст из Obsidian"));
        assert_eq!(after_pull.checklist.len(), 2);
        assert!(after_pull.checklist.iter().find(|c| c.title == "Проверить счета").unwrap().completed);
        assert!(!after_pull.checklist.iter().find(|c| c.title == "Новый пункт из Obsidian").unwrap().completed);

        // 3. New note created natively in Obsidian without ticklite_uid
        let new_obs_note = vault_dir.join("Работа").join("wealth").join("Идея из Obsidian.md");
        std::fs::write(&new_obs_note, "Новая заметка с чекбоксом\n- [ ] Шаг первый\n").unwrap();
        let rep3 = db.sync_obsidian_vault(&vault_dir, &data_dir, &prefs).unwrap();
        assert_eq!(rep3.created_from_obsidian, 1);
        let wealth_items = db
            .query_smart_view(&SmartView::List { uid: list.uid.clone() }, 50, 0, None)
            .unwrap();
        assert!(wealth_items.iter().any(|x| x.title == "Идея из Obsidian"));
        let injected_raw = std::fs::read_to_string(&new_obs_note).unwrap();
        assert!(injected_raw.contains("ticklite_uid:"));

        // 4. R6: 3 consecutive DB-only edits must NOT churn the filename (`Plan.md` -> `Plan [uid].md`)
        for i in 1..=3 {
            db.upsert_item(UpsertItemInput {
                uid: Some(created.uid.clone()),
                kind: Some("task".into()),
                title: "Подготовить бюджет".into(),
                desc: None,
                content: Some(format!("Правка из БД #{i}")),
                list_uid: list.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: Some("medium".into()),
                pinned: Some(false),
                tags: vec!["финансы".into()],
                start_at: None,
                due_at: None,
                all_day: Some(false),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
            let rep = db.sync_obsidian_vault(&vault_dir, &data_dir, &prefs).unwrap();
            assert_eq!(rep.moved, 0, "DB-only edit #{i} must not rename the file");
            assert!(expected_path.is_file(), "expected canonical filename after edit #{i}");
        }

        // 5. R6: Single-item export backs up external Obsidian edits into _conflicts/
        let cur = std::fs::read_to_string(&expected_path).unwrap();
        std::fs::write(&expected_path, cur.replace("Правка из БД #3", "Внешняя правка")).unwrap();
        db.export_item_to_obsidian(&created.uid, &vault_dir, &data_dir, &prefs).unwrap();
        let conflicts_dir = vault_dir.join("_conflicts");
        assert!(conflicts_dir.is_dir(), "expected _conflicts backup directory on single-item overwrite");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn portable_ndjson_and_markdown_export_preserve_jedi_daily_reflections() {
        let tmp = std::env::temp_dir().join(format!("ticklite_jedi_vault_{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let ndjson_path = tmp.join("entities.ndjson");
        let md_dir = tmp.join("md");

        let mut src = Database::open_in_memory("jedi-vault-src").unwrap();
        src.ensure_default_inbox().unwrap();
        let refl = JediDailyReflectionDto {
            day_key: "2026-12-28".into(),
            gratitude_yesterday: "Закрыл Итерацию 1 спокойно\nСделал прогулку".into(),
            morning_freshness: Some(8),
            subjective_minute_sec: Some(58.4),
            inbox_zero_reached: true,
            no_list_day: false,
            created_at: 1000,
            updated_at: 2000,
        };
        src.save_jedi_reflection(&refl).unwrap();

        let exported = src.export_portable_ndjson(&ndjson_path).unwrap();
        assert!(exported >= 1);

        let mut dst = Database::open_in_memory("jedi-vault-dst").unwrap();
        dst.ensure_default_inbox().unwrap();
        dst.import_portable_ndjson(&ndjson_path).unwrap();
        let got = dst.get_jedi_reflection("2026-12-28").unwrap();
        assert_eq!(got.day_key, "2026-12-28");
        assert_eq!(got.gratitude_yesterday, refl.gratitude_yesterday);
        assert_eq!(got.morning_freshness, Some(8));
        assert_eq!(got.subjective_minute_sec, Some(58.4));
        assert!(got.inbox_zero_reached);
        assert!(!got.no_list_day);

        let md_count = src.export_markdown_vault(&md_dir).unwrap();
        assert!(md_count >= 1);
        let refl_md = md_dir.join("reflections").join("2026-12-28.md");
        assert!(refl_md.is_file(), "expected {}", refl_md.display());
        let raw = std::fs::read_to_string(&refl_md).unwrap();
        assert!(raw.contains("Закрыл Итерацию 1 спокойно"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn bl192_import_note_folder_and_jedi_metrics_unchanged() {
        let tmp = std::env::temp_dir().join(format!("ticklite_note_imp_{}", Uuid::new_v4().simple()));
        let src_dir = tmp.join("Pack");
        let sub_dir = src_dir.join("Sub");
        std::fs::create_dir_all(&sub_dir).unwrap();
        std::fs::write(
            src_dir.join("Doc1.md"),
            "---\ntitle: \"Custom Title\"\ntags: [alpha, beta]\n---\n\n# Body\nHello world\n",
        )
        .unwrap();
        std::fs::write(sub_dir.join("Plain.txt"), "Plain text note").unwrap();
        std::fs::write(sub_dir.join("Sample.pdf"), b"%PDF-1.4\n%fake\n").unwrap();

        let mut db = Database::open_in_memory("note-imp-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();
        // Seed one task so Jedi metrics are non-trivial
        db.upsert_item(UpsertItemInput {
            uid: None,
            kind: Some("task".into()),
            title: "Task A".into(),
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
        let notes = db.create_list("NOTES", Some("#6366f1"), Some("note")).unwrap();

        let before = crate::jedi::compute_jedi_metrics(&db, None).unwrap();
        let preview = db.preview_note_folder_import(&src_dir).unwrap();
        assert_eq!(preview.folder_count, 1);
        assert_eq!(preview.md_count, 1);
        assert_eq!(preview.txt_count, 1);
        assert_eq!(preview.pdf_count, 1);

        let sum = db
            .import_note_folder(&src_dir, Some(&notes.uid), None, &tmp, &["imported".into()], "skip")
            .unwrap();
        assert_eq!(sum.folders_created, 2);
        assert_eq!(sum.notes_created, 3);
        assert_eq!(sum.pdfs_imported, 1);
        assert!(sum.errors.is_empty());

        // Verify PDF attachment emitted op_log entry for cross-device sync
        let ops = db.pending_ops(200).unwrap();
        assert!(ops.iter().any(|(_, op)| op.entity_type == "attachment"));

        // Jedi Constraint #4: importing .md/.txt/.pdf folder gives 0 change in task_days, inbox_days, net_delta_7d
        let after = crate::jedi::compute_jedi_metrics(&db, None).unwrap();
        assert_eq!(after.task_days, before.task_days);
        assert_eq!(after.inbox_days.linear, before.inbox_days.linear);
        assert_eq!(after.inbox_days.taguchi, before.inbox_days.taguchi);
        assert_eq!(after.net_delta_7d.created_7d, before.net_delta_7d.created_7d);
        assert_eq!(after.net_delta_7d.completed_7d, before.net_delta_7d.completed_7d);
        assert_eq!(after.net_delta_7d.net_delta, before.net_delta_7d.net_delta);

        // Second import with dup_policy = "skip" skips all 3
        let sum2 = db
            .import_note_folder(&src_dir, Some(&notes.uid), None, &tmp, &[], "skip")
            .unwrap();
        assert_eq!(sum2.skipped, 3);
        assert_eq!(sum2.notes_created, 0);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
