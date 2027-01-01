use anyhow::{anyhow, Result};
use chrono::{Local, NaiveDate, NaiveTime, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use ticklite_sync_proto::OpKind;
use uuid::Uuid;

use crate::db::{parse_rfc3339_ms, Database, HabitViewDto, UpsertItemInput};
use crate::models::*;

/// Estimates LLM token count for mixed Cyrillic/Latin/JSON payloads without heavy tokenizer deps.
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    ((text.chars().count() as f64) / 3.2).ceil() as usize
}

/// Compact strict JSON Schema passed to `agy --json-schema` or LLM structured output APIs.
/// Destructive operations (delete/trash/purge) are intentionally excluded from the enum.
pub fn build_changeset_json_schema() -> Value {
    let mut op_props = Map::new();
    op_props.insert(
        "op".into(),
        json!({
            "type": "string",
            "enum": [
                "create_task",
                "create_subtask",
                "update_task",
                "move_task",
                "set_priority",
                "pin_task",
                "set_schedule",
                "batch_reschedule",
                "add_tag",
                "remove_tag",
                "split_checklist",
                "set_checklist",
                "complete_task",
                "reopen_task",
                "cancel_task",
                "create_list",
                "create_section",
                "create_tag",
                "pin_tag",
                "create_habit",
                "update_habit",
                "checkin_habit",
                "update_focus_config",
                "update_list_meta",
                "create_filter",
                "create_template"
            ]
        }),
    );
    for str_key in [
        "uid", "habit_uid", "title", "name", "content", "desc", "description", "note",
        "list_uid", "list_name", "section_uid", "section_name", "parent_uid",
        "start_at", "due_at", "repeat_rrule", "color", "unit", "goal_unit",
        "day_key", "status", "date_scope", "reason", "jedi_box", "list_role", "smart_list_visibility",
    ] {
        op_props.insert(str_key.into(), json!({ "type": ["string", "null"] }));
    }
    for bool_key in [
        "pinned", "clear_due", "all_day", "clear_repeat", "archived",
        "auto_start_break", "auto_start_pomo", "pink_noise_enabled",
        "is_green", "is_project", "mark_rephrased", "is_work_scope",
    ] {
        op_props.insert(bool_key.into(), json!({ "type": ["boolean", "null"] }));
    }
    for num_key in ["goal", "goal_value", "value"] {
        op_props.insert(num_key.into(), json!({ "type": ["number", "null"] }));
    }
    for int_key in [
        "target_days", "pomo_minutes", "short_break_minutes",
        "long_break_minutes", "long_break_interval", "daily_goal", "defer_until",
    ] {
        op_props.insert(int_key.into(), json!({ "type": ["integer", "null"] }));
    }
    for arr_key in ["item_uids", "tags", "checklist"] {
        op_props.insert(arr_key.into(), json!({ "type": "array", "items": { "type": "string" } }));
    }
    for null_arr_key in ["reminders", "reminder_times"] {
        op_props.insert(null_arr_key.into(), json!({ "type": ["array", "null"], "items": { "type": "string" } }));
    }
    op_props.insert("kind".into(), json!({ "type": ["string", "null"], "enum": ["task", "note", null] }));
    op_props.insert("priority".into(), json!({ "type": ["string", "null"], "enum": ["none", "low", "medium", "high", null] }));
    op_props.insert("checklist_mode".into(), json!({ "type": ["string", "null"], "enum": ["append", "replace", null] }));

    json!({
        "type": "object",
        "properties": {
            "summary": { "type": "string", "description": "Краткое резюме плана или ответа (1-2 предложения)." },
            "reasoning": { "type": "string", "description": "Краткое обоснование." },
            "advisory_markdown": { "type": ["string", "null"], "description": "Развёрнутый Markdown-ответ, аудит или план действий (особенно полезно при ops: [])." },
            "insights": { "type": "array", "items": { "type": "string" }, "description": "2-5 коротких ключевых наблюдений." },
            "follow_ups": { "type": "array", "items": { "type": "string" }, "description": "2-4 готовых уточняющих запроса на следующий шаг." },
            "ops": {
                "type": "array",
                "description": "Не-деструктивные операции над задачами и организацией рабочего пространства (может быть пустым для аналитического ответа).",
                "items": {
                    "type": "object",
                    "properties": Value::Object(op_props),
                    "required": ["op"]
                }
            }
        },
        "required": ["summary", "ops"]
    })
}

pub fn build_context_payload(
    db: &Database,
    scope: &str,
    scope_id: Option<&str>,
    exclude_protected: bool,
    max_items: usize,
) -> Result<Value> {
    let counts = db.get_sidebar_counts(None)?;
    let protected_lists: HashSet<String> = counts
        .lists
        .iter()
        .filter(|l| l.ai_protected)
        .map(|l| l.uid.clone())
        .collect();
    let protected_tags: HashSet<String> = counts
        .tags
        .iter()
        .filter(|t| t.ai_protected)
        .map(|t| t.uid.to_lowercase())
        .collect();

    // Compact tuple representation ["uid", "name"] or ["uid", "name", "prot"]
    let visible_lists: Vec<Value> = counts
        .lists
        .iter()
        .filter(|l| !exclude_protected || !l.ai_protected)
        .map(|l| {
            if l.ai_protected {
                json!([l.uid, l.name, "prot"])
            } else {
                json!([l.uid, l.name])
            }
        })
        .collect();

    let tag_cap = if scope == "task" { 40 } else { 60 };
    let visible_tags: Vec<String> = counts
        .tags
        .iter()
        .filter(|t| !exclude_protected || !t.ai_protected)
        .take(tag_cap)
        .map(|t| t.label.clone())
        .collect();

    let is_summary_protected = |it: &ItemSummaryDto| -> bool {
        it.ai_protected
            || protected_lists.contains(&it.list_uid)
            || it
                .tags
                .iter()
                .any(|tg| protected_tags.contains(&tg.to_lowercase()))
    };

    let limit = max_items.clamp(1, 50);
    let jedi_mode = db
        .get_app_prefs()
        .map(|p| p.jedi_mode)
        .unwrap_or_else(|_| "off".into());
    let jedi_active = jedi_mode != "off";
    let now_ms = Utc::now().timestamp_millis();
    let mut task_entries: Vec<Value> = Vec::new();
    let mut list_sections: Option<Vec<Value>> = None;
    let mut skipped_protected_count: usize = 0;

    if scope == "task" {
        let uid = scope_id
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| anyhow!("Для области scope='task' требуется scope_id"))?;
        let detail = db
            .get_item_detail(uid)?
            .ok_or_else(|| anyhow!("Задача {uid} не найдена"))?;
        let is_prot = detail.ai_protected
            || protected_lists.contains(&detail.list_uid)
            || detail
                .tags
                .iter()
                .any(|t| protected_tags.contains(&t.to_lowercase()));
        if exclude_protected && is_prot {
            return Err(anyhow!(
                "Задача '{}' защищена щитом AI (ai_protected). Выключите щит или отключите фильтр защиты для анализа.",
                detail.title
            ));
        }
        let mut obj = Map::new();
        obj.insert("uid".into(), json!(detail.uid));
        obj.insert("title".into(), json!(detail.title));
        obj.insert("list_uid".into(), json!(detail.list_uid));
        if detail.kind != "task" {
            obj.insert("kind".into(), json!(detail.kind));
        }
        if detail.status != "open" {
            obj.insert("status".into(), json!(detail.status));
        }
        if detail.priority != "none" {
            obj.insert("priority".into(), json!(detail.priority));
        }
        if detail.pinned {
            obj.insert("pinned".into(), json!(true));
        }
        if let Some(s) = &detail.start_at {
            obj.insert("start_at".into(), json!(s));
        }
        if let Some(d) = &detail.due_at {
            obj.insert("due_at".into(), json!(d));
            if detail.all_day {
                obj.insert("all_day".into(), json!(true));
            }
        }
        if let Some(rr) = &detail.repeat_rrule {
            obj.insert("repeat_rrule".into(), json!(rr));
        }
        if !detail.reminders.is_empty() {
            obj.insert("reminders".into(), json!(detail.reminders));
        }
        if !detail.tags.is_empty() {
            obj.insert("tags".into(), json!(detail.tags));
        }
        if is_prot {
            obj.insert("ai_protected".into(), json!(true));
        }
        if jedi_active {
            if let Some(jb) = &detail.jedi_box {
                obj.insert("jedi_box".into(), json!(jb));
            }
            if detail.is_green {
                obj.insert("is_green".into(), json!(true));
            }
            if detail.is_project || detail.subtasks.iter().any(|s| s.status == "open" && s.kind != "note") {
                obj.insert("is_project".into(), json!(true));
            }
            let age_d = crate::jedi::age_days_from_created(detail.created_at.as_deref(), None);
            obj.insert("age_days".into(), json!(age_d));
            let banner_blind = matches!(
                detail.jedi_box.as_deref(),
                Some("must_today")
            ) || (detail.jedi_box.is_none() && (scope == "today" || scope == "overdue"));
            let is_blind = banner_blind
                && detail
                    .last_rephrased_at
                    .map(|ts| now_ms.saturating_sub(ts) >= 24 * 3600 * 1000)
                    .unwrap_or(true);
            if is_blind {
                obj.insert("is_banner_blind".into(), json!(true));
            }
        }
        let body = detail
            .content
            .as_deref()
            .or(detail.desc.as_deref())
            .unwrap_or("")
            .trim();
        if !body.is_empty() {
            let total_chars = body.chars().count();
            const MAX_TASK_CONTENT_CHARS: usize = 16000;
            if total_chars > MAX_TASK_CONTENT_CHARS {
                obj.insert("content".into(), json!(truncate_str(body, MAX_TASK_CONTENT_CHARS)));
                obj.insert("content_truncated".into(), json!(true));
                obj.insert("content_total_chars".into(), json!(total_chars));
            } else {
                obj.insert("content".into(), json!(body));
            }
        }
        if !detail.checklist.is_empty() {
            let chk: Vec<String> = detail
                .checklist
                .iter()
                .map(|c| {
                    if c.completed {
                        format!("[x] {}", c.title)
                    } else {
                        c.title.clone()
                    }
                })
                .collect();
            obj.insert("checklist".into(), json!(chk));
        }
        if !detail.subtasks.is_empty() {
            let subs: Vec<Value> = detail
                .subtasks
                .iter()
                .map(|s| json!([s.uid, s.title, s.status]))
                .collect();
            obj.insert("subtasks".into(), json!(subs));
        }
        task_entries.push(Value::Object(obj));
    } else if scope == "selected" {
        let raw_ids = scope_id.unwrap_or("");
        let mut seen = HashSet::new();
        let mut uids: Vec<&str> = Vec::new();
        for part in raw_ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if seen.insert(part) {
                uids.push(part);
                if uids.len() >= 15 {
                    break;
                }
            }
        }
        if uids.is_empty() {
            return Err(anyhow!("Для области scope='selected' требуется минимум один UID задачи"));
        }
        let list_names: HashMap<String, String> = counts
            .lists
            .iter()
            .map(|l| (l.uid.clone(), l.name.clone()))
            .collect();
        for uid in uids {
            let Some(detail) = db.get_item_detail(uid)? else {
                continue;
            };
            let is_prot = detail.ai_protected
                || protected_lists.contains(&detail.list_uid)
                || detail
                    .tags
                    .iter()
                    .any(|t| protected_tags.contains(&t.to_lowercase()));
            if exclude_protected && is_prot {
                skipped_protected_count += 1;
                continue;
            }
            let mut obj = Map::new();
            obj.insert("uid".into(), json!(detail.uid));
            obj.insert("title".into(), json!(detail.title));
            obj.insert("list_uid".into(), json!(detail.list_uid));
            if let Some(lname) = list_names.get(&detail.list_uid) {
                obj.insert("list".into(), json!(lname));
            }
            if let Some(puid) = &detail.parent_uid {
                if let Ok(Some(parent)) = db.get_item_detail(puid) {
                    if !exclude_protected || !parent.ai_protected {
                        obj.insert("parent_title".into(), json!(truncate_str(&parent.title, 80)));
                    }
                }
            }
            if let Some(d) = &detail.due_at {
                obj.insert("due".into(), json!(d));
            }
            if let Some(jb) = &detail.jedi_box {
                obj.insert("jedi_box".into(), json!(jb));
            }
            if detail.is_green {
                obj.insert("is_green".into(), json!(true));
            }
            if detail.is_project || detail.subtasks.iter().any(|s| s.status == "open" && s.kind != "note") {
                obj.insert("project".into(), json!(true));
            }
            let body = detail
                .content
                .as_deref()
                .or(detail.desc.as_deref())
                .unwrap_or("")
                .trim();
            if !body.is_empty() {
                obj.insert("notes_snippet".into(), json!(truncate_str(body, 160)));
            }
            let chk_open: Vec<String> = detail
                .checklist
                .iter()
                .filter(|c| !c.completed)
                .take(3)
                .map(|c| truncate_str(&c.title, 60))
                .collect();
            if !chk_open.is_empty() {
                obj.insert("checklist_open".into(), json!(chk_open));
            }
            let sub_open: Vec<String> = detail
                .subtasks
                .iter()
                .filter(|s| s.status == "open" && s.kind != "note")
                .take(3)
                .map(|s| truncate_str(&s.title, 60))
                .collect();
            if !sub_open.is_empty() {
                obj.insert("subtasks_open".into(), json!(sub_open));
            }
            task_entries.push(Value::Object(obj));
        }
        if task_entries.is_empty() && skipped_protected_count > 0 {
            return Err(anyhow!(
                "Все выбранные задачи ({skipped_protected_count}) защищены щитом AI (ai_protected)."
            ));
        }
    } else {
        let items: Vec<ItemSummaryDto> = if scope == "overdue" {
            let today_start_ms = Utc::now()
                .date_naive()
                .and_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap())
                .and_utc()
                .timestamp_millis();
            db.query_smart_view(&SmartView::AllOpen, (limit.saturating_mul(4)) as i64, 0, None)?
                .into_iter()
                .filter(|it| {
                    it.due_at
                        .as_deref()
                        .and_then(parse_rfc3339_ms)
                        .map(|ms| ms < today_start_ms)
                        .unwrap_or(false)
                })
                .collect()
        } else {
            let view = match scope {
                "inbox" => SmartView::Inbox,
                "today" => SmartView::Today,
                "tomorrow" => SmartView::Tomorrow,
                "next7_days" => SmartView::Next7Days,
                "projects" => SmartView::Projects,
                "later" => SmartView::Later,
                "notes" => SmartView::Notes,
                "list" => {
                    let uid = scope_id
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| anyhow!("Для scope='list' требуется list_uid"))?;
                    let secs = db.list_sections(Some(uid))?;
                    if !secs.is_empty() {
                        list_sections = Some(
                            secs.into_iter()
                                .map(|s| json!([s.uid, s.name]))
                                .collect(),
                        );
                    }
                    SmartView::List {
                        uid: uid.to_string(),
                    }
                }
                "tag" => {
                    let uid = scope_id
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| anyhow!("Для scope='tag' требуется tag uid"))?;
                    SmartView::Tag {
                        uid: uid.to_string(),
                    }
                }
                "pomodoro" => SmartView::Today,
                "calendar" | "habits" | "statistics" => SmartView::AllOpen,
                _ => SmartView::AllOpen,
            };
            db.query_smart_view(&view, (limit.saturating_mul(2)) as i64, 0, None)?
        };

        for it in items {
            let prot = is_summary_protected(&it);
            if exclude_protected && prot {
                continue;
            }
            let mut obj = Map::new();
            obj.insert("uid".into(), json!(it.uid));
            obj.insert("title".into(), json!(it.title));
            obj.insert("list_uid".into(), json!(it.list_uid));
            if it.kind != "task" {
                obj.insert("kind".into(), json!(it.kind));
            }
            if it.priority != "none" {
                obj.insert("priority".into(), json!(it.priority));
            }
            if it.pinned {
                obj.insert("pinned".into(), json!(true));
            }
            if let Some(d) = &it.due_at {
                obj.insert("due_at".into(), json!(d));
            }
            if !it.tags.is_empty() {
                obj.insert("tags".into(), json!(it.tags));
            }
            if it.checklist_total > 0 {
                obj.insert("chk".into(), json!(it.checklist_total));
            }
            if prot {
                obj.insert("prot".into(), json!(true));
            }
            if jedi_active {
                if let Some(jb) = &it.jedi_box {
                    obj.insert("jedi_box".into(), json!(jb));
                }
                if it.is_green {
                    obj.insert("is_green".into(), json!(true));
                }
                if it.is_project || it.subtask_active > 0 {
                    obj.insert("is_project".into(), json!(true));
                }
                let age_d = crate::jedi::age_days_from_created(it.created_at.as_deref(), None);
                obj.insert("age_days".into(), json!(age_d));
                let is_blind = (matches!(it.jedi_box.as_deref(), Some("must_today"))
                    || (it.jedi_box.is_none() && (scope == "today" || scope == "overdue")))
                    && it
                        .last_rephrased_at
                        .map(|ts| now_ms.saturating_sub(ts) >= 24 * 3600 * 1000)
                        .unwrap_or(true);
                if is_blind {
                    obj.insert("is_banner_blind".into(), json!(true));
                }
            }
            task_entries.push(Value::Object(obj));
            if task_entries.len() >= limit {
                break;
            }
        }
    }

    let mut root = Map::new();
    root.insert("now_utc".into(), json!(Utc::now().to_rfc3339()));
    root.insert("scope".into(), json!(scope));
    root.insert("lists".into(), json!(visible_lists));
    if let Some(secs) = list_sections {
        root.insert("sections".into(), json!(secs));
    }
    root.insert("tags".into(), json!(visible_tags));
    root.insert("items".into(), json!(task_entries));
    if skipped_protected_count > 0 {
        root.insert("skipped_protected_count".into(), json!(skipped_protected_count));
    }
    if jedi_active {
        root.insert("jedi_mode".into(), json!(jedi_mode));
        if let Ok(jm) = crate::jedi::compute_jedi_metrics(db, None) {
            root.insert("historical_median".into(), json!(jm.median_30d));
            root.insert("task_days".into(), json!(jm.task_days));
        }
        let wishlist_opt: Option<(String, String, Option<String>)> = db
            .conn
            .query_row(
                "SELECT i.uid, i.title, COALESCE(i.content, i.desc_text)
                 FROM items i
                 JOIN item_tags it ON it.item_uid = i.uid
                 LEFT JOIN lists l ON l.uid = i.list_uid
                 WHERE i.status = 'open'
                   AND LOWER(it.tag_uid) IN ('хотелки', 'wishlist')
                   AND (
                       ?1 = 0
                       OR (
                           COALESCE(i.ai_protected, 0) = 0
                           AND COALESCE(l.ai_protected, 0) = 0
                           AND NOT EXISTS (
                               SELECT 1 FROM item_tags it2
                               JOIN tags t2 ON t2.uid = it2.tag_uid
                               WHERE it2.item_uid = i.uid AND COALESCE(t2.ai_protected, 0) = 1
                           )
                       )
                   )
                 ORDER BY i.updated_at DESC
                 LIMIT 1",
                [if exclude_protected { 1 } else { 0 }],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        if let Some((w_uid, w_title, w_body)) = wishlist_opt {
            let trimmed = truncate_str(w_body.as_deref().unwrap_or("").trim(), 2000);
            root.insert(
                "wishlist_note".into(),
                json!({ "uid": w_uid, "title": w_title, "content": trimmed }),
            );
        }
    }

    match scope {
        "calendar" => {
            let now = Utc::now();
            let start_ms = (now - chrono::Duration::days(1)).timestamp_millis();
            let end_ms = (now + chrono::Duration::days(14)).timestamp_millis();
            if let Ok(cal_items) = db.query_calendar_range(start_ms, end_ms, false) {
                let compact_cal: Vec<Value> = cal_items
                    .into_iter()
                    .filter(|it| !exclude_protected || !is_summary_protected(it))
                    .take(45)
                    .map(|it| {
                        json!({
                            "uid": it.uid,
                            "title": it.title,
                            "start_at": it.start_at,
                            "due_at": it.due_at,
                            "all_day": it.all_day,
                            "priority": it.priority,
                            "list_uid": it.list_uid,
                        })
                    })
                    .collect();
                root.insert("calendar_items_14d".into(), json!(compact_cal));
            }
            if let Ok(ext) = db.list_external_calendar_events(Some(start_ms), Some(end_ms)) {
                let compact_ext: Vec<Value> = ext
                    .into_iter()
                    .take(30)
                    .map(|e| json!({ "title": e.title, "start_at": e.start_at, "end_at": e.end_at, "all_day": e.all_day }))
                    .collect();
                root.insert("external_events_14d".into(), json!(compact_ext));
            }
        }
        "pomodoro" => {
            if let Ok(cfg) = db.load_focus_config() {
                root.insert("focus_config".into(), json!({
                    "pomo_minutes": cfg.pomo_minutes,
                    "short_break_minutes": cfg.short_break_minutes,
                    "long_break_minutes": cfg.long_break_minutes,
                    "daily_goal": cfg.daily_goal,
                }));
            }
            if let Ok((tc, tm, dc, dm)) = db.get_focus_totals() {
                root.insert("focus_totals".into(), json!({
                    "total_sessions": tc,
                    "total_minutes": tm,
                    "today_sessions": dc,
                    "today_minutes": dm,
                }));
            }
            if let Ok(logs) = db.list_focus_log(35) {
                let compact_logs: Vec<Value> = logs
                    .into_iter()
                    .map(|l| json!({
                        "item_uid": l.item_uid,
                        "item_title": l.item_title,
                        "started_at": l.started_at,
                        "duration_min": (l.duration_sec / 60).max(1),
                        "mode": l.mode,
                    }))
                    .collect();
                root.insert("recent_focus_sessions".into(), json!(compact_logs));
            }
        }
        "habits" => {
            if let Ok(habits) = db.list_habits() {
                let compact_h: Vec<Value> = habits
                    .into_iter()
                    .take(30)
                    .map(|h| json!({
                        "uid": h.uid,
                        "name": h.name,
                        "section": h.section_name,
                        "status": h.status,
                        "goal": h.goal,
                        "unit": h.unit,
                        "checked_today": h.checked_today,
                        "current_streak": h.current_streak,
                        "total_checkins": h.total_checkins,
                        "last_7_days": h.last_7_days.iter().map(|d| json!([d.date, d.done])).collect::<Vec<_>>(),
                    }))
                    .collect();
                root.insert("habits".into(), json!(compact_h));
            }
        }
        "statistics" => {
            if let Ok(bundle) = crate::stats::compute_statistics_bundle(db, "month", None, None, Some("Europe/Moscow"), true) {
                let top_hours: Vec<Value> = {
                    let mut hrs = bundle.focus.hourly_profile.clone();
                    hrs.sort_by(|a, b| b.focus_minutes.cmp(&a.focus_minutes));
                    hrs.into_iter()
                        .take(5)
                        .filter(|h| h.focus_minutes > 0)
                        .map(|h| json!({ "hour": h.label, "focus_minutes": h.focus_minutes, "tasks_completed": h.tasks_completed }))
                        .collect()
                };
                root.insert("statistics_month".into(), json!({
                    "period_completed": bundle.overview.period_completed,
                    "prev_period_completed": bundle.overview.prev_period_completed,
                    "completion_rate_pct": bundle.overview.period_completion_rate_pct,
                    "period_focus_minutes": bundle.overview.period_focus_minutes,
                    "current_overdue_open": bundle.tasks.current_overdue_open,
                    "on_time": bundle.tasks.on_time,
                    "overdue_completed": bundle.tasks.overdue_completed,
                    "median_lead_hours": bundle.tasks.median_lead_hours,
                    "peak_hours": top_hours,
                    "longest_overdue": bundle.tasks.longest_overdue.into_iter().take(10).collect::<Vec<_>>(),
                    "habits_rate_pct": bundle.habits.overall_rate_pct,
                }));
            }
        }
        _ => {}
    }

    Ok(Value::Object(root))
}

pub fn build_agent_prompt(
    user_prompt: &str,
    context_json: &Value,
    custom_system_prompt: Option<&str>,
) -> String {
    build_agent_prompt_with_jedi(user_prompt, context_json, custom_system_prompt, "off", "all")
}

pub fn build_agent_prompt_with_jedi(
    user_prompt: &str,
    context_json: &Value,
    custom_system_prompt: Option<&str>,
    jedi_mode: &str,
    scope: &str,
) -> String {
    // Compact JSON saves ~35% tokens compared to pretty-printed indentation.
    let ctx_str = serde_json::to_string(context_json).unwrap_or_else(|_| "{}".into());
    let custom_block = custom_system_prompt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\n\nПЕРСОНАЛЬНЫЙ СТИЛЬ/СИСТЕМНЫЙ ПРОМПТ ВЛАДЕЛЬЦА (учитывай при формулировках и решениях, строго соблюдая JSON-схему и правила безопасности):\n{s}"))
        .unwrap_or_default();
    let jedi_block = if jedi_mode != "off" {
        let (_skill_name, skill_md) = crate::jedi::select_jedi_skill(scope, user_prompt);
        format!("\n\n{}\n\n{}\n", crate::jedi::PROMPT_CORE_JEDI, skill_md)
    } else {
        String::new()
    };

    format!(
        "Ты встроенный AI-ассистент TickLite. Верни JSON {{\"summary\":...,\"reasoning\":...,\"advisory_markdown\":...,\"insights\":[...],\"follow_ups\":[...],\"ops\":[...]}} на языке пользователя.{jedi_block}\n\
ПРАВИЛА:\n\
1. Delete/Trash запрещены ядром; для неактуальных задач допустим только cancel_task (можно передать reason).\n\
2. Запрещено изменять сущности с ai_protected/prot=true.\n\
3. Для существующих объектов передавай точные uid/habit_uid/list_uid из контекста. При замене чек-листа (set_checklist/split_checklist, checklist_mode:\"replace\") не удаляй нужные пункты без причины, убирай явные дубли.\n\
4. Для аналитических/рекомендательных вопросов можно вернуть ops:[] с содержательным advisory_markdown (Markdown), 2-5 insights и 2-4 follow_ups, либо совместить анализ с конкретными ops.\n\
5. НЕ вызывай внешние инструменты, MCP-серверы, команды терминала или веб-поиск — все нужные данные уже переданы в КОНТЕКСТ ниже; сразу верни один JSON-объект.\n\
Операции: create_task, create_subtask(parent_uid), update_task(jedi_box,is_green,is_project,defer_until,mark_rephrased), move_task, set_priority, pin_task(pinned), set_schedule(start_at,due_at,clear_due,all_day,repeat_rrule,clear_repeat,reminders), batch_reschedule(item_uids,due_at,start_at,all_day,clear_due), add_tag, remove_tag, split_checklist, set_checklist(checklist,checklist_mode), complete_task, reopen_task, cancel_task(reason), create_list, create_section(list_uid,section_name), update_list_meta(list_uid,list_role,smart_list_visibility,is_work_scope), create_tag, pin_tag(pinned), create_habit(title,goal,unit,repeat_rrule), update_habit(habit_uid,name,description,goal_value,goal_unit,target_days,reminder_times,section_name,repeat_rrule,archived), checkin_habit(habit_uid,day_key,value,status,note), update_focus_config(pomo_minutes,short_break_minutes,long_break_minutes,long_break_interval,daily_goal,auto_start_break,auto_start_pomo,pink_noise_enabled), create_filter(title,date_scope), create_template(title,checklist).{custom_block}\n\n\
ЗАПРОС:\n{user_prompt}\n\n\
КОНТЕКСТ:\n{ctx_str}"
    )
}

pub fn extract_changeset_from_text(raw: &str) -> Result<AiChangeSetDto> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Модель вернула пустой ответ"));
    }

    if let Ok(cs) = serde_json::from_str::<AiChangeSetDto>(trimmed) {
        if !cs.summary.is_empty()
            || !cs.ops.is_empty()
            || cs.advisory_markdown.as_deref().is_some_and(|s| !s.trim().is_empty())
            || !cs.insights.is_empty()
        {
            return Ok(cs);
        }
    }

    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if let Some(so) = v.get("structured_output") {
            if let Ok(cs) = serde_json::from_value::<AiChangeSetDto>(so.clone()) {
                return Ok(cs);
            }
        }
        if let Some(res_str) = v.get("result").and_then(|x| x.as_str()) {
            if let Ok(cs) = extract_changeset_from_text(res_str) {
                return Ok(cs);
            }
        }
    }

    let stripped = if let Some(start) = trimmed.find("```json") {
        let rest = &trimmed[start + 7..];
        rest.find("```").map(|end| rest[..end].trim()).unwrap_or(trimmed)
    } else if let Some(start) = trimmed.find("```") {
        let rest = &trimmed[start + 3..];
        rest.find("```").map(|end| rest[..end].trim()).unwrap_or(trimmed)
    } else {
        trimmed
    };

    if let Ok(cs) = serde_json::from_str::<AiChangeSetDto>(stripped) {
        return Ok(cs);
    }

    if let (Some(first), Some(last)) = (stripped.find('{'), stripped.rfind('}')) {
        if last > first {
            if let Ok(cs) = serde_json::from_str::<AiChangeSetDto>(&stripped[first..=last]) {
                return Ok(cs);
            }
        }
    }

    Err(anyhow!(
        "Не удалось распарсить AiChangeSet JSON из ответа модели"
    ))
}

fn is_forbidden_delete_op(op: &str) -> bool {
    matches!(
        op.trim().to_ascii_lowercase().as_str(),
        "delete"
            | "delete_task"
            | "trash"
            | "purge"
            | "remove_task"
            | "bulk_delete"
            | "wipe"
            | "delete_list"
            | "delete_tag"
            | "delete_section"
            | "delete_habit"
    )
}

fn is_supported_op(op_norm: &str) -> bool {
    matches!(
        op_norm,
        "create_task"
            | "create_subtask"
            | "update_task"
            | "move_task"
            | "set_priority"
            | "pin_task"
            | "set_schedule"
            | "batch_reschedule"
            | "add_tag"
            | "remove_tag"
            | "split_checklist"
            | "set_checklist"
            | "complete_task"
            | "reopen_task"
            | "cancel_task"
            | "create_list"
            | "create_section"
            | "create_tag"
            | "pin_tag"
            | "create_habit"
            | "update_habit"
            | "checkin_habit"
            | "update_focus_config"
            | "update_list_meta"
            | "create_filter"
            | "create_template"
    )
}

fn parse_day_key_stamp(day_key: Option<&str>) -> i64 {
    if let Some(raw) = day_key.map(str::trim).filter(|s| !s.is_empty()) {
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() == 8 {
            if let Ok(st) = digits.parse::<i64>() {
                if NaiveDate::parse_from_str(&digits, "%Y%m%d").is_ok() {
                    return st;
                }
            }
        }
    }
    Local::now()
        .date_naive()
        .format("%Y%m%d")
        .to_string()
        .parse()
        .unwrap_or(0)
}

fn find_habit_view(db: &Database, uid_opt: Option<&str>, name_opt: Option<&str>) -> Option<HabitViewDto> {
    let habits = db.list_habits().ok()?;
    if let Some(u) = uid_opt.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(h) = habits.iter().find(|x| x.uid == u) {
            return Some(h.clone());
        }
    }
    if let Some(n) = name_opt.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(h) = habits.iter().find(|x| x.name.eq_ignore_ascii_case(n)) {
            return Some(h.clone());
        }
    }
    None
}

fn resolve_list_uid(db: &Database, list_uid: Option<&str>, list_name: Option<&str>) -> Option<String> {
    if let Some(uid) = list_uid.filter(|s| !s.trim().is_empty()) {
        let exists: bool = db
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM lists WHERE uid = ?1)", [uid], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0)
            != 0;
        if exists {
            return Some(uid.to_string());
        }
    }
    if let Some(name) = list_name.filter(|s| !s.trim().is_empty()) {
        if let Ok(Some(uid)) = db
            .conn
            .query_row(
                "SELECT uid FROM lists WHERE lower(name) = lower(?1) LIMIT 1",
                [name.trim()],
                |r| r.get::<_, String>(0),
            )
            .optional()
        {
            return Some(uid);
        }
    }
    None
}

fn check_protection(
    db: &Database,
    item_detail: Option<&ItemDetailDto>,
    parent_detail: Option<&ItemDetailDto>,
    op: &AiProposalOpDto,
) -> Option<String> {
    for d_opt in [item_detail, parent_detail] {
        if let Some(it) = d_opt {
            if it.ai_protected {
                return Some(format!("Задача «{}» защищена щитом AI (ai_protected).", it.title));
            }
            let list_prot: bool = db
                .conn
                .query_row(
                    "SELECT COALESCE(ai_protected, 0) FROM lists WHERE uid = ?1",
                    [&it.list_uid],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap_or(0)
                != 0;
            if list_prot {
                return Some(format!(
                    "Список задачи ({}) защищён щитом AI.",
                    it.list_name.as_deref().unwrap_or(&it.list_uid)
                ));
            }
            for tg in &it.tags {
                let tag_prot: bool = db
                    .conn
                    .query_row(
                        "SELECT COALESCE(ai_protected, 0) FROM tags WHERE uid = ?1",
                        [tg.to_lowercase()],
                        |r| r.get::<_, i64>(0),
                    )
                    .unwrap_or(0)
                    != 0;
                if tag_prot {
                    return Some(format!("Метка #{tg} защищена щитом AI."));
                }
            }
        }
    }

    if let Some(target_list) = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
    {
        let dest_prot: bool = db
            .conn
            .query_row(
                "SELECT COALESCE(ai_protected, 0) FROM lists WHERE uid = ?1",
                [&target_list],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            != 0;
        if dest_prot {
            return Some(format!("Целевой список {target_list} защищён щитом AI."));
        }
    }

    for tg in &op.tags {
        let tag_prot: bool = db
            .conn
            .query_row(
                "SELECT COALESCE(ai_protected, 0) FROM tags WHERE uid = ?1",
                [tg.trim().trim_start_matches('#').to_lowercase()],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            != 0;
        if tag_prot {
            return Some(format!("Целевая метка #{tg} защищена щитом AI."));
        }
    }

    None
}

fn format_jedi_box_ru(val: Option<&str>) -> &'static str {
    match val.map(|s| s.trim()) {
        Some("must_today") => "Главные на сегодня",
        Some("can_week") => "На этой неделе",
        Some("later") => "Позже",
        _ => "Авто",
    }
}

fn format_priority_ru(val: &str) -> &'static str {
    match val.trim().to_ascii_lowercase().as_str() {
        "high" => "Высокий",
        "medium" => "Средний",
        "low" => "Низкий",
        _ => "Нет",
    }
}

fn format_status_ru(val: &str) -> &'static str {
    match val.trim().to_ascii_lowercase().as_str() {
        "completed" => "Выполнена",
        "cancelled" => "Отменена (не буду)",
        "trashed" => "В корзине",
        _ => "В работе",
    }
}

fn format_epoch_ms_date(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.with_timezone(&chrono::Local).format("%d.%m.%Y").to_string())
        .unwrap_or_else(|| "указанная дата".into())
}

pub fn preview_changeset(db: &Database, changeset: &AiChangeSetDto) -> Result<AiDiffPreviewDto> {
    let mut ops_diff = Vec::with_capacity(changeset.ops.len());
    let mut allowed_count = 0usize;
    let mut blocked_count = 0usize;

    for (idx, op) in changeset.ops.iter().enumerate() {
        if is_forbidden_delete_op(&op.op) {
            blocked_count += 1;
            ops_diff.push(AiDiffOpDto {
                index: idx,
                op: op.op.clone(),
                target_uid: op.uid.clone(),
                target_title: op
                    .title
                    .clone()
                    .unwrap_or_else(|| op.uid.clone().unwrap_or_else(|| "Удаление".into())),
                risk: "blocked".into(),
                allowed: false,
                block_reason: Some(
                    "Запрещено ядром (Core Delete Ban): AI-агент не может удалять задачи, списки или метки."
                        .into(),
                ),
                before: "Удаление / Корзина".into(),
                after: "Отклонено".into(),
                changed_fields: Vec::new(),
                detail_lines: Vec::new(),
            });
            continue;
        }

        let op_norm = op.op.trim().to_ascii_lowercase();
        if !is_supported_op(&op_norm) {
            blocked_count += 1;
            ops_diff.push(AiDiffOpDto {
                index: idx,
                op: op.op.clone(),
                target_uid: op.uid.clone(),
                target_title: op.title.clone().unwrap_or_else(|| op.op.clone()),
                risk: "blocked".into(),
                allowed: false,
                block_reason: Some(format!("Неизвестная операция '{}'", op.op)),
                before: String::new(),
                after: String::new(),
                changed_fields: Vec::new(),
                detail_lines: Vec::new(),
            });
            continue;
        }

        let requires_item = matches!(
            op_norm.as_str(),
            "update_task"
                | "move_task"
                | "set_priority"
                | "pin_task"
                | "set_schedule"
                | "add_tag"
                | "remove_tag"
                | "split_checklist"
                | "set_checklist"
                | "complete_task"
                | "reopen_task"
                | "cancel_task"
        );
        let detail = if requires_item {
            match op.uid.as_deref().filter(|s| !s.trim().is_empty()) {
                Some(uid) => db.get_item_detail(uid)?,
                None => None,
            }
        } else {
            None
        };

        if requires_item && detail.is_none() {
            blocked_count += 1;
            let raw_uid = op.uid.as_deref().unwrap_or("").trim();
            ops_diff.push(AiDiffOpDto {
                index: idx,
                op: op.op.clone(),
                target_uid: op.uid.clone(),
                target_title: op
                    .title
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|| "Задача не найдена".into()),
                risk: "blocked".into(),
                allowed: false,
                block_reason: Some(if raw_uid.is_empty() {
                    "Целевая задача не найдена в базе данных.".into()
                } else {
                    format!("Целевая задача не найдена в базе данных (id: {raw_uid}).")
                }),
                before: String::new(),
                after: String::new(),
                changed_fields: Vec::new(),
                detail_lines: Vec::new(),
            });
            continue;
        }

        let parent_detail = if op_norm == "create_subtask" {
            let puid = op
                .parent_uid
                .as_deref()
                .or(op.uid.as_deref())
                .filter(|s| !s.trim().is_empty());
            match puid {
                Some(u) => db.get_item_detail(u)?,
                None => None,
            }
        } else {
            None
        };
        if op_norm == "create_subtask" && parent_detail.is_none() {
            blocked_count += 1;
            ops_diff.push(AiDiffOpDto {
                index: idx,
                op: op.op.clone(),
                target_uid: op.parent_uid.clone().or_else(|| op.uid.clone()),
                target_title: op.title.clone().unwrap_or_else(|| "Подзадача".into()),
                risk: "blocked".into(),
                allowed: false,
                block_reason: Some("Родительская задача для подзадачи не найдена.".into()),
                before: String::new(),
                after: String::new(),
                changed_fields: Vec::new(),
                detail_lines: Vec::new(),
            });
            continue;
        }

        if let Some(reason) = check_protection(db, detail.as_ref(), parent_detail.as_ref(), op) {
            blocked_count += 1;
            let title = detail
                .as_ref()
                .map(|d| d.title.clone())
                .or_else(|| op.title.clone())
                .unwrap_or_else(|| "Защищённый объект".into());
            ops_diff.push(AiDiffOpDto {
                index: idx,
                op: op.op.clone(),
                target_uid: op.uid.clone(),
                target_title: title,
                risk: "blocked".into(),
                allowed: false,
                block_reason: Some(reason),
                before: "Защищено ai_protected".into(),
                after: "Заблокировано".into(),
                changed_fields: Vec::new(),
                detail_lines: Vec::new(),
            });
            continue;
        }

        if op_norm == "create_tag" {
            let raw_lbl = op
                .title
                .as_deref()
                .or_else(|| op.tags.first().map(String::as_str))
                .unwrap_or("");
            let clean_lbl = raw_lbl.trim().trim_start_matches('#').trim();
            if clean_lbl.is_empty() {
                blocked_count += 1;
                ops_diff.push(AiDiffOpDto {
                    index: idx,
                    op: op.op.clone(),
                    target_uid: op.uid.clone(),
                    target_title: if raw_lbl.trim().is_empty() {
                        "Пустая метка".into()
                    } else {
                        raw_lbl.trim().to_string()
                    },
                    risk: "blocked".into(),
                    allowed: false,
                    block_reason: Some(
                        "Название метки пустое после удаления пробелов и символа '#'.".into(),
                    ),
                    before: String::new(),
                    after: "Отклонено".into(),
                    changed_fields: Vec::new(),
                    detail_lines: Vec::new(),
                });
                continue;
            }
        }

        if let Some(ref det) = detail {
            if let Some(ref next_content) = op.content {
                let existing_len = det
                    .content
                    .as_deref()
                    .or(det.desc.as_deref())
                    .unwrap_or("")
                    .trim()
                    .chars()
                    .count();
                if existing_len > 16000 && next_content.chars().count() < existing_len / 2 {
                    blocked_count += 1;
                    ops_diff.push(AiDiffOpDto {
                        index: idx,
                        op: op.op.clone(),
                        target_uid: op.uid.clone(),
                        target_title: det.title.clone(),
                        risk: "blocked".into(),
                        allowed: false,
                        block_reason: Some(format!(
                            "Защита от усечения: заметка содержит {existing_len} симв. (> 16000) — полная замена содержимого заблокирована."
                        )),
                        before: format!("Заметка: {existing_len} симв."),
                        after: format!("Замена на {} симв. (заблокировано)", next_content.chars().count()),
                        changed_fields: vec!["content".into()],
                        detail_lines: Vec::new(),
                    });
                    continue;
                }
            }
        }

        allowed_count += 1;
        let mut detail_lines: Vec<String> = Vec::new();
        let (target_title, before, after, changed_fields, risk) = match op_norm.as_str() {
            "create_task" => {
                let t = op.title.clone().unwrap_or_else(|| "Новая задача".into());
                let lst = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
                    .or_else(|| op.list_name.clone())
                    .unwrap_or_else(|| "inbox".into());
                let mut fields = vec!["title".into(), "list".into()];
                if let Some(k) = &op.kind {
                    fields.push(k.clone());
                }
                if let Some(p) = &op.priority {
                    fields.push("priority".into());
                    detail_lines.push(format!("Приоритет: {p}"));
                }
                if let Some(d) = &op.due_at {
                    fields.push("due_at".into());
                    detail_lines.push(format!("Срок: {d}"));
                }
                if !op.tags.is_empty() {
                    fields.push("tags".into());
                    detail_lines.push(format!("Метки: {}", op.tags.join(", ")));
                }
                if !op.checklist.is_empty() {
                    fields.push("checklist".into());
                    for chk in op.checklist.iter().take(12) {
                        detail_lines.push(format!("☐ {chk}"));
                    }
                    if op.checklist.len() > 12 {
                        detail_lines.push(format!("… и ещё {} пунктов", op.checklist.len() - 12));
                    }
                }
                (
                    t.clone(),
                    "Нет записи".into(),
                    format!("Создать «{t}» (список: {lst})"),
                    fields,
                    "low".to_string(),
                )
            }
            "create_subtask" => {
                let par = parent_detail.as_ref().unwrap();
                let t = op.title.clone().unwrap_or_else(|| "Новая подзадача".into());
                detail_lines.push(format!("Родитель: {}", par.title));
                (
                    t.clone(),
                    format!("Подзадач: {}", par.subtasks.len()),
                    format!("+ Подзадача «{t}»"),
                    vec!["subtasks".into()],
                    "low".to_string(),
                )
            }
            "create_list" => {
                let name = op.list_name.clone().or_else(|| op.title.clone()).unwrap_or_else(|| "Новый список".into());
                (
                    name.clone(),
                    "Нет списка".into(),
                    format!("Создать список «{name}» ({})", op.kind.as_deref().unwrap_or("task")),
                    vec!["list".into()],
                    "low".to_string(),
                )
            }
            "create_section" => {
                let name = op.section_name.clone().or_else(|| op.title.clone()).unwrap_or_else(|| "Новая секция".into());
                let lst = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
                    .unwrap_or_else(|| "inbox".into());
                (
                    name.clone(),
                    "Нет секции".into(),
                    format!("Создать секцию «{name}» в списке {lst}"),
                    vec!["section".into()],
                    "low".to_string(),
                )
            }
            "create_tag" => {
                let lbl = op.title.clone().or_else(|| op.tags.first().cloned()).unwrap_or_else(|| "tag".into());
                (
                    format!("#{lbl}"),
                    "Нет метки".into(),
                    format!("Создать метку #{lbl}"),
                    vec!["tag".into()],
                    "low".to_string(),
                )
            }
            "pin_tag" => {
                let raw = op.uid.clone().or_else(|| op.title.clone()).or_else(|| op.tags.first().cloned()).unwrap_or_default();
                let next_p = op.pinned.unwrap_or(true);
                (
                    format!("#{raw}"),
                    format!("Закрепление: {}", !next_p),
                    format!("Закрепление: {next_p}"),
                    vec!["tag.pinned".into()],
                    "low".to_string(),
                )
            }
            "create_habit" => {
                let name = op.title.clone().or_else(|| op.name.clone()).unwrap_or_else(|| "Новая привычка".into());
                let goal = op.goal.or(op.goal_value).unwrap_or(1.0);
                let unit = op.unit.as_deref().or(op.goal_unit.as_deref()).unwrap_or("");
                (
                    name.clone(),
                    "Нет привычки".into(),
                    format!("Создать привычку «{name}» (цель: {goal} {unit})"),
                    vec!["habit".into()],
                    "low".to_string(),
                )
            }
            "update_habit" => {
                let h_uid = op.habit_uid.as_deref().or(op.uid.as_deref());
                let h_name = op.name.as_deref().or(op.title.as_deref());
                let Some(hab) = find_habit_view(db, h_uid, h_name) else {
                    allowed_count = allowed_count.saturating_sub(1);
                    blocked_count += 1;
                    ops_diff.push(AiDiffOpDto {
                        index: idx,
                        op: op.op.clone(),
                        target_uid: op.habit_uid.clone().or_else(|| op.uid.clone()),
                        target_title: h_name.unwrap_or("Привычка").to_string(),
                        risk: "blocked".into(),
                        allowed: false,
                        block_reason: Some("Целевая привычка не найдена в базе данных.".into()),
                        before: String::new(),
                        after: String::new(),
                        changed_fields: Vec::new(),
                        detail_lines: Vec::new(),
                    });
                    continue;
                };
                let mut before_parts = Vec::new();
                let mut after_parts = Vec::new();
                let mut fields = Vec::new();
                if let Some(n) = op.name.as_deref().or(op.title.as_deref()) {
                    if !n.trim().is_empty() && n.trim() != hab.name {
                        before_parts.push(format!("Имя: {}", hab.name));
                        after_parts.push(format!("Имя: {}", n.trim()));
                        fields.push("name".into());
                    }
                }
                if let Some(g) = op.goal_value.or(op.goal) {
                    before_parts.push(format!("Цель: {}", hab.goal));
                    after_parts.push(format!("Цель: {g}"));
                    fields.push("goal".into());
                }
                if let Some(u) = op.goal_unit.as_deref().or(op.unit.as_deref()) {
                    before_parts.push(format!("Ед.: {}", hab.unit.as_deref().unwrap_or("—")));
                    after_parts.push(format!("Ед.: {u}"));
                    fields.push("unit".into());
                }
                if let Some(rr) = &op.repeat_rrule {
                    before_parts.push(format!("Повтор: {}", hab.repeat_rrule.as_deref().unwrap_or("—")));
                    after_parts.push(format!("Повтор: {rr}"));
                    fields.push("repeat_rrule".into());
                }
                if let Some(td) = op.target_days {
                    before_parts.push(format!("Цель дней: {:?}", hab.target_days));
                    after_parts.push(format!("Цель дней: {td}"));
                    fields.push("target_days".into());
                }
                if let Some(rems) = op.reminder_times.as_ref().or(op.reminders.as_ref()) {
                    before_parts.push(format!("Напоминания: {}", hab.reminders.len()));
                    after_parts.push(format!("Напоминания: {}", rems.join(", ")));
                    fields.push("reminders".into());
                }
                if let Some(sec) = &op.section_name {
                    before_parts.push(format!("Секция: {}", hab.section_name.as_deref().unwrap_or("—")));
                    after_parts.push(format!("Секция: {sec}"));
                    fields.push("section_name".into());
                }
                if let Some(desc) = op.description.as_deref().or(op.desc.as_deref()) {
                    detail_lines.push(format!("Описание → {}", truncate_str(desc.trim(), 120)));
                    fields.push("encouragement".into());
                }
                if let Some(arch) = op.archived {
                    before_parts.push(format!("Статус: {}", hab.status));
                    after_parts.push(format!("Статус: {}", if arch { "archived" } else { "active" }));
                    fields.push("status".into());
                }
                (
                    hab.name.clone(),
                    if before_parts.is_empty() { format!("Привычка: {}", hab.name) } else { before_parts.join(" · ") },
                    if after_parts.is_empty() { "Обновить параметры".into() } else { after_parts.join(" · ") },
                    fields,
                    "low".to_string(),
                )
            }
            "checkin_habit" => {
                let h_uid = op.habit_uid.as_deref().or(op.uid.as_deref());
                let h_name = op.name.as_deref().or(op.title.as_deref());
                let Some(hab) = find_habit_view(db, h_uid, h_name) else {
                    allowed_count = allowed_count.saturating_sub(1);
                    blocked_count += 1;
                    ops_diff.push(AiDiffOpDto {
                        index: idx,
                        op: op.op.clone(),
                        target_uid: op.habit_uid.clone().or_else(|| op.uid.clone()),
                        target_title: h_name.unwrap_or("Привычка").to_string(),
                        risk: "blocked".into(),
                        allowed: false,
                        block_reason: Some("Целевая привычка для отметки не найдена.".into()),
                        before: String::new(),
                        after: String::new(),
                        changed_fields: Vec::new(),
                        detail_lines: Vec::new(),
                    });
                    continue;
                };
                let stamp = parse_day_key_stamp(op.day_key.as_deref());
                let val = op.value.unwrap_or_else(|| {
                    if op.status.as_deref() == Some("skip") || op.status.as_deref() == Some("uncheck") {
                        0.0
                    } else {
                        hab.goal.max(1.0)
                    }
                });
                if let Some(note) = op.note.as_deref().filter(|s| !s.trim().is_empty()) {
                    detail_lines.push(format!("Заметка: {}", truncate_str(note.trim(), 120)));
                }
                (
                    hab.name.clone(),
                    format!("День {stamp} (сейчас: {})", if hab.checked_today { "✓" } else { "—" }),
                    format!("Отметка {stamp}: {val} {}", hab.unit.as_deref().unwrap_or("")).trim().to_string(),
                    vec!["habit_checkin".into()],
                    "low".to_string(),
                )
            }
            "update_focus_config" => {
                let cur = db.load_focus_config().unwrap_or_default();
                let mut before_parts = Vec::new();
                let mut after_parts = Vec::new();
                let mut fields = Vec::new();
                if let Some(m) = op.pomo_minutes {
                    before_parts.push(format!("Помо: {}м", cur.pomo_minutes));
                    after_parts.push(format!("Помо: {m}м"));
                    fields.push("pomo_minutes".into());
                }
                if let Some(m) = op.short_break_minutes {
                    before_parts.push(format!("Корот. пер.: {}м", cur.short_break_minutes));
                    after_parts.push(format!("Корот. пер.: {m}м"));
                    fields.push("short_break_minutes".into());
                }
                if let Some(m) = op.long_break_minutes {
                    before_parts.push(format!("Длин. пер.: {}м", cur.long_break_minutes));
                    after_parts.push(format!("Длин. пер.: {m}м"));
                    fields.push("long_break_minutes".into());
                }
                if let Some(i) = op.long_break_interval {
                    before_parts.push(format!("Интервал: {i}"));
                    after_parts.push(format!("Интервал: {i}"));
                    fields.push("long_break_interval".into());
                }
                if let Some(g) = op.daily_goal {
                    before_parts.push(format!("Цель/день: {}", cur.daily_goal));
                    after_parts.push(format!("Цель/день: {g}"));
                    fields.push("daily_goal".into());
                }
                if let Some(b) = op.auto_start_break {
                    after_parts.push(format!("Автоперерыв: {b}"));
                    fields.push("auto_break".into());
                }
                if let Some(b) = op.auto_start_pomo {
                    after_parts.push(format!("Авто-помо: {b}"));
                    fields.push("auto_pomo".into());
                }
                if let Some(b) = op.pink_noise_enabled {
                    after_parts.push(format!("Розовый шум: {b}"));
                    fields.push("pink_noise_auto".into());
                }
                (
                    "Настройки фокуса (Pomodoro)".into(),
                    if before_parts.is_empty() { format!("Помо {}м / перерыв {}м", cur.pomo_minutes, cur.short_break_minutes) } else { before_parts.join(" · ") },
                    if after_parts.is_empty() { "Без изменений".into() } else { after_parts.join(" · ") },
                    fields,
                    "low".to_string(),
                )
            }
            "batch_reschedule" => {
                let mut uids = op.item_uids.clone();
                if uids.is_empty() {
                    if let Some(u) = &op.uid {
                        uids.push(u.clone());
                    }
                }
                let mut valid_cnt = 0usize;
                let mut skipped_cnt = 0usize;
                for item_uid in &uids {
                    match db.get_item_detail(item_uid)? {
                        Some(det) => {
                            if let Some(reason) = check_protection(db, Some(&det), None, op) {
                                skipped_cnt += 1;
                                detail_lines.push(format!("🛡 Пропущено «{}»: {reason}", det.title));
                            } else {
                                valid_cnt += 1;
                                detail_lines.push(format!("→ «{}»", det.title));
                            }
                        }
                        None => {
                            skipped_cnt += 1;
                            detail_lines.push(format!("? Не найдено: {item_uid}"));
                        }
                    }
                }
                if valid_cnt == 0 {
                    allowed_count = allowed_count.saturating_sub(1);
                    blocked_count += 1;
                    ops_diff.push(AiDiffOpDto {
                        index: idx,
                        op: op.op.clone(),
                        target_uid: None,
                        target_title: op.title.clone().unwrap_or_else(|| "Массовый перенос".into()),
                        risk: "blocked".into(),
                        allowed: false,
                        block_reason: Some("Ни одна задача не прошла проверку наличия / щита AI.".into()),
                        before: format!("Задач в запросе: {}", uids.len()),
                        after: "Заблокировано".into(),
                        changed_fields: vec!["due_at".into()],
                        detail_lines,
                    });
                    continue;
                }
                let next_due_lbl = if op.clear_due == Some(true) {
                    "снять срок".into()
                } else {
                    op.due_at.clone().or_else(|| op.start_at.clone()).unwrap_or_else(|| "обновить расписание".into())
                };
                (
                    format!("Массовый перенос ({valid_cnt} задач{})", if skipped_cnt > 0 { format!(", пропущено {skipped_cnt}") } else { String::new() }),
                    format!("Задач выбрано: {}", uids.len()),
                    format!("Новый срок: {next_due_lbl}"),
                    vec!["due_at".into()],
                    "medium".to_string(),
                )
            }
            "update_list_meta" => {
                let Some(target_list) = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref()) else {
                    allowed_count = allowed_count.saturating_sub(1);
                    blocked_count += 1;
                    ops_diff.push(AiDiffOpDto {
                        index: idx,
                        op: op.op.clone(),
                        target_uid: op.list_uid.clone(),
                        target_title: op.list_name.clone().unwrap_or_else(|| "Список".into()),
                        risk: "blocked".into(),
                        allowed: false,
                        block_reason: Some("Целевой список не найден в базе данных.".into()),
                        before: String::new(),
                        after: String::new(),
                        changed_fields: Vec::new(),
                        detail_lines: Vec::new(),
                    });
                    continue;
                };
                let (lname, cur_role, cur_vis, cur_ws): (String, String, String, bool) = db
                    .conn
                    .query_row(
                        "SELECT name, COALESCE(list_role, 'standard'), COALESCE(smart_list_visibility, 'all'), COALESCE(is_work_scope, 0) FROM lists WHERE uid = ?1",
                        [&target_list],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)),
                    )
                    .unwrap_or_else(|_| (target_list.clone(), "standard".into(), "all".into(), false));
                let mut fields = Vec::new();
                let mut before_parts = Vec::new();
                let mut after_parts = Vec::new();
                if let Some(lr) = &op.list_role {
                    if lr != &cur_role {
                        before_parts.push(format!("Роль: {cur_role}"));
                        after_parts.push(format!("Роль: {lr}"));
                        fields.push("list_role".into());
                    }
                }
                if let Some(sv) = &op.smart_list_visibility {
                    if sv != &cur_vis {
                        before_parts.push(format!("Видимость: {cur_vis}"));
                        after_parts.push(format!("Видимость: {sv}"));
                        fields.push("smart_list_visibility".into());
                    }
                }
                if let Some(ws) = op.is_work_scope {
                    if ws != cur_ws {
                        before_parts.push(format!("Рабочий: {cur_ws}"));
                        after_parts.push(format!("Рабочий: {ws}"));
                        fields.push("is_work_scope".into());
                    }
                }
                (
                    lname,
                    if before_parts.is_empty() { "Без изменений".into() } else { before_parts.join(" · ") },
                    if after_parts.is_empty() { "Без изменений".into() } else { after_parts.join(" · ") },
                    fields,
                    "low".to_string(),
                )
            }
            "create_filter" => {
                let name = op.title.clone().unwrap_or_else(|| "Умный фильтр".into());
                (
                    name.clone(),
                    "Нет фильтра".into(),
                    format!("Создать фильтр «{name}» (дата: {})", op.date_scope.as_deref().unwrap_or("any")),
                    vec!["filter".into()],
                    "low".to_string(),
                )
            }
            "create_template" => {
                let name = op.title.clone().unwrap_or_else(|| "Шаблон задачи".into());
                for c in op.checklist.iter().take(8) {
                    detail_lines.push(format!("☐ {c}"));
                }
                (
                    name.clone(),
                    "Нет шаблона".into(),
                    format!("Создать шаблон «{name}» ({} п.)", op.checklist.len()),
                    vec!["template".into()],
                    "low".to_string(),
                )
            }
            _ => {
                let d = detail.as_ref().unwrap();
                let mut before_parts = Vec::new();
                let mut after_parts = Vec::new();
                let mut fields = Vec::new();
                if let Some(t) = &op.title {
                    if t != &d.title {
                        before_parts.push(format!("Заголовок: {}", d.title));
                        after_parts.push(format!("Заголовок: {t}"));
                        detail_lines.push(format!("Заголовок: «{}» → «{}»", d.title, t));
                        fields.push("title".into());
                    }
                }
                if let Some(k) = &op.kind {
                    if k != &d.kind {
                        before_parts.push(format!("Тип: {}", d.kind));
                        after_parts.push(format!("Тип: {k}"));
                        fields.push("kind".into());
                    }
                }
                if let Some(c) = &op.content {
                    let prev_len = d.content.as_deref().unwrap_or("").chars().count();
                    before_parts.push(format!("Заметка: {prev_len} симв."));
                    after_parts.push(format!("Заметка: {} симв.", c.chars().count()));
                    detail_lines.push(format!("Текст заметки → {}", truncate_str(c.trim(), 160)));
                    fields.push("content".into());
                }
                if let Some(prio) = &op.priority {
                    if !prio.eq_ignore_ascii_case(&d.priority) {
                        before_parts.push(format!("Приоритет: {}", format_priority_ru(&d.priority)));
                        after_parts.push(format!("Приоритет: {}", format_priority_ru(prio)));
                        fields.push("priority".into());
                    }
                }
                if let Some(pin) = op.pinned {
                    if pin != d.pinned {
                        before_parts.push(format!("Закреп: {}", d.pinned));
                        after_parts.push(format!("Закреп: {pin}"));
                        fields.push("pinned".into());
                    }
                }
                if op.clear_due == Some(true) {
                    before_parts.push(format!("Срок: {}", d.due_at.as_deref().unwrap_or("нет")));
                    after_parts.push("Срок: снят".into());
                    fields.push("due_at".into());
                } else if let Some(due) = &op.due_at {
                    before_parts.push(format!("Срок: {}", d.due_at.as_deref().unwrap_or("нет")));
                    after_parts.push(format!("Срок: {due}"));
                    fields.push("due_at".into());
                }
                if op.clear_repeat == Some(true) {
                    before_parts.push(format!("Повтор: {}", d.repeat_rrule.as_deref().unwrap_or("нет")));
                    after_parts.push("Повтор: снят".into());
                    fields.push("repeat_rrule".into());
                } else if let Some(rr) = &op.repeat_rrule {
                    before_parts.push(format!("Повтор: {}", d.repeat_rrule.as_deref().unwrap_or("нет")));
                    after_parts.push(format!("Повтор: {rr}"));
                    fields.push("repeat_rrule".into());
                }
                if let Some(rems) = &op.reminders {
                    before_parts.push(format!("Напоминания: {}", d.reminders.len()));
                    after_parts.push(format!("Напоминания: {}", rems.join(", ")));
                    fields.push("reminders".into());
                }
                if let Some(target_list) =
                    resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
                {
                    if target_list != d.list_uid {
                        before_parts.push(format!(
                            "Список: {}",
                            d.list_name.as_deref().unwrap_or(&d.list_uid)
                        ));
                        after_parts.push(format!("Список: {target_list}"));
                        fields.push("list_uid".into());
                    }
                }
                if !op.tags.is_empty() {
                    before_parts.push(format!("Метки: {}", d.tags.join(", ")));
                    after_parts.push(format!("Метки ({}): {}", op_norm, op.tags.join(", ")));
                    fields.push("tags".into());
                }
                if !op.checklist.is_empty() || op_norm == "set_checklist" {
                    let mode_lbl = if op.checklist_mode.as_deref() == Some("replace") || op_norm == "set_checklist" {
                        "Замена"
                    } else {
                        "Добавление"
                    };
                    before_parts.push(format!("Чек-лист: {} п.", d.checklist.len()));
                    after_parts.push(format!("{mode_lbl} → {} п.", op.checklist.len()));
                    for c in op.checklist.iter().take(16) {
                        detail_lines.push(format!("☐ {c}"));
                    }
                    if op.checklist.len() > 16 {
                        detail_lines.push(format!("… и ещё {} п.", op.checklist.len() - 16));
                    }
                    fields.push("checklist".into());
                }
                if let Some(jb) = &op.jedi_box {
                    if d.jedi_box.as_deref() != Some(jb.as_str()) {
                        before_parts.push(format!("Раздел: {}", format_jedi_box_ru(d.jedi_box.as_deref())));
                        after_parts.push(format!("Раздел: {}", format_jedi_box_ru(Some(jb.as_str()))));
                        fields.push("jedi_box".into());
                    }
                }
                if let Some(ig) = op.is_green {
                    if ig != d.is_green {
                        before_parts.push(format!("Цель: {}", if d.is_green { "🟢 К цели" } else { "Обычная задача" }));
                        after_parts.push(format!("Цель: {}", if ig { "🟢 К цели" } else { "Обычная задача" }));
                        fields.push("is_green".into());
                    }
                }
                if let Some(ip) = op.is_project {
                    if ip != d.is_project {
                        before_parts.push(format!("Тип: {}", if d.is_project { "Проект" } else { "Обычная задача" }));
                        after_parts.push(format!("Тип: {}", if ip { "Проект" } else { "Обычная задача" }));
                        fields.push("is_project".into());
                    }
                }
                if let Some(du) = op.defer_until {
                    if d.defer_until != Some(du) {
                        let prev_str = d
                            .defer_until
                            .map(format_epoch_ms_date)
                            .unwrap_or_else(|| "не отложена".into());
                        let next_str = format_epoch_ms_date(du);
                        before_parts.push(format!("Отложено до: {prev_str}"));
                        after_parts.push(format!("Отложено до: {next_str}"));
                        fields.push("defer_until".into());
                    }
                }
                if op.mark_rephrased == Some(true) && !fields.is_empty() {
                    fields.push("last_rephrased_at".into());
                }
                if matches!(op_norm.as_str(), "complete_task" | "reopen_task" | "cancel_task") {
                    let next_st = match op_norm.as_str() {
                        "complete_task" => "completed",
                        "cancel_task" => "cancelled",
                        _ => "open",
                    };
                    if let Some(reason) = op.reason.as_deref().filter(|s| !s.trim().is_empty()) {
                        detail_lines.push(format!("Причина: {}", reason.trim()));
                    }
                    before_parts.push(format!("Статус: {}", format_status_ru(&d.status)));
                    after_parts.push(format!("Статус: {}", format_status_ru(next_st)));
                    fields.push("status".into());
                }
                let risk = if matches!(op_norm.as_str(), "complete_task" | "cancel_task" | "reopen_task") {
                    "medium"
                } else {
                    "low"
                };
                (
                    d.title.clone(),
                    if before_parts.is_empty() {
                        "Без изменений".into()
                    } else {
                        before_parts.join(" · ")
                    },
                    if after_parts.is_empty() {
                        op_norm.clone()
                    } else {
                        after_parts.join(" · ")
                    },
                    fields,
                    risk.to_string(),
                )
            }
        };

        // BL-142: Drop pure no-op operations (e.g. set_priority high -> high) so UI never shows confusing empty diffs
        if changed_fields.is_empty() && !matches!(op_norm.as_str(), "create_task" | "create_subtask" | "create_list" | "create_section" | "create_tag" | "create_habit" | "create_filter" | "create_template") {
            allowed_count = allowed_count.saturating_sub(1);
            continue;
        }
        ops_diff.push(AiDiffOpDto {
            index: idx,
            op: op.op.clone(),
            target_uid: op.uid.clone(),
            target_title,
            risk,
            allowed: true,
            block_reason: None,
            before,
            after,
            changed_fields,
            detail_lines,
        });
    }

    Ok(AiDiffPreviewDto {
        summary: changeset.summary.clone(),
        reasoning: changeset.reasoning.clone(),
        advisory_markdown: changeset.advisory_markdown.clone(),
        insights: changeset.insights.clone(),
        follow_ups: changeset.follow_ups.clone(),
        ops: ops_diff,
        allowed_count,
        blocked_count,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PreApplyItemSnapshot {
    uid: String,
    existed: bool,
    detail: Option<ItemDetailDto>,
    #[serde(default)]
    post_apply_updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PreApplyHabitSnapshot {
    view: HabitViewDto,
    archived_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PreApplyHabitCheckinSnapshot {
    habit_uid: String,
    stamp: i64,
    prev_total_checkins: i64,
    prev_row: Option<(String, f64, f64, i64, String, String)>, // uid, value, goal, status, checkin_at, op_at
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PreApplyListMetaSnapshot {
    uid: String,
    list_role: String,
    smart_list_visibility: String,
    is_work_scope: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct RunRollbackSnapshot {
    items: Vec<PreApplyItemSnapshot>,
    created_list_uids: Vec<String>,
    updated_lists: Vec<PreApplyListMetaSnapshot>,
    created_section_uids: Vec<String>,
    created_tag_uids: Vec<String>,
    toggled_tag_pins: Vec<(String, bool)>,
    created_habit_uids: Vec<String>,
    updated_habits: Vec<PreApplyHabitSnapshot>,
    prev_habit_checkins: Vec<PreApplyHabitCheckinSnapshot>,
    prev_focus_config: Option<crate::FocusConfig>,
    created_filter_ids: Vec<String>,
    created_template_ids: Vec<String>,
}

pub fn apply_changeset(
    db: &mut Database,
    run_id: Option<&str>,
    provider: &str,
    model_id: &str,
    session_id: Option<&str>,
    prompt: &str,
    changeset: &AiChangeSetDto,
) -> Result<AiApplyResultDto> {
    let diff = preview_changeset(db, changeset)?;
    let run_uid = run_id
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("ai_{}", Uuid::now_v7().simple()));
    let now = Utc::now().to_rfc3339();

    db.conn.execute_batch("SAVEPOINT ai_apply_changeset;")?;
    let outcome = apply_changeset_inner(
        db,
        &diff,
        run_uid,
        provider,
        model_id,
        session_id,
        prompt,
        changeset,
        &now,
    );
    match outcome {
        Ok(res) => {
            db.conn.execute_batch("RELEASE SAVEPOINT ai_apply_changeset;")?;
            Ok(res)
        }
        Err(err) => {
            let _ = db.conn.execute_batch(
                "ROLLBACK TO SAVEPOINT ai_apply_changeset; RELEASE SAVEPOINT ai_apply_changeset;",
            );
            Err(err)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_changeset_inner(
    db: &mut Database,
    diff: &AiDiffPreviewDto,
    run_uid: String,
    provider: &str,
    model_id: &str,
    session_id: Option<&str>,
    prompt: &str,
    changeset: &AiChangeSetDto,
    now: &str,
) -> Result<AiApplyResultDto> {
    let mut seen_uids: HashSet<String> = HashSet::new();
    let mut snap = RunRollbackSnapshot::default();
    for d_op in diff.ops.iter().filter(|d| d.allowed) {
        if let Some(uid) = &d_op.target_uid {
            if seen_uids.insert(uid.clone()) {
                let detail = db.get_item_detail(uid)?;
                snap.items.push(PreApplyItemSnapshot {
                    uid: uid.clone(),
                    existed: detail.is_some(),
                    detail,
                    post_apply_updated_at: None,
                });
            }
        }
    }

    let mut applied_count = 0usize;
    let mut affected_uids: Vec<String> = Vec::new();

    for (idx, d_op) in diff.ops.iter().enumerate() {
        if !d_op.allowed {
            continue;
        }
        let op = &changeset.ops[idx];
        let op_norm = op.op.trim().to_ascii_lowercase();
        match op_norm.as_str() {
            "create_task" => {
                let list_uid = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
                    .unwrap_or_else(|| db.default_inbox_uid().unwrap_or_else(|_| "inbox".into()));
                let new_uid = Uuid::now_v7().simple().to_string();
                let created = db.upsert_item(UpsertItemInput {
                    uid: Some(new_uid.clone()),
                    kind: op.kind.clone().or_else(|| Some("task".into())),
                    title: op
                        .title
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| "AI Task".into()),
                    desc: op.desc.clone(),
                    content: op.content.clone(),
                    list_uid,
                    section_uid: op.section_uid.clone(),
                    parent_uid: op.parent_uid.clone(),
                    priority: op.priority.clone(),
                    pinned: op.pinned.or(Some(false)),
                    tags: op.tags.clone(),
                    start_at: op.start_at.clone(),
                    due_at: op.due_at.clone(),
                    all_day: op.all_day,
                    timezone: None,
                    repeat_rrule: op.repeat_rrule.clone(),
                    reminders: op.reminders.clone(),
                })?;
                if !op.checklist.is_empty() {
                    let chk_items: Vec<ChecklistItem> = op
                        .checklist
                        .iter()
                        .enumerate()
                        .map(|(ci, title)| ChecklistItem {
                            id: format!("chk_{ci}_{}", Uuid::now_v7().simple()),
                            title: title.clone(),
                            completed: false,
                            sort_order: ci as i64 * 1024,
                            completed_at: None,
                            reminder_at: None,
                        })
                        .collect();
                    db.set_checklist(&created.uid, &chk_items)?;
                }
                if op.jedi_box.is_some()
                    || op.is_green.is_some()
                    || op.is_project.is_some()
                    || op.defer_until.is_some()
                    || op.mark_rephrased == Some(true)
                {
                    let jb_ovr = op.jedi_box.as_deref().map(|s| {
                        if s.trim().is_empty() || s == "auto" { None } else { Some(s) }
                    });
                    let du_ovr = op.defer_until.map(Some);
                    let _ = db.set_item_jedi_fields(
                        &created.uid,
                        jb_ovr,
                        op.is_green,
                        op.is_project,
                        du_ovr,
                        None,
                        op.mark_rephrased == Some(true),
                    )?;
                }
                if seen_uids.insert(created.uid.clone()) {
                    snap.items.push(PreApplyItemSnapshot {
                        uid: created.uid.clone(),
                        existed: false,
                        detail: None,
                        post_apply_updated_at: created.updated_at.clone(),
                    });
                }
                affected_uids.push(created.uid);
                applied_count += 1;
            }
            "create_subtask" => {
                let puid = op
                    .parent_uid
                    .as_deref()
                    .or(op.uid.as_deref())
                    .ok_or_else(|| anyhow!("Missing parent_uid on create_subtask"))?;
                let title = op
                    .title
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Подзадача");
                let sub = db.create_subtask(puid, title)?;
                if seen_uids.insert(sub.uid.clone()) {
                    snap.items.push(PreApplyItemSnapshot {
                        uid: sub.uid.clone(),
                        existed: false,
                        detail: None,
                        post_apply_updated_at: sub.updated_at.clone(),
                    });
                }
                affected_uids.push(sub.uid);
                applied_count += 1;
            }
            "update_task" | "move_task" | "set_priority" | "pin_task" | "set_schedule"
            | "add_tag" | "remove_tag" | "split_checklist" | "set_checklist" => {
                let uid = op
                    .uid
                    .as_deref()
                    .ok_or_else(|| anyhow!("Missing uid on op {op_norm}"))?;
                let existing = db
                    .get_item_detail(uid)?
                    .ok_or_else(|| anyhow!("Task {uid} disappeared"))?;
                if let Some(reason) = check_protection(db, Some(&existing), None, op) {
                    return Err(anyhow!("Защита щита AI сработала при записи: {reason}"));
                }

                let mut next_tags = existing.tags.clone();
                if op_norm == "add_tag" || (op_norm == "update_task" && !op.tags.is_empty()) {
                    for tg in &op.tags {
                        let clean = tg.trim().trim_start_matches('#').to_string();
                        if !clean.is_empty()
                            && !next_tags.iter().any(|x| x.eq_ignore_ascii_case(&clean))
                        {
                            next_tags.push(clean);
                        }
                    }
                } else if op_norm == "remove_tag" {
                    let rem: HashSet<String> = op
                        .tags
                        .iter()
                        .map(|t| t.trim().trim_start_matches('#').to_lowercase())
                        .collect();
                    next_tags.retain(|t| !rem.contains(&t.to_lowercase()));
                }

                let next_list = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
                    .unwrap_or_else(|| existing.list_uid.clone());
                let next_start = if op.clear_due == Some(true) {
                    None
                } else {
                    op.start_at.clone().or_else(|| existing.start_at.clone())
                };
                let next_due = if op.clear_due == Some(true) {
                    None
                } else {
                    op.due_at.clone().or_else(|| existing.due_at.clone())
                };
                let next_rrule = if op.clear_repeat == Some(true) {
                    None
                } else {
                    op.repeat_rrule.clone().or_else(|| existing.repeat_rrule.clone())
                };

                db.upsert_item(UpsertItemInput {
                    uid: Some(existing.uid.clone()),
                    kind: Some(op.kind.clone().unwrap_or_else(|| existing.kind.clone())),
                    title: op.title.clone().unwrap_or_else(|| existing.title.clone()),
                    desc: op.desc.clone().or_else(|| existing.desc.clone()),
                    content: op.content.clone().or_else(|| existing.content.clone()),
                    list_uid: next_list,
                    section_uid: op.section_uid.clone().or_else(|| existing.section_uid.clone()),
                    parent_uid: op.parent_uid.clone().or_else(|| existing.parent_uid.clone()),
                    priority: Some(op.priority.clone().unwrap_or_else(|| existing.priority.clone())),
                    pinned: Some(op.pinned.unwrap_or(existing.pinned)),
                    tags: next_tags,
                    start_at: next_start,
                    due_at: next_due,
                    all_day: Some(op.all_day.unwrap_or(existing.all_day)),
                    timezone: existing.timezone.clone(),
                    repeat_rrule: next_rrule,
                    reminders: Some(op.reminders.clone().unwrap_or_else(|| existing.reminders.clone())),
                })?;

                if !op.checklist.is_empty() || op_norm == "set_checklist" {
                    let is_replace =
                        op.checklist_mode.as_deref() == Some("replace") || op_norm == "set_checklist";
                    let mut existing_done_map: HashMap<String, (bool, Option<String>, Option<String>)> =
                        HashMap::new();
                    for c in &existing.checklist {
                        existing_done_map
                            .entry(c.title.trim().to_lowercase())
                            .or_insert_with(|| (c.completed, c.completed_at.clone(), c.reminder_at.clone()));
                    }
                    let mut next_chk = if is_replace {
                        Vec::new()
                    } else {
                        existing.checklist.clone()
                    };
                    let base_order = next_chk.last().map(|c| c.sort_order + 1024).unwrap_or(0);
                    for (ci, raw_title) in op.checklist.iter().enumerate() {
                        let clean_t = raw_title
                            .trim()
                            .trim_start_matches("[x] ")
                            .trim_start_matches("[ ] ")
                            .to_string();
                        if clean_t.is_empty() {
                            continue;
                        }
                        let prev_state = if is_replace {
                            existing_done_map.get(&clean_t.to_lowercase()).cloned()
                        } else {
                            None
                        };
                        let (completed, completed_at, reminder_at) =
                            prev_state.unwrap_or((false, None, None));
                        next_chk.push(ChecklistItem {
                            id: format!("chk_{}", Uuid::now_v7().simple()),
                            title: clean_t,
                            completed,
                            sort_order: base_order + (ci as i64 * 1024),
                            completed_at,
                            reminder_at,
                        });
                    }
                    db.set_checklist(uid, &next_chk)?;
                }

                if op.jedi_box.is_some()
                    || op.is_green.is_some()
                    || op.is_project.is_some()
                    || op.defer_until.is_some()
                    || op.mark_rephrased == Some(true)
                {
                    let jb_ovr = op.jedi_box.as_deref().map(|s| if s.trim().is_empty() || s == "auto" { None } else { Some(s) });
                    let du_ovr = op.defer_until.map(Some);
                    let _ = db.set_item_jedi_fields(
                        uid,
                        jb_ovr,
                        op.is_green,
                        op.is_project,
                        du_ovr,
                        None,
                        op.mark_rephrased == Some(true),
                    )?;
                }

                if let Some(sid) = session_id {
                    let _ = db.set_item_ai_session(uid, Some(sid));
                }
                affected_uids.push(uid.to_string());
                applied_count += 1;
            }
            "complete_task" | "reopen_task" | "cancel_task" => {
                let uid = op
                    .uid
                    .as_deref()
                    .ok_or_else(|| anyhow!("Missing uid on {op_norm}"))?;
                let existing = db
                    .get_item_detail(uid)?
                    .ok_or_else(|| anyhow!("Task {uid} disappeared"))?;
                if let Some(reason) = check_protection(db, Some(&existing), None, op) {
                    return Err(anyhow!("Защита щита AI сработала при записи: {reason}"));
                }
                let target_st = match op_norm.as_str() {
                    "complete_task" => "completed",
                    "cancel_task" => "cancelled",
                    _ => "open",
                };
                db.set_item_status(uid, target_st)?;
                if op_norm == "cancel_task" {
                    if let Some(reason) = op.reason.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        let _ = crate::db::Database::record_activity_conn(
                            &db.conn,
                            uid,
                            "ai_cancel_reason",
                            Some(reason),
                        );
                    }
                }
                affected_uids.push(uid.to_string());
                applied_count += 1;
            }
            "create_list" => {
                let name = op
                    .list_name
                    .as_deref()
                    .or(op.title.as_deref())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Новый список");
                let lst = db.create_list(name, op.color.as_deref(), op.kind.as_deref())?;
                snap.created_list_uids.push(lst.uid.clone());
                affected_uids.push(lst.uid);
                applied_count += 1;
            }
            "create_section" => {
                let list_uid = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
                    .unwrap_or_else(|| db.default_inbox_uid().unwrap_or_else(|_| "inbox".into()));
                let name = op
                    .section_name
                    .as_deref()
                    .or(op.title.as_deref())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Секция");
                let sec = db.create_section(&list_uid, name)?;
                snap.created_section_uids.push(sec.uid.clone());
                affected_uids.push(sec.uid);
                applied_count += 1;
            }
            "create_tag" => {
                let lbl = op
                    .title
                    .as_deref()
                    .or_else(|| op.tags.first().map(|s| s.as_str()))
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("tag");
                let norm_uid = lbl.trim().trim_start_matches('#').to_lowercase();
                let existed: bool = db
                    .conn
                    .query_row("SELECT EXISTS(SELECT 1 FROM tags WHERE uid = ?1)", [&norm_uid], |r| r.get::<_, i64>(0))
                    .unwrap_or(0)
                    != 0;
                let tg = db.create_tag(lbl, op.color.as_deref(), op.parent_uid.as_deref())?;
                if !existed {
                    snap.created_tag_uids.push(tg.uid.clone());
                }
                affected_uids.push(tg.uid);
                applied_count += 1;
            }
            "pin_tag" => {
                let raw = op
                    .uid
                    .as_deref()
                    .or(op.title.as_deref())
                    .or_else(|| op.tags.first().map(|s| s.as_str()))
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches('#')
                    .to_lowercase();
                if !raw.is_empty() {
                    if let Ok(Some(cur_pin)) = db
                        .conn
                        .query_row("SELECT COALESCE(pinned, 0) != 0 FROM tags WHERE uid = ?1", [&raw], |r| r.get::<_, bool>(0))
                        .optional()
                    {
                        let target_pin = op.pinned.unwrap_or(!cur_pin);
                        if target_pin != cur_pin {
                            let _ = db.toggle_tag_pin(&raw)?;
                            snap.toggled_tag_pins.push((raw.clone(), cur_pin));
                        }
                        affected_uids.push(raw);
                        applied_count += 1;
                    }
                }
            }
            "create_habit" => {
                let name = op.title.as_deref().or(op.name.as_deref()).filter(|s| !s.trim().is_empty()).unwrap_or("Привычка");
                let hab = db.create_habit(
                    name,
                    op.description.as_deref().or(op.desc.as_deref()),
                    op.goal.or(op.goal_value).unwrap_or(1.0),
                    op.unit.as_deref().or(op.goal_unit.as_deref()),
                    op.repeat_rrule.as_deref(),
                )?;
                snap.created_habit_uids.push(hab.uid.clone());
                affected_uids.push(hab.uid);
                applied_count += 1;
            }
            "update_habit" => {
                let h_uid = op.habit_uid.as_deref().or(op.uid.as_deref());
                let h_name = op.name.as_deref().or(op.title.as_deref());
                let existing = find_habit_view(db, h_uid, h_name)
                    .ok_or_else(|| anyhow!("Habit disappeared before update_habit"))?;
                if !snap.updated_habits.iter().any(|x| x.view.uid == existing.uid) {
                    let archived_at: Option<String> = db
                        .conn
                        .query_row("SELECT archived_at FROM habits WHERE uid = ?1", [&existing.uid], |r| r.get(0))
                        .optional()?
                        .flatten();
                    snap.updated_habits.push(PreApplyHabitSnapshot {
                        view: existing.clone(),
                        archived_at,
                    });
                }
                let updated = db.save_habit_full(&HabitSaveInputDto {
                    uid: Some(existing.uid.clone()),
                    name: op
                        .name
                        .clone()
                        .or_else(|| op.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| existing.name.clone()),
                    icon: existing.icon.clone(),
                    color: op.color.clone().or_else(|| existing.color.clone()),
                    section_name: op.section_name.clone().or_else(|| existing.section_name.clone()),
                    habit_type: None,
                    goal: op.goal_value.or(op.goal).unwrap_or(existing.goal),
                    step: 1.0,
                    unit: op.goal_unit.clone().or_else(|| op.unit.clone()).or_else(|| existing.unit.clone()),
                    repeat_rrule: op.repeat_rrule.clone().or_else(|| existing.repeat_rrule.clone()),
                    start_date: existing.start_date.clone(),
                    target_days: op.target_days.or(existing.target_days),
                    reminders: op
                        .reminder_times
                        .clone()
                        .or_else(|| op.reminders.clone())
                        .unwrap_or_else(|| existing.reminders.clone()),
                    encouragement: op
                        .description
                        .clone()
                        .or_else(|| op.desc.clone())
                        .or_else(|| existing.encouragement.clone()),
                    auto_journal: existing.auto_journal,
                    jedi_kind: existing.jedi_kind.clone(),
                    input_mode: existing.input_mode.clone(),
                })?;
                if let Some(arch) = op.archived {
                    let _ = db.archive_habit(&updated.uid, arch)?;
                }
                affected_uids.push(updated.uid);
                applied_count += 1;
            }
            "checkin_habit" => {
                let h_uid = op.habit_uid.as_deref().or(op.uid.as_deref());
                let h_name = op.name.as_deref().or(op.title.as_deref());
                let existing = find_habit_view(db, h_uid, h_name)
                    .ok_or_else(|| anyhow!("Habit disappeared before checkin_habit"))?;
                let stamp = parse_day_key_stamp(op.day_key.as_deref());
                let prev_total: i64 = db
                    .conn
                    .query_row("SELECT COALESCE(total_checkins, 0) FROM habits WHERE uid = ?1", [&existing.uid], |r| r.get(0))
                    .unwrap_or(0);
                let prev_row: Option<(String, f64, f64, i64, String, String)> = db
                    .conn
                    .query_row(
                        "SELECT uid, value, goal, status, COALESCE(checkin_at, ''), COALESCE(op_at, '')
                         FROM habit_checkins WHERE habit_uid = ?1 AND stamp = ?2 LIMIT 1",
                        params![existing.uid, stamp],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                    )
                    .optional()?;
                if !snap.prev_habit_checkins.iter().any(|x| x.habit_uid == existing.uid && x.stamp == stamp) {
                    snap.prev_habit_checkins.push(PreApplyHabitCheckinSnapshot {
                        habit_uid: existing.uid.clone(),
                        stamp,
                        prev_total_checkins: prev_total,
                        prev_row,
                    });
                }
                let val = op.value.unwrap_or_else(|| {
                    if op.status.as_deref() == Some("skip") || op.status.as_deref() == Some("uncheck") {
                        0.0
                    } else {
                        existing.goal.max(1.0)
                    }
                });
                let _ = db.set_habit_checkin_value(&existing.uid, stamp, val)?;
                if let Some(note) = op.note.as_deref().filter(|s| !s.trim().is_empty()) {
                    let _ = db.upsert_habit_journal(&existing.uid, stamp, None, note)?;
                }
                affected_uids.push(existing.uid);
                applied_count += 1;
            }
            "update_focus_config" => {
                let mut cfg = db.load_focus_config().unwrap_or_default();
                if snap.prev_focus_config.is_none() {
                    snap.prev_focus_config = Some(cfg.clone());
                }
                if let Some(v) = op.pomo_minutes { cfg.pomo_minutes = v.clamp(1, 180); }
                if let Some(v) = op.short_break_minutes { cfg.short_break_minutes = v.clamp(1, 60); }
                if let Some(v) = op.long_break_minutes { cfg.long_break_minutes = v.clamp(1, 90); }
                if let Some(v) = op.long_break_interval { cfg.long_break_interval = v.clamp(1, 12); }
                if let Some(v) = op.daily_goal { cfg.daily_goal = v.clamp(1, 40); }
                if let Some(v) = op.auto_start_break { cfg.auto_break = v; }
                if let Some(v) = op.auto_start_pomo { cfg.auto_pomo = v; }
                if let Some(v) = op.pink_noise_enabled { cfg.pink_noise_auto = v; }
                db.save_focus_config(&cfg)?;
                affected_uids.push("focus_config".into());
                applied_count += 1;
            }
            "batch_reschedule" => {
                let mut uids = op.item_uids.clone();
                if uids.is_empty() {
                    if let Some(u) = &op.uid {
                        uids.push(u.clone());
                    }
                }
                for item_uid in uids {
                    let Some(existing) = db.get_item_detail(&item_uid)? else {
                        continue;
                    };
                    if check_protection(db, Some(&existing), None, op).is_some() {
                        continue;
                    }
                    if seen_uids.insert(existing.uid.clone()) {
                        snap.items.push(PreApplyItemSnapshot {
                            uid: existing.uid.clone(),
                            existed: true,
                            detail: Some(existing.clone()),
                            post_apply_updated_at: None,
                        });
                    }
                    let next_start = if op.clear_due == Some(true) {
                        None
                    } else {
                        op.start_at.clone().or_else(|| existing.start_at.clone())
                    };
                    let next_due = if op.clear_due == Some(true) {
                        None
                    } else {
                        op.due_at.clone().or_else(|| existing.due_at.clone())
                    };
                    db.upsert_item(UpsertItemInput {
                        uid: Some(existing.uid.clone()),
                        kind: Some(existing.kind.clone()),
                        title: existing.title.clone(),
                        desc: existing.desc.clone(),
                        content: existing.content.clone(),
                        list_uid: existing.list_uid.clone(),
                        section_uid: existing.section_uid.clone(),
                        parent_uid: existing.parent_uid.clone(),
                        priority: Some(existing.priority.clone()),
                        pinned: Some(existing.pinned),
                        tags: existing.tags.clone(),
                        start_at: next_start,
                        due_at: next_due,
                        all_day: Some(op.all_day.unwrap_or(existing.all_day)),
                        timezone: existing.timezone.clone(),
                        repeat_rrule: existing.repeat_rrule.clone(),
                        reminders: Some(existing.reminders.clone()),
                    })?;
                    affected_uids.push(existing.uid);
                    applied_count += 1;
                }
            }
            "update_list_meta" => {
                let target_list = resolve_list_uid(db, op.list_uid.as_deref(), op.list_name.as_deref())
                    .ok_or_else(|| anyhow!("List disappeared before update_list_meta"))?;
                if let Some(reason) = check_protection(db, None, None, op) {
                    return Err(anyhow!("Защита щита AI сработала при записи списка: {reason}"));
                }
                if !snap.updated_lists.iter().any(|l| l.uid == target_list) {
                    let (cur_role, cur_vis, cur_ws): (String, String, bool) = db
                        .conn
                        .query_row(
                            "SELECT COALESCE(list_role, 'standard'), COALESCE(smart_list_visibility, 'all'), COALESCE(is_work_scope, 0) FROM lists WHERE uid = ?1",
                            [&target_list],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
                        )
                        .unwrap_or_else(|_| ("standard".into(), "all".into(), false));
                    snap.updated_lists.push(PreApplyListMetaSnapshot {
                        uid: target_list.clone(),
                        list_role: cur_role,
                        smart_list_visibility: cur_vis,
                        is_work_scope: cur_ws,
                    });
                }
                db.update_list_jedi_meta(
                    &target_list,
                    op.list_role.as_deref(),
                    op.smart_list_visibility.as_deref(),
                    op.is_work_scope,
                )?;
                affected_uids.push(target_list);
                applied_count += 1;
            }
            "create_filter" => {
                let name = op.title.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("Фильтр");
                let flt = db.save_custom_filter(CustomFilterDto {
                    id: String::new(),
                    name: name.to_string(),
                    color: op.color.clone().or_else(|| Some("#BC13FE".into())),
                    list_uids: op.list_uid.iter().cloned().collect(),
                    tags: op.tags.clone(),
                    priorities: op.priority.iter().cloned().collect(),
                    date_scope: op.date_scope.clone().unwrap_or_else(|| "any".into()),
                    only_with_attachments: false,
                    kind: op.kind.clone().unwrap_or_else(|| "all".into()),
                })?;
                snap.created_filter_ids.push(flt.id.clone());
                affected_uids.push(flt.id);
                applied_count += 1;
            }
            "create_template" => {
                let name = op.title.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("Шаблон");
                let tpl = db.save_task_template(
                    None,
                    name,
                    op.content.as_deref(),
                    op.priority.as_deref().unwrap_or("none"),
                    op.tags.clone(),
                    op.checklist.clone(),
                )?;
                snap.created_template_ids.push(tpl.id.clone());
                affected_uids.push(tpl.id);
                applied_count += 1;
            }
            _ => {}
        }
    }

    for entry in &mut snap.items {
        if let Ok(Some(after_det)) = db.get_item_detail(&entry.uid) {
            entry.post_apply_updated_at = after_det.updated_at;
        }
    }

    let snap_json = serde_json::to_string(&snap)?;
    let diff_json = serde_json::to_string(&diff)?;
    let changeset_json = serde_json::to_string(changeset)?;
    let status = if applied_count > 0 {
        "applied"
    } else {
        "blocked"
    };
    db.conn.execute(
        "INSERT INTO agent_runs(id, provider, model_id, session_id, prompt, summary, status, ops_applied, ops_blocked, created_at, diff_json, changeset_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?10)
         ON CONFLICT(id) DO UPDATE SET
           status = excluded.status,
           ops_applied = excluded.ops_applied,
           ops_blocked = excluded.ops_blocked,
           summary = excluded.summary,
           diff_json = excluded.diff_json,
           changeset_json = COALESCE(excluded.changeset_json, agent_runs.changeset_json),
           updated_at = excluded.updated_at",
        params![
            run_uid,
            provider,
            model_id,
            session_id,
            prompt,
            changeset.summary,
            status,
            applied_count as i64,
            diff.blocked_count as i64,
            now,
            diff_json,
            changeset_json
        ],
    )?;
    if applied_count > 0 {
        db.conn.execute(
            "INSERT INTO agent_run_snapshots(run_id, snapshot_json) VALUES (?1, ?2)
             ON CONFLICT(run_id) DO UPDATE SET snapshot_json = excluded.snapshot_json",
            params![run_uid, snap_json],
        )?;
    }
    let _ = db.append_agent_run_op(&run_uid);
    let keep_limit = db
        .get_app_prefs()
        .map(|p| p.ai.history_limit)
        .unwrap_or(20);
    let _ = prune_agent_runs(db, keep_limit);

    Ok(AiApplyResultDto {
        run_id: run_uid,
        status: status.into(),
        applied_count,
        blocked_count: diff.blocked_count,
        affected_uids,
        can_rollback: applied_count > 0,
    })
}

pub fn rollback_agent_run(db: &mut Database, run_id: &str) -> Result<AiApplyResultDto> {
    let status: Option<String> = db
        .conn
        .query_row(
            "SELECT status FROM agent_runs WHERE id = ?1",
            [run_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(cur_status) = status else {
        return Err(anyhow!("Запись запуска AI '{run_id}' не найдена"));
    };
    if cur_status == "rolled_back" {
        return Err(anyhow!("Этот запуск уже был откачен ранее."));
    }
    let snap_raw: String = db
        .conn
        .query_row(
            "SELECT snapshot_json FROM agent_run_snapshots WHERE run_id = ?1",
            [run_id],
            |r| r.get(0),
        )
        .map_err(|_| anyhow!("Снапшот отката для запуска '{run_id}' отсутствует"))?;
    let snap: RunRollbackSnapshot = serde_json::from_str(&snap_raw)?;

    // Refuse rollback if any affected item was modified manually after this AI run applied.
    for entry in &snap.items {
        if let Some(expected_upd) = entry.post_apply_updated_at.as_deref() {
            let cur_upd: Option<String> = db
                .conn
                .query_row("SELECT updated_at FROM items WHERE uid = ?1", [&entry.uid], |r| r.get(0))
                .optional()?;
            if cur_upd.as_deref() != Some(expected_upd) {
                let title = entry
                    .detail
                    .as_ref()
                    .map(|d| d.title.as_str())
                    .unwrap_or(entry.uid.as_str());
                return Err(anyhow!(
                    "Откат отменён: задача «{title}» была изменена вручную после запуска AI. Сохраните правки перед ручным откатом."
                ));
            }
        }
    }

    db.conn.execute_batch("SAVEPOINT ai_rollback_run;")?;
    let outcome = rollback_agent_run_inner(db, run_id, &snap);
    match outcome {
        Ok(res) => {
            db.conn.execute_batch("RELEASE SAVEPOINT ai_rollback_run;")?;
            db.persist_hlc()?;
            Ok(res)
        }
        Err(err) => {
            let _ = db.conn.execute_batch(
                "ROLLBACK TO SAVEPOINT ai_rollback_run; RELEASE SAVEPOINT ai_rollback_run;",
            );
            Err(err)
        }
    }
}

fn rollback_agent_run_inner(
    db: &mut Database,
    run_id: &str,
    snap: &RunRollbackSnapshot,
) -> Result<AiApplyResultDto> {
    let now = Utc::now().to_rfc3339();
    let mut restored_uids = Vec::new();
    for entry in snap.items.iter().rev() {
        if !entry.existed {
            db.conn
                .execute("DELETE FROM checklist_items WHERE item_uid = ?1", [&entry.uid])?;
            db.conn
                .execute("DELETE FROM item_tags WHERE item_uid = ?1", [&entry.uid])?;
            db.conn
                .execute("DELETE FROM attachments WHERE item_uid = ?1", [&entry.uid])?;
            db.conn
                .execute("DELETE FROM reminder_queue WHERE item_uid = ?1", [&entry.uid])?;
            db.conn
                .execute("DELETE FROM items WHERE uid = ?1", [&entry.uid])?;
            let op_hlc = db.next_hlc();
            Database::append_op_tx(
                &db.conn,
                &op_hlc,
                "item",
                &entry.uid,
                OpKind::Delete,
                &serde_json::json!({
                    "status": "trashed",
                    "deleted_at": now,
                    "updated_at": now,
                    "hard_delete": true,
                }),
            )?;
            restored_uids.push(entry.uid.clone());
        } else if let Some(detail) = &entry.detail {
            db.upsert_item(UpsertItemInput {
                uid: Some(detail.uid.clone()),
                kind: Some(detail.kind.clone()),
                title: detail.title.clone(),
                desc: detail.desc.clone(),
                content: detail.content.clone(),
                list_uid: detail.list_uid.clone(),
                section_uid: detail.section_uid.clone(),
                parent_uid: detail.parent_uid.clone(),
                priority: Some(detail.priority.clone()),
                pinned: Some(detail.pinned),
                tags: detail.tags.clone(),
                start_at: detail.start_at.clone(),
                due_at: detail.due_at.clone(),
                all_day: Some(detail.all_day),
                timezone: detail.timezone.clone(),
                repeat_rrule: detail.repeat_rrule.clone(),
                reminders: Some(detail.reminders.clone()),
            })?;
            if detail.status != "open" {
                let del_at = if detail.status == "trashed" { Some(now.clone()) } else { None };
                db.conn.execute(
                    "UPDATE items SET status = ?2, completed_at = ?3, deleted_at = ?4 WHERE uid = ?1",
                    params![detail.uid, detail.status, detail.completed_at, del_at],
                )?;
                let st_kind = if detail.status == "trashed" { OpKind::Delete } else { OpKind::Patch };
                let op_hlc = db.next_hlc();
                Database::append_op_tx(
                    &db.conn,
                    &op_hlc,
                    "item",
                    &detail.uid,
                    st_kind,
                    &serde_json::json!({
                        "status": detail.status,
                        "completed_at": detail.completed_at,
                        "deleted_at": del_at,
                        "updated_at": now,
                    }),
                )?;
            } else {
                db.set_item_status(&detail.uid, "open")?;
            }
            db.set_checklist(&detail.uid, &detail.checklist)?;
            let _ = db.set_item_jedi_fields(
                &detail.uid,
                Some(detail.jedi_box.as_deref()),
                Some(detail.is_green),
                Some(detail.is_project),
                Some(detail.defer_until),
                Some(&detail.repeat_mode),
                false,
            )?;
            let _ = db.set_item_ai_session(&detail.uid, detail.ai_session_id.as_deref());
            restored_uids.push(detail.uid.clone());
        }
    }

    for lsnap in &snap.updated_lists {
        let _ = db.update_list_jedi_meta(
            &lsnap.uid,
            Some(&lsnap.list_role),
            Some(&lsnap.smart_list_visibility),
            Some(lsnap.is_work_scope),
        )?;
        restored_uids.push(lsnap.uid.clone());
    }

    for tid in &snap.created_template_ids {
        let _ = db.delete_task_template(tid)?;
        restored_uids.push(tid.clone());
    }
    for fid in &snap.created_filter_ids {
        let _ = db.delete_custom_filter(fid)?;
        restored_uids.push(fid.clone());
    }
    for hsnap in &snap.updated_habits {
        let h = &hsnap.view;
        let rem_json = serde_json::to_string(&h.reminders).unwrap_or_else(|_| "[]".into());
        db.conn.execute(
            "UPDATE habits SET name = ?2, section_uid = ?3, goal = ?4, unit = ?5, repeat_rrule = ?6,
                    reminders_json = ?7, status = ?8, archived_at = ?9, encouragement = ?10,
                    icon = ?11, color = ?12, start_date = ?13, target_days = ?14, auto_journal = ?15
             WHERE uid = ?1",
            params![
                h.uid, h.name, h.section_uid, h.goal, h.unit, h.repeat_rrule,
                rem_json, h.status, hsnap.archived_at, h.encouragement,
                h.icon, h.color, h.start_date, h.target_days, if h.auto_journal { 1 } else { 0 }
            ],
        )?;
        let habit_meta: Option<(Option<String>, f64, Option<String>)> = db
            .conn
            .query_row(
                "SELECT habit_type, COALESCE(step, 1.0), created_at FROM habits WHERE uid = ?1",
                [&h.uid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (habit_type, step, created_at) = habit_meta.unwrap_or((None, 1.0, None));
        let op_hlc = db.next_hlc();
        Database::append_op_tx(
            &db.conn,
            &op_hlc,
            "habit",
            &h.uid,
            OpKind::Upsert,
            &serde_json::json!({
                "uid": h.uid,
                "name": h.name,
                "section_uid": h.section_uid,
                "habit_type": habit_type,
                "goal": h.goal,
                "step": step,
                "unit": h.unit,
                "repeat_rrule": h.repeat_rrule,
                "reminders": h.reminders,
                "status": h.status,
                "archived_at": hsnap.archived_at,
                "encouragement": h.encouragement,
                "created_at": created_at,
                "icon": h.icon,
                "color": h.color,
                "start_date": h.start_date,
                "target_days": h.target_days,
                "auto_journal": h.auto_journal,
            }),
        )?;
        restored_uids.push(h.uid.clone());
    }
    for csnap in &snap.prev_habit_checkins {
        let existing_uids: Vec<String> = {
            let mut stmt = db.conn.prepare(
                "SELECT uid FROM habit_checkins WHERE habit_uid = ?1 AND stamp = ?2",
            )?;
            let rows = stmt
                .query_map(params![csnap.habit_uid, csnap.stamp], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };
        db.conn.execute(
            "DELETE FROM habit_checkins WHERE habit_uid = ?1 AND stamp = ?2",
            params![csnap.habit_uid, csnap.stamp],
        )?;
        let restored_uid = csnap.prev_row.as_ref().map(|(u, ..)| u.as_str());
        for del_uid in existing_uids {
            if Some(del_uid.as_str()) != restored_uid {
                let op_hlc = db.next_hlc();
                Database::append_op_tx(
                    &db.conn,
                    &op_hlc,
                    "habit_checkin",
                    &del_uid,
                    OpKind::Delete,
                    &serde_json::json!({
                        "uid": del_uid,
                        "habit_uid": csnap.habit_uid,
                        "stamp": csnap.stamp,
                    }),
                )?;
            }
        }
        if let Some((chk_uid, val, goal, status, checkin_at, op_at)) = &csnap.prev_row {
            db.conn.execute(
                "INSERT OR REPLACE INTO habit_checkins(uid, habit_uid, stamp, value, goal, status, checkin_at, op_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![chk_uid, csnap.habit_uid, csnap.stamp, val, goal, status, checkin_at, op_at],
            )?;
            let op_hlc = db.next_hlc();
            Database::append_op_tx(
                &db.conn,
                &op_hlc,
                "habit_checkin",
                chk_uid,
                OpKind::Upsert,
                &serde_json::json!({
                    "uid": chk_uid,
                    "habit_uid": csnap.habit_uid,
                    "stamp": csnap.stamp,
                    "value": val,
                    "goal": goal,
                    "status": status,
                    "checkin_at": checkin_at,
                    "op_at": op_at,
                }),
            )?;
        }
        db.conn.execute(
            "UPDATE habits SET total_checkins = ?2 WHERE uid = ?1",
            params![csnap.habit_uid, csnap.prev_total_checkins],
        )?;
        restored_uids.push(csnap.habit_uid.clone());
    }
    if let Some(prev_cfg) = &snap.prev_focus_config {
        db.save_focus_config(prev_cfg)?;
        restored_uids.push("focus_config".into());
    }
    for huid in &snap.created_habit_uids {
        db.conn.execute("DELETE FROM habit_checkins WHERE habit_uid = ?1", [huid])?;
        db.conn.execute("DELETE FROM habit_journal WHERE habit_uid = ?1", [huid])?;
        db.conn.execute("DELETE FROM habits WHERE uid = ?1", [huid])?;
        let op_hlc = db.next_hlc();
        Database::append_op_tx(
            &db.conn,
            &op_hlc,
            "habit",
            huid,
            OpKind::Delete,
            &serde_json::json!({ "uid": huid }),
        )?;
        restored_uids.push(huid.clone());
    }
    for (tag_uid, prev_pin) in &snap.toggled_tag_pins {
        db.conn.execute(
            "UPDATE tags SET pinned = ?2 WHERE uid = ?1",
            params![tag_uid, if *prev_pin { 1 } else { 0 }],
        )?;
        let op_hlc = db.next_hlc();
        Database::append_op_tx(
            &db.conn,
            &op_hlc,
            "tag",
            tag_uid,
            OpKind::Patch,
            &serde_json::json!({ "pinned": *prev_pin }),
        )?;
        restored_uids.push(tag_uid.clone());
    }
    for tuid in &snap.created_tag_uids {
        db.conn.execute("DELETE FROM item_tags WHERE tag_uid = ?1", [tuid])?;
        db.conn.execute("DELETE FROM tags WHERE uid = ?1", [tuid])?;
        let op_hlc = db.next_hlc();
        Database::append_op_tx(
            &db.conn,
            &op_hlc,
            "tag",
            tuid,
            OpKind::Delete,
            &serde_json::json!({ "uid": tuid }),
        )?;
        restored_uids.push(tuid.clone());
    }
    for suid in &snap.created_section_uids {
        let affected_items: Vec<String> = {
            let mut stmt = db
                .conn
                .prepare("SELECT uid FROM items WHERE section_uid = ?1")?;
            let rows = stmt
                .query_map([suid], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };
        db.conn.execute("UPDATE items SET section_uid = NULL WHERE section_uid = ?1", [suid])?;
        for i_uid in affected_items {
            let op_hlc = db.next_hlc();
            Database::append_op_tx(
                &db.conn,
                &op_hlc,
                "item",
                &i_uid,
                OpKind::Patch,
                &serde_json::json!({ "section_uid": serde_json::Value::Null, "updated_at": now }),
            )?;
        }
        db.conn.execute("DELETE FROM sections WHERE uid = ?1", [suid])?;
        let op_hlc = db.next_hlc();
        Database::append_op_tx(
            &db.conn,
            &op_hlc,
            "section",
            suid,
            OpKind::Delete,
            &serde_json::json!({ "uid": suid }),
        )?;
        restored_uids.push(suid.clone());
    }
    for luid in &snap.created_list_uids {
        let sec_uids: Vec<String> = {
            let mut stmt = db
                .conn
                .prepare("SELECT uid FROM sections WHERE list_uid = ?1")?;
            let rows = stmt
                .query_map([luid], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };
        db.conn.execute("DELETE FROM sections WHERE list_uid = ?1", [luid])?;
        for suid in sec_uids {
            let op_hlc = db.next_hlc();
            Database::append_op_tx(
                &db.conn,
                &op_hlc,
                "section",
                &suid,
                OpKind::Delete,
                &serde_json::json!({ "uid": suid }),
            )?;
        }
        db.conn.execute("DELETE FROM lists WHERE uid = ?1", [luid])?;
        let op_hlc = db.next_hlc();
        Database::append_op_tx(
            &db.conn,
            &op_hlc,
            "list",
            luid,
            OpKind::Delete,
            &serde_json::json!({ "uid": luid }),
        )?;
        restored_uids.push(luid.clone());
    }

    db.conn.execute(
        "UPDATE agent_runs SET status = 'rolled_back', rolled_back_at = ?2, updated_at = ?2 WHERE id = ?1",
        params![run_id, now],
    )?;
    let _ = db.append_agent_run_op(run_id);

    Ok(AiApplyResultDto {
        run_id: run_id.to_string(),
        status: "rolled_back".into(),
        applied_count: restored_uids.len(),
        blocked_count: 0,
        affected_uids: restored_uids,
        can_rollback: false,
    })
}

pub fn prune_agent_runs(db: &Database, max_keep: usize) -> Result<usize> {
    let keep = max_keep.clamp(5, 200) as i64;
    let deleted = db.conn.execute(
        "DELETE FROM agent_runs
         WHERE id NOT IN (
           SELECT id FROM agent_runs
           ORDER BY created_at DESC, rowid DESC
           LIMIT ?1
         )",
        [keep],
    )?;
    if deleted > 0 {
        db.conn.execute(
            "DELETE FROM agent_run_snapshots WHERE run_id NOT IN (SELECT id FROM agent_runs)",
            [],
        )?;
    }
    Ok(deleted)
}

#[allow(clippy::too_many_arguments)]
pub fn record_proposed_agent_run(
    db: &mut Database,
    run_id: &str,
    provider: &str,
    model_id: &str,
    session_id: Option<&str>,
    scope: &str,
    scope_id: Option<&str>,
    prompt: &str,
    changeset: &AiChangeSetDto,
    diff: &AiDiffPreviewDto,
    est_input_tokens: usize,
    source_device: Option<&str>,
) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    let changeset_json = serde_json::to_string(changeset)?;
    let diff_json = serde_json::to_string(diff)?;
    let scope_norm = if scope.trim().is_empty() { "all" } else { scope.trim() };
    let src_dev = source_device
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| db.device_id().to_string());
    db.conn.execute(
        "INSERT INTO agent_runs(
            id, provider, model_id, session_id, prompt, summary, status,
            ops_applied, ops_blocked, created_at, diff_json,
            scope, scope_id, changeset_json, est_input_tokens, source_device, updated_at
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'proposed', 0, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?8)
         ON CONFLICT(id) DO UPDATE SET
            provider = excluded.provider,
            model_id = excluded.model_id,
            session_id = excluded.session_id,
            prompt = excluded.prompt,
            summary = excluded.summary,
            ops_blocked = excluded.ops_blocked,
            diff_json = excluded.diff_json,
            scope = excluded.scope,
            scope_id = excluded.scope_id,
            changeset_json = excluded.changeset_json,
            est_input_tokens = excluded.est_input_tokens,
            source_device = COALESCE(excluded.source_device, agent_runs.source_device),
            updated_at = excluded.updated_at",
        params![
            run_id,
            provider,
            model_id,
            session_id,
            prompt,
            changeset.summary,
            diff.blocked_count as i64,
            now,
            diff_json,
            scope_norm,
            scope_id,
            changeset_json,
            est_input_tokens as i64,
            src_dev
        ],
    )?;
    let _ = db.append_agent_run_op(run_id);
    let keep_limit = db
        .get_app_prefs()
        .map(|p| p.ai.history_limit)
        .unwrap_or(20);
    let _ = prune_agent_runs(db, keep_limit);
    Ok(())
}

pub fn dismiss_agent_run(db: &mut Database, run_id: &str) -> Result<bool> {
    let deleted = db.conn.execute(
        "DELETE FROM agent_runs WHERE id = ?1 AND status IN ('proposed', 'failed', 'blocked')",
        [run_id],
    )?;
    if deleted > 0 {
        let _ = db
            .conn
            .execute("DELETE FROM agent_run_snapshots WHERE run_id = ?1", [run_id]);
        let _ = db.append_agent_run_delete_op(run_id);
    }
    Ok(deleted > 0)
}

pub fn list_agent_runs(db: &Database, limit: usize) -> Result<Vec<AiRunRecordDto>> {
    let mut stmt = db.conn.prepare(
        "SELECT r.id, r.provider, r.model_id, r.session_id, r.prompt, r.summary,
                r.status, r.ops_applied, r.ops_blocked,
                EXISTS(SELECT 1 FROM agent_run_snapshots s WHERE s.run_id = r.id) AS has_snap,
                r.created_at, r.rolled_back_at, r.diff_json,
                COALESCE(r.scope, 'all'), r.scope_id, r.changeset_json,
                COALESCE(r.est_input_tokens, 0), r.source_device
         FROM agent_runs r
         ORDER BY r.created_at DESC, r.rowid DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit.clamp(1, 200) as i64], |r| {
        let status: String = r.get(6)?;
        let has_snap: bool = r.get::<_, i64>(9)? != 0;
        let diff_raw: Option<String> = r.get(12)?;
        let diff = diff_raw
            .as_deref()
            .and_then(|s| serde_json::from_str::<AiDiffPreviewDto>(s).ok());
        let changeset_raw: Option<String> = r.get(15)?;
        let changeset = changeset_raw
            .as_deref()
            .and_then(|s| serde_json::from_str::<AiChangeSetDto>(s).ok());
        Ok(AiRunRecordDto {
            id: r.get(0)?,
            provider: r.get(1)?,
            model_id: r.get(2)?,
            session_id: r.get(3)?,
            prompt: r.get(4)?,
            summary: r.get(5)?,
            can_rollback: has_snap && status == "applied",
            status,
            ops_applied: r.get::<_, i64>(7)? as usize,
            ops_blocked: r.get::<_, i64>(8)? as usize,
            created_at: r.get(10)?,
            rolled_back_at: r.get(11)?,
            diff,
            scope: r.get(13)?,
            scope_id: r.get(14)?,
            changeset,
            est_input_tokens: r.get::<_, i64>(16)?.max(0) as usize,
            source_device: r.get(17)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

#[allow(clippy::too_many_arguments)]
pub fn record_failed_agent_run(
    db: &mut Database,
    run_id: &str,
    provider: &str,
    model_id: &str,
    prompt: &str,
    error_summary: &str,
    source_device: Option<&str>,
) -> Result<()> {
    let now = Utc::now().to_rfc3339();
    let src_dev = source_device
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| db.device_id().to_string());
    db.conn.execute(
        "INSERT INTO agent_runs(id, provider, model_id, session_id, prompt, summary, status, ops_applied, ops_blocked, created_at, source_device, updated_at)
         VALUES (?1, ?2, ?3, NULL, ?4, ?5, 'failed', 0, 0, ?6, ?7, ?6)
         ON CONFLICT(id) DO UPDATE SET
            summary = excluded.summary,
            status = 'failed',
            source_device = COALESCE(excluded.source_device, agent_runs.source_device),
            updated_at = excluded.updated_at",
        params![run_id, provider, model_id, prompt, error_summary, now, src_dev],
    )?;
    let _ = db.append_agent_run_op(run_id);
    let keep_limit = db
        .get_app_prefs()
        .map(|p| p.ai.history_limit)
        .unwrap_or(20);
    let _ = prune_agent_runs(db, keep_limit);
    Ok(())
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let prefix: String = s.chars().take(max_chars).collect();
    format!("{prefix}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_blocks_delete_and_ai_protected_items() {
        let mut db = Database::open_in_memory("test").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();

        let protected = db
            .upsert_item(UpsertItemInput {
                uid: Some("prot-1".into()),
                kind: None,
                title: "Secret bank PIN".into(),
                desc: None,
                content: Some("1234".into()),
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
        db.set_entity_ai_protected("item", &protected.uid, true).unwrap();

        let normal = db
            .upsert_item(UpsertItemInput {
                uid: Some("norm-1".into()),
                kind: None,
                title: "Organize groceries".into(),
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

        let ctx = build_context_payload(&db, "all", None, true, 50).unwrap();
        let items_arr = ctx["items"].as_array().unwrap();
        assert!(items_arr.iter().any(|x| x["uid"] == "norm-1"));
        assert!(!items_arr.iter().any(|x| x["uid"] == "prot-1"));

        let cs = AiChangeSetDto {
            summary: "Mixed batch".into(),
            reasoning: None,
            ops: vec![
                AiProposalOpDto {
                    op: "delete_task".into(),
                    uid: Some(normal.uid.clone()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "update_task".into(),
                    uid: Some(protected.uid.clone()),
                    title: Some("Hacked".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "split_checklist".into(),
                    uid: Some(normal.uid.clone()),
                    checklist: vec!["Milk".into(), "Eggs".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let diff = preview_changeset(&db, &cs).unwrap();
        assert_eq!(diff.blocked_count, 2);
        assert_eq!(diff.allowed_count, 1);
        assert!(!diff.ops[0].allowed);
        assert!(!diff.ops[1].allowed);
        assert!(diff.ops[2].allowed);
    }

    #[test]
    fn apply_and_rollback_restores_exact_state() {
        let mut db = Database::open_in_memory("test").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();

        db.upsert_item(UpsertItemInput {
            uid: Some("t-1".into()),
            kind: None,
            title: "Original title".into(),
            desc: None,
            content: Some("Original body".into()),
            list_uid: inbox.clone(),
            section_uid: None,
            parent_uid: None,
            priority: Some("low".into()),
            pinned: None,
            tags: vec!["work".into()],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();

        let cs = AiChangeSetDto {
            summary: "Refine & add subtask task".into(),
            reasoning: None,
            ops: vec![
                AiProposalOpDto {
                    op: "update_task".into(),
                    uid: Some("t-1".into()),
                    title: Some("AI Updated Title".into()),
                    priority: Some("high".into()),
                    checklist: vec!["Step A".into()],
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_task".into(),
                    title: Some("Follow-up task".into()),
                    list_uid: Some(inbox),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let res = apply_changeset(&mut db, None, "agy_cli", "gemini-4-neon-high", None, "test", &cs).unwrap();
        assert_eq!(res.applied_count, 2);
        assert_eq!(res.affected_uids.len(), 2);
        let created_uid = res.affected_uids[1].clone();

        let after_apply = db.get_item_detail("t-1").unwrap().unwrap();
        assert_eq!(after_apply.title, "AI Updated Title");
        assert_eq!(after_apply.priority, "high");
        assert_eq!(after_apply.checklist.len(), 1);
        assert!(db.get_item_detail(&created_uid).unwrap().is_some());

        let rb = rollback_agent_run(&mut db, &res.run_id).unwrap();
        assert_eq!(rb.status, "rolled_back");

        let restored = db.get_item_detail("t-1").unwrap().unwrap();
        assert_eq!(restored.title, "Original title");
        assert_eq!(restored.priority, "low");
        assert_eq!(restored.checklist.len(), 0);
        assert!(db.get_item_detail(&created_uid).unwrap().is_none());
    }

    #[test]
    fn compact_context_and_custom_system_prompt_work() {
        let mut db = Database::open_in_memory("test").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();

        db.upsert_item(UpsertItemInput {
            uid: Some("gro-1".into()),
            kind: None,
            title: "Купить продукты".into(),
            desc: None,
            content: None,
            list_uid: inbox,
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec!["еда".into()],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        db.set_checklist(
            "gro-1",
            &[
                ChecklistItem {
                    id: "c1".into(),
                    title: "Помидоры".into(),
                    completed: true,
                    sort_order: 0,
                    completed_at: None,
                    reminder_at: None,
                },
                ChecklistItem {
                    id: "c2".into(),
                    title: "Курица".into(),
                    completed: false,
                    sort_order: 1024,
                    completed_at: None,
                    reminder_at: None,
                },
            ],
        )
        .unwrap();

        let ctx = build_context_payload(&db, "task", Some("gro-1"), true, 50).unwrap();
        assert!(ctx["lists"][0].is_array());
        assert_eq!(ctx["items"][0]["checklist"][0], "[x] Помидоры");
        assert!(ctx.get("safety_rules").is_none());

        let prompt = build_agent_prompt("Сгруппируй", &ctx, Some("Отвечай в стиле Максима Дорофеева."));
        assert!(prompt.contains("Максим"));
        assert!(estimate_tokens(&prompt) > 50);

        for sc in ["pomodoro", "calendar", "habits", "statistics", "next7_days"] {
            let sctx = build_context_payload(&db, sc, None, true, 20).unwrap();
            assert_eq!(sctx["scope"], sc);
        }
        let pctx = build_context_payload(&db, "pomodoro", None, true, 20).unwrap();
        assert!(pctx.get("focus_config").is_some());
        assert!(pctx.get("focus_totals").is_some());
        let stctx = build_context_payload(&db, "statistics", None, true, 20).unwrap();
        assert!(stctx.get("statistics_month").is_some());
    }

    #[test]
    fn full_parity_ops_diff_and_rollback_restore_everything() {
        let mut db = Database::open_in_memory("test").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();

        db.upsert_item(UpsertItemInput {
            uid: Some("t-full".into()),
            kind: None,
            title: "Купить продукты".into(),
            desc: None,
            content: None,
            list_uid: inbox.clone(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: Some(false),
            tags: vec![],
            start_at: None,
            due_at: None,
            all_day: None,
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        db.set_checklist(
            "t-full",
            &[
                ChecklistItem {
                    id: "k1".into(),
                    title: "Молоко".into(),
                    completed: true,
                    sort_order: 0,
                    completed_at: None,
                    reminder_at: None,
                },
                ChecklistItem {
                    id: "k2".into(),
                    title: "Яблоки".into(),
                    completed: false,
                    sort_order: 1024,
                    completed_at: None,
                    reminder_at: None,
                },
            ],
        )
        .unwrap();

        let cs = AiChangeSetDto {
            summary: "Full parity check".into(),
            reasoning: None,
            ops: vec![
                AiProposalOpDto {
                    op: "set_checklist".into(),
                    uid: Some("t-full".into()),
                    checklist_mode: Some("replace".into()),
                    checklist: vec!["Овощи и фрукты: Яблоки".into(), "Молоко".into()],
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "pin_task".into(),
                    uid: Some("t-full".into()),
                    pinned: Some(true),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_subtask".into(),
                    parent_uid: Some("t-full".into()),
                    title: Some("Взять пакеты".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_list".into(),
                    list_name: Some("Покупки недели".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_tag".into(),
                    title: Some("супермаркет".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_habit".into(),
                    title: Some("Вода 2л".into()),
                    goal: Some(2.0),
                    unit: Some("л".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_filter".into(),
                    title: Some("Важное сегодня".into()),
                    date_scope: Some("today".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_template".into(),
                    title: Some("Список еды".into()),
                    checklist: vec!["Молоко".into()],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let res = apply_changeset(&mut db, None, "agy_cli", "gemini-4-neon-high", None, "parity", &cs).unwrap();
        assert_eq!(res.applied_count, 8);
        let t_after = db.get_item_detail("t-full").unwrap().unwrap();
        assert!(t_after.pinned);
        assert_eq!(t_after.subtasks.len(), 1);
        // Preserved completed flag on "Молоко" after checklist replacement
        assert!(t_after.checklist.iter().find(|c| c.title == "Молоко").unwrap().completed);

        let runs = list_agent_runs(&db, 10).unwrap();
        assert!(runs[0].diff.is_some());
        assert!(!runs[0].diff.as_ref().unwrap().ops[0].detail_lines.is_empty());

        rollback_agent_run(&mut db, &res.run_id).unwrap();
        let t_restored = db.get_item_detail("t-full").unwrap().unwrap();
        assert!(!t_restored.pinned);
        assert_eq!(t_restored.subtasks.len(), 0);
        assert_eq!(t_restored.checklist.len(), 2);
        assert!(db.list_habits().unwrap().is_empty());
        assert!(db.list_custom_filters().unwrap().is_empty());
        assert!(db.list_task_templates().unwrap().is_empty());
        assert!(!db.get_sidebar_counts(None).unwrap().lists.iter().any(|l| l.name == "Покупки недели"));
    }

    #[test]
    fn phase1a_ai_validation_atomicity_and_rollback_conflict() {
        let mut db = Database::open_in_memory("ai-p1a").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();

        // 1. Normalized-empty tag name "###" is rejected by preview_changeset
        let bad_tag = AiChangeSetDto {
            summary: "Bad tag".into(),
            reasoning: None,
            ops: vec![AiProposalOpDto {
                op: "create_tag".into(),
                title: Some("###".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let prev = preview_changeset(&db, &bad_tag).unwrap();
        assert_eq!(prev.blocked_count, 1);
        assert_eq!(prev.allowed_count, 0);

        // 2. Truncation shield: >16000 char note emits content_truncated and blocks shrinking overwrite
        let long_body = "А".repeat(16500);
        db.upsert_item(UpsertItemInput {
            uid: Some("long-1".into()),
            kind: Some("note".into()),
            title: "Длинная заметка".into(),
            desc: None,
            content: Some(long_body),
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
        let ctx = build_context_payload(&db, "task", Some("long-1"), false, 10).unwrap();
        assert_eq!(ctx["items"][0]["content_truncated"], true);
        let shrink_cs = AiChangeSetDto {
            summary: "Shrink".into(),
            reasoning: None,
            ops: vec![AiProposalOpDto {
                op: "update_task".into(),
                uid: Some("long-1".into()),
                content: Some("короткий текст".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let shrink_prev = preview_changeset(&db, &shrink_cs).unwrap();
        assert_eq!(shrink_prev.blocked_count, 1);

        // 3. Rollback conflict: manual edit after AI run refuses silent overwrite
        db.upsert_item(UpsertItemInput {
            uid: Some("rb-1".into()),
            kind: Some("task".into()),
            title: "Исходное".into(),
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
        let cs = AiChangeSetDto {
            summary: "Rename".into(),
            reasoning: None,
            ops: vec![AiProposalOpDto {
                op: "update_task".into(),
                uid: Some("rb-1".into()),
                title: Some("AI заголовок".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let applied = apply_changeset(&mut db, None, "test", "m", None, "rename", &cs).unwrap();
        db.toggle_item_pin("rb-1").unwrap();
        let rb_res = rollback_agent_run(&mut db, &applied.run_id);
        assert!(rb_res.is_err(), "rollback must abort when task was edited manually after AI run");

        // 4. Atomicity: if op #2 fails inside SQLite, op #1 (create_task) must roll back completely
        db.conn
            .execute_batch(
                "CREATE TRIGGER fail_list_insert BEFORE INSERT ON lists
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
            )
            .unwrap();
        let atomic_cs = AiChangeSetDto {
            summary: "Atomic fail".into(),
            reasoning: None,
            ops: vec![
                AiProposalOpDto {
                    op: "create_task".into(),
                    title: Some("Должна откатиться".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "create_list".into(),
                    list_name: Some("Упадёт".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let atomic_res = apply_changeset(&mut db, None, "test", "m", None, "atomic", &atomic_cs);
        assert!(atomic_res.is_err(), "op #2 trigger failure must fail apply_changeset");
        let leaked_tasks: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM items WHERE title = 'Должна откатиться'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leaked_tasks, 0, "op #1 must roll back atomically on op #2 failure");
        let leaked_runs: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM agent_runs WHERE prompt = 'atomic'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(leaked_runs, 0, "failed run record must roll back atomically");
        db.conn.execute_batch("DROP TRIGGER fail_list_insert;").unwrap();
    }

    #[test]
    fn bl042_advisory_habit_focus_and_batch_reschedule_rollback() {
        let adv_raw = json!({
            "summary": "Анализ недели",
            "advisory_markdown": "## Итог\nСнизьте нагрузку на **четверг**.",
            "insights": ["Пик фокуса утром", "Много просрочки"],
            "follow_ups": ["Перенести 3 задачи на пятницу"],
            "ops": []
        })
        .to_string();
        let adv = extract_changeset_from_text(&adv_raw).unwrap();
        assert!(adv.ops.is_empty());
        assert_eq!(adv.insights.len(), 2);
        assert_eq!(adv.follow_ups.len(), 1);
        assert!(adv.advisory_markdown.unwrap().contains("четверг"));

        let mut db = Database::open_in_memory("ai-bl042").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();

        let hab = db.create_habit("Чтение", Some("10 стр"), 10.0, Some("стр"), None).unwrap();
        let orig_focus = db.load_focus_config().unwrap();

        db.upsert_item(UpsertItemInput {
            uid: Some("br-ok".into()),
            kind: None,
            title: "Открытая задача".into(),
            desc: None,
            content: None,
            list_uid: inbox.clone(),
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: Some("2026-12-20T10:00:00+00:00".into()),
            all_day: Some(false),
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("br-prot".into()),
            kind: None,
            title: "Защищённая задача".into(),
            desc: None,
            content: None,
            list_uid: inbox,
            section_uid: None,
            parent_uid: None,
            priority: None,
            pinned: None,
            tags: vec![],
            start_at: None,
            due_at: Some("2026-12-20T11:00:00+00:00".into()),
            all_day: Some(false),
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        db.set_entity_ai_protected("item", "br-prot", true).unwrap();

        let cs = AiChangeSetDto {
            summary: "Оптимизация привычки, фокуса и перенос".into(),
            ops: vec![
                AiProposalOpDto {
                    op: "update_habit".into(),
                    habit_uid: Some(hab.uid.clone()),
                    goal_value: Some(20.0),
                    goal_unit: Some("стр".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "checkin_habit".into(),
                    habit_uid: Some(hab.uid.clone()),
                    day_key: Some("2026-12-20".into()),
                    value: Some(20.0),
                    note: Some("Отличная сессия".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "update_focus_config".into(),
                    pomo_minutes: Some(45),
                    short_break_minutes: Some(10),
                    daily_goal: Some(6),
                    pink_noise_enabled: Some(true),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "batch_reschedule".into(),
                    item_uids: vec!["br-ok".into(), "br-prot".into()],
                    due_at: Some("2026-12-23T10:00:00+00:00".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let preview = preview_changeset(&db, &cs).unwrap();
        assert_eq!(preview.allowed_count, 4);
        assert!(preview.ops[3].detail_lines.iter().any(|l| l.contains("Пропущено")));

        let applied = apply_changeset(&mut db, None, "test", "m", None, "bl042", &cs).unwrap();
        assert!(applied.can_rollback);

        let h_after = db.list_habits().unwrap().into_iter().find(|h| h.uid == hab.uid).unwrap();
        assert_eq!(h_after.goal, 20.0);
        let f_after = db.load_focus_config().unwrap();
        assert_eq!(f_after.pomo_minutes, 45);
        assert_eq!(f_after.short_break_minutes, 10);
        assert!(f_after.pink_noise_auto);
        assert_eq!(db.get_item_detail("br-ok").unwrap().unwrap().due_at.as_deref(), Some("2026-12-23T10:00:00+00:00"));
        assert_eq!(db.get_item_detail("br-prot").unwrap().unwrap().due_at.as_deref(), Some("2026-12-20T11:00:00+00:00"));

        let rb = rollback_agent_run(&mut db, &applied.run_id).unwrap();
        assert_eq!(rb.status, "rolled_back");
        let h_rb = db.list_habits().unwrap().into_iter().find(|h| h.uid == hab.uid).unwrap();
        assert_eq!(h_rb.goal, 10.0);
        assert_eq!(h_rb.total_checkins, 0);
        assert_eq!(db.load_focus_config().unwrap().pomo_minutes, orig_focus.pomo_minutes);
        assert_eq!(db.get_item_detail("br-ok").unwrap().unwrap().due_at.as_deref(), Some("2026-12-20T10:00:00+00:00"));
    }

    #[test]
    fn test_proposed_agent_run_persists_reopens_transitions_and_prunes() {
        let mut db = Database::open_in_memory("test_ai_hist").unwrap();
        db.ensure_default_inbox().unwrap();
        let inbox = db.default_inbox_uid().unwrap();

        let mut prefs = db.get_app_prefs().unwrap();
        prefs.ai.history_limit = 5;
        db.save_app_prefs(&prefs).unwrap();

        // Seed 6 proposed runs so pruning enforces history_limit=5.
        for i in 0..6 {
            let cs = AiChangeSetDto {
                summary: format!("Proposal {i}"),
                ops: vec![AiProposalOpDto {
                    op: "create_task".into(),
                    title: Some(format!("Task from AI {i}")),
                    list_uid: Some(inbox.clone()),
                    ..Default::default()
                }],
                ..Default::default()
            };
            let diff = preview_changeset(&db, &cs).unwrap();
            record_proposed_agent_run(
                &mut db,
                &format!("run_{i}"),
                "desktop_relay",
                "gemini-4-neon-high",
                Some("sid-1"),
                "today",
                None,
                &format!("Prompt {i}"),
                &cs,
                &diff,
                1234 + i,
                Some("phone-1"),
            )
            .unwrap();
        }

        let runs = list_agent_runs(&db, 20).unwrap();
        assert_eq!(runs.len(), 5, "history_limit=5 should prune oldest run_0");
        assert_eq!(runs[0].id, "run_5");
        assert_eq!(runs[0].status, "proposed");
        assert_eq!(runs[0].scope, "today");
        assert_eq!(runs[0].est_input_tokens, 1239);
        assert!(runs[0].changeset.is_some());
        assert!(runs.iter().all(|r| r.id != "run_0"));

        // Apply run_5 -> transitions in-place to applied, preserving scope & est_input_tokens.
        let cs5 = runs[0].changeset.clone().unwrap();
        let applied = apply_changeset(
            &mut db,
            Some("run_5"),
            "desktop_relay",
            "gemini-4-neon-high",
            Some("sid-1"),
            "Prompt 5",
            &cs5,
        )
        .unwrap();
        assert_eq!(applied.run_id, "run_5");
        assert_eq!(applied.status, "applied");

        let runs_after = list_agent_runs(&db, 20).unwrap();
        let r5 = runs_after.iter().find(|r| r.id == "run_5").unwrap();
        assert_eq!(r5.status, "applied");
        assert_eq!(r5.scope, "today");
        assert_eq!(r5.est_input_tokens, 1239);
        assert!(r5.can_rollback);

        // Dismissing applied run must fail-safe (delete nothing); dismissing proposed run works.
        assert!(!dismiss_agent_run(&mut db, "run_5").unwrap());
        assert!(dismiss_agent_run(&mut db, "run_4").unwrap());
        let runs_final = list_agent_runs(&db, 20).unwrap();
        assert_eq!(runs_final.len(), 4);
        assert!(runs_final.iter().all(|r| r.id != "run_4"));
    }

    #[test]
    fn test_agent_run_sync_op_roundtrip() {
        let mut phone = Database::open_in_memory("phone-dev").unwrap();
        phone.ensure_default_inbox().unwrap();
        let inbox = phone.default_inbox_uid().unwrap();

        let cs = AiChangeSetDto {
            summary: "Plan from phone".into(),
            ops: vec![AiProposalOpDto {
                op: "create_task".into(),
                title: Some("Synced AI Task".into()),
                list_uid: Some(inbox.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let diff = preview_changeset(&phone, &cs).unwrap();
        record_proposed_agent_run(
            &mut phone,
            "sync_run_1",
            "desktop_relay",
            "gemini-4-neon-low",
            Some("sid-sync"),
            "today",
            None,
            "Organize today",
            &cs,
            &diff,
            888,
            Some("phone-dev"),
        )
        .unwrap();

        let ops1: Vec<ticklite_sync_proto::SyncOp> = phone.pending_ops(50).unwrap().into_iter().map(|(_, o)| o).collect();
        assert!(ops1.iter().any(|o| o.entity_type == "agent_run" && o.entity_uid == "sync_run_1"));

        let mut desktop = Database::open_in_memory("desktop-dev").unwrap();
        desktop.ensure_default_inbox().unwrap();
        desktop.apply_remote_ops(&ops1).unwrap();

        let d_runs = list_agent_runs(&desktop, 20).unwrap();
        assert_eq!(d_runs.len(), 1);
        assert_eq!(d_runs[0].id, "sync_run_1");
        assert_eq!(d_runs[0].status, "proposed");
        assert_eq!(d_runs[0].source_device.as_deref(), Some("phone-dev"));
        assert_eq!(d_runs[0].est_input_tokens, 888);
        assert!(d_runs[0].changeset.is_some());

        // Apply on desktop -> status transitions to applied and propagates back
        let cs_re = d_runs[0].changeset.clone().unwrap();
        apply_changeset(
            &mut desktop,
            Some("sync_run_1"),
            "desktop_relay",
            "gemini-4-neon-low",
            Some("sid-sync"),
            "Organize today",
            &cs_re,
        )
        .unwrap();
        let ops2: Vec<ticklite_sync_proto::SyncOp> = desktop.pending_ops(50).unwrap().into_iter().map(|(_, o)| o).collect();
        phone.apply_remote_ops(&ops2).unwrap();
        let p_runs = list_agent_runs(&phone, 20).unwrap();
        assert_eq!(p_runs[0].status, "applied");
        assert_eq!(p_runs[0].ops_applied, 1);

        // Snapshot export/import also carries recent agent_runs
        let (gz, _) = desktop.export_sync_snapshot_gz().unwrap();
        let mut fresh = Database::open_in_memory("fresh-dev").unwrap();
        fresh.import_sync_snapshot_gz(&gz).unwrap();
        let f_runs = list_agent_runs(&fresh, 20).unwrap();
        assert_eq!(f_runs.len(), 1);
        assert_eq!(f_runs[0].id, "sync_run_1");
        assert_eq!(f_runs[0].status, "applied");
    }

    #[test]
    fn preview_changeset_humanizes_jedi_fields_without_raw_codes() {
        let mut db = Database::open_in_memory("test_ai_jedi_human").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Work", None, Some("task")).unwrap();
        let it = db
            .upsert_item(UpsertItemInput {
                uid: Some("item_abc123".into()),
                kind: Some("task".into()),
                title: "Подготовить отчёт".into(),
                desc: None,
                content: None,
                list_uid: lst.uid,
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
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
        let cs = AiChangeSetDto {
            summary: "Перенос в неделю".into(),
            ops: vec![
                AiProposalOpDto {
                    op: "update_task".into(),
                    uid: Some(it.uid.clone()),
                    jedi_box: Some("can_week".into()),
                    is_green: Some(true),
                    priority: Some("low".into()),
                    ..Default::default()
                },
                AiProposalOpDto {
                    op: "update_task".into(),
                    uid: Some(it.uid),
                    mark_rephrased: Some(true),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let diff = preview_changeset(&db, &cs).unwrap();
        assert_eq!(diff.ops.len(), 1, "mark_rephrased-only no-op must be dropped");
        let op0 = &diff.ops[0];
        assert_eq!(op0.target_title, "Подготовить отчёт");
        assert!(op0.after.contains("На этой неделе"));
        assert!(op0.after.contains("🟢 К цели"));
        assert!(op0.after.contains("Низкий"));
        assert!(!op0.after.contains("can_week"));
        assert!(!op0.after.contains("update_task"));
        assert!(!op0.after.contains("is_green"));
    }

    #[test]
    fn bl205_selected_scope_packs_compact_slices_and_excludes_protected() {
        let mut db = Database::open_in_memory("test_bl205_selected").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Proj", None, Some("task")).unwrap();
        let t1 = db
            .upsert_item(UpsertItemInput {
                uid: Some("sel_1".into()),
                kind: Some("task".into()),
                title: "Big vague task".into(),
                desc: None,
                content: Some("A".repeat(300)),
                list_uid: lst.uid.clone(),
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
        for idx in 0..5 {
            db.add_checklist_item(&t1.uid, &format!("Step {idx}")).unwrap();
        }
        let t2 = db
            .upsert_item(UpsertItemInput {
                uid: Some("sel_prot".into()),
                kind: Some("task".into()),
                title: "Secret protected task".into(),
                desc: None,
                content: None,
                list_uid: lst.uid,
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
        db.set_entity_ai_protected("item", &t2.uid, true).unwrap();

        let payload = build_context_payload(&db, "selected", Some("sel_1,sel_prot,sel_1"), true, 20).unwrap();
        let items = payload["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["uid"], "sel_1");
        assert!(items[0]["notes_snippet"].as_str().unwrap().chars().count() <= 165);
        assert_eq!(items[0]["checklist_open"].as_array().unwrap().len(), 3);
        assert_eq!(payload["skipped_protected_count"], 1);
    }
}
