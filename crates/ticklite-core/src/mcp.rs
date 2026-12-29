use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};

use crate::db::{parse_rfc3339_ms, UpsertItemInput};
use crate::models::{priority_to_int, SmartView};
use crate::smart_date::parse_quick_add;
use crate::Database;

pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Clone)]
pub struct McpDispatchResult {
    pub response: Option<Value>,
    pub mutated: bool,
}

fn ok_resp(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn err_resp(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

fn text_tool_result(text: String, structured: Option<Value>, is_error: bool) -> Value {
    let mut res = json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    });
    if let Some(sv) = structured {
        res["structuredContent"] = sv;
    }
    res
}

pub fn parse_smart_view_str(kind: &str, uid_or_id: Option<&str>) -> Result<SmartView> {
    let k = kind.trim().to_lowercase();
    let v = match k.as_str() {
        "inbox" => SmartView::Inbox,
        "today" => SmartView::Today,
        "tomorrow" => SmartView::Tomorrow,
        "next7" | "next7_days" => SmartView::Next7Days,
        "all" | "all_open" => SmartView::AllOpen,
        "projects" => SmartView::Projects,
        "later" => SmartView::Later,
        "notes" => SmartView::Notes,
        "completed" => SmartView::Completed,
        "cancelled" | "wontdo" => SmartView::Cancelled,
        "trash" => SmartView::Trash,
        "list" => SmartView::List {
            uid: uid_or_id.context("missing uid for view=list")?.to_string(),
        },
        "tag" => SmartView::Tag {
            uid: uid_or_id
                .context("missing uid for view=tag")?
                .trim_start_matches('#')
                .to_lowercase(),
        },
        "filter" => SmartView::Filter {
            id: uid_or_id.context("missing id for view=filter")?.to_string(),
        },
        other => anyhow::bail!("Неизвестный view: {other}"),
    };
    Ok(v)
}

pub fn build_overview_json(db: &Database) -> Result<Value> {
    let counts = db.get_sidebar_counts(None)?;
    let filters = db.list_custom_filters()?;
    let habits = db.list_habits()?;
    let (tc, tm, dc, dm) = db.get_focus_totals()?;
    let active_habits = habits.iter().filter(|h| h.status == "active").count();
    let overdue_count = counts.today; // includes overdue + due today in local TZ
    let wg = db.list_window_groups()?;
    Ok(json!({
        "counts": {
            "inbox": counts.inbox,
            "today_and_overdue": counts.today,
            "tomorrow": counts.tomorrow,
            "next_7_days": counts.next_7_days,
            "all_open": counts.all_open,
            "notes": counts.notes,
            "completed": counts.completed,
            "cancelled": counts.cancelled,
            "trash": counts.trash,
            "due_today_bucket": overdue_count,
        },
        "lists": counts.lists,
        "tags": counts.tags,
        "filters_count": filters.len(),
        "habits_active": active_habits,
        "habits_total": habits.len(),
        "window_groups_count": wg.len(),
        "focus": {
            "total_sessions_all_time": tc,
            "total_minutes_all_time": tm,
            "today_sessions": dc,
            "today_minutes": dm,
        }
    }))
}

pub fn format_overview_md(val: &Value) -> String {
    let c = &val["counts"];
    let f = &val["focus"];
    let mut md = String::new();
    md.push_str("# Обзор TickLite\n\n");
    md.push_str(&format!(
        "- Сегодня (+просрочено): **{}**\n- Завтра: **{}**\n- Входящие: **{}**\n- Все открытые: **{}**\n- Заметки: **{}**\n- Выполнено: **{}** · Корзина: **{}**\n- Привычек активно: **{}** · Фильтров: **{}** · Групп окон: **{}**\n- Фокус сегодня: **{}** сессий ({} мин), всего: **{}** ({} мин)\n",
        c["today_and_overdue"], c["tomorrow"], c["inbox"], c["all_open"], c["notes"],
        c["completed"], c["trash"], val["habits_active"], val["filters_count"],
        val["window_groups_count"], f["today_sessions"], f["today_minutes"],
        f["total_sessions_all_time"], f["total_minutes_all_time"]
    ));
    if let Some(lists) = val["lists"].as_array() {
        md.push_str("\n## Списки\n");
        for l in lists {
            md.push_str(&format!(
                "- `{}` **{}** ({}) — открыто: {}\n",
                l["uid"].as_str().unwrap_or(""),
                l["name"].as_str().unwrap_or(""),
                l["kind"].as_str().unwrap_or("task"),
                l["open_count"]
            ));
        }
    }
    md
}

fn read_tool_schemas() -> Vec<Value> {
    vec![
        json!({
            "name": "get_overview",
            "description": "Returns overall TickLite workspace counts (inbox, today, tomorrow, next7, all_open, notes, completed, cancelled, trash), lists, tags, habits summary, window groups count, and Pomodoro focus totals.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "query_view",
            "description": "Lists tasks or notes from any TickLite view: inbox, today, tomorrow, next7_days, all_open, notes, completed, cancelled, trash, list, tag, or filter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "view": { "type": "string", "description": "View kind: inbox|today|tomorrow|next7_days|all_open|notes|completed|cancelled|trash|list|tag|filter" },
                    "uid": { "type": "string", "description": "Required when view is list, tag, or filter" },
                    "limit": { "type": "integer", "default": 100 },
                    "offset": { "type": "integer", "default": 0 },
                    "format": { "type": "string", "enum": ["json", "md"], "default": "json" }
                },
                "required": ["view"]
            }
        }),
        json!({
            "name": "list_lists_and_sections",
            "description": "Lists all folders/lists and their Kanban sections.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "list_tags",
            "description": "Lists all tags with hierarchy (parent_uid), colors, pinned state, sort_order, and recursive open task counts.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "list_filters",
            "description": "Lists all saved custom filters.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "get_item_detail",
            "description": "Returns full details for a single task or note including Markdown body, checklist items, subtasks, reminders, tags, attachments, and activity log.",
            "inputSchema": {
                "type": "object",
                "properties": { "uid": { "type": "string" } },
                "required": ["uid"]
            }
        }),
        json!({
            "name": "query_calendar",
            "description": "Queries tasks & external calendar events inside an ISO/RFC3339 date range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "start_iso": { "type": "string", "description": "RFC3339 or YYYY-MM-DD start bound (defaults to 7 days ago)" },
                    "end_iso": { "type": "string", "description": "RFC3339 or YYYY-MM-DD end bound (defaults to +30 days)" },
                    "include_completed": { "type": "boolean", "default": true }
                }
            }
        }),
        json!({
            "name": "list_habits",
            "description": "Lists all habits with goals, streaks, today completion status, and 7-day history.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "get_focus_stats",
            "description": "Returns Pomodoro configuration, total/today focus statistics, and recent focus session log entries.",
            "inputSchema": {
                "type": "object",
                "properties": { "limit": { "type": "integer", "default": 50 } }
            }
        }),
        json!({
            "name": "search_items",
            "description": "Full-text FTS5 search across task/note titles, Markdown descriptions, and tags.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "include_completed": { "type": "boolean", "default": true },
                    "limit": { "type": "integer", "default": 30 }
                },
                "required": ["query"]
            }
        }),
        json!({
            "name": "list_window_groups",
            "description": "Lists saved desktop window groups (TickLite windows + OS windows layouts and hotkeys).",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "get_jedi_today_anchor",
            "description": "Returns the calm live Jedi 'Must Today' anchor list (1-3 tasks, honoring vacation mode, hidden containers, defer_until, and no-list day) plus formatted_anchor Markdown.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 10, "default": 3 }
                },
                "additionalProperties": false
            }
        }),
    ]
}

fn write_tool_schemas() -> Vec<Value> {
    vec![
        json!({
            "name": "create_item",
            "description": "Creates a new task or note in TickLite and logs it to sync op_log.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "content": { "type": "string" },
                    "kind": { "type": "string", "enum": ["task", "note"], "default": "task" },
                    "list_uid": { "type": "string" },
                    "due_at": { "type": "string", "description": "RFC3339 timestamp or natural phrase like 'завтра 19:00'" },
                    "all_day": { "type": "boolean" },
                    "priority": { "type": "string", "enum": ["none", "low", "medium", "high"], "default": "none" },
                    "tags": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["title"]
            }
        }),
        json!({
            "name": "update_item",
            "description": "Updates fields on an existing task or note while preserving unspecified fields.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "uid": { "type": "string" },
                    "title": { "type": "string" },
                    "content": { "type": "string" },
                    "list_uid": { "type": "string" },
                    "start_at": { "type": ["string", "null"], "description": "Optional start ISO-8601 timestamp (preserves existing start_at when omitted)" },
                    "due_at": { "type": ["string", "null"] },
                    "all_day": { "type": "boolean" },
                    "priority": { "type": "string", "enum": ["none", "low", "medium", "high"] },
                    "repeat_rrule": { "type": ["string", "null"] }
                },
                "required": ["uid"]
            }
        }),
        json!({
            "name": "complete_item",
            "description": "Marks a task completed (supporting RRULE recurrence rollover) or reopens it.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "uid": { "type": "string" },
                    "completed": { "type": "boolean", "default": true }
                },
                "required": ["uid"]
            }
        }),
        json!({
            "name": "manage_checklist",
            "description": "Adds, toggles, or deletes a checklist row inside a task.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_uid": { "type": "string" },
                    "action": { "type": "string", "enum": ["add", "toggle", "delete"] },
                    "title": { "type": "string", "description": "Required when action='add'" },
                    "checklist_id": { "type": "string", "description": "Required when action='toggle' or 'delete'" }
                },
                "required": ["item_uid", "action"]
            }
        }),
        json!({
            "name": "create_subtask",
            "description": "Creates a child subtask linked to parent_uid.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "parent_uid": { "type": "string" },
                    "title": { "type": "string" }
                },
                "required": ["parent_uid", "title"]
            }
        }),
        json!({
            "name": "set_item_tags",
            "description": "Replaces the tag list on an item (newly created tags get top sort_order).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "item_uid": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["item_uid", "tags"]
            }
        }),
    ]
}

fn parse_flexible_iso_bound(raw: Option<&str>, default_dt: DateTime<Utc>) -> i64 {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return default_dt.timestamp_millis();
    };
    if let Some(ms) = parse_rfc3339_ms(s) {
        return ms;
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        if let Some(dt) = d.and_hms_opt(0, 0, 0) {
            return dt.and_utc().timestamp_millis();
        }
    }
    default_dt.timestamp_millis()
}

fn is_write_tool(name: &str) -> bool {
    matches!(
        name,
        "create_item" | "update_item" | "complete_item" | "manage_checklist" | "create_subtask" | "set_item_tags"
    )
}

fn call_tool(
    db: &mut Database,
    allow_write: bool,
    name: &str,
    args: &Value,
) -> std::result::Result<(Value, bool), (i64, String)> {
    if is_write_tool(name) && !allow_write {
        return Err((
            -32001,
            format!("Write tool '{name}' rejected: MCP server is in Read-Only mode"),
        ));
    }

    let mut exec = || -> Result<(Value, bool)> {
        match name {
            "get_overview" => {
                let data = build_overview_json(db)?;
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "query_view" => {
                let view_name = args.get("view").and_then(|v| v.as_str()).context("missing view")?;
                let uid_or_id = args
                    .get("uid")
                    .or_else(|| args.get("id"))
                    .and_then(|v| v.as_str());
                let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(100).clamp(1, 1000);
                let offset = args.get("offset").and_then(|v| v.as_i64()).unwrap_or(0).max(0);
                let format = args.get("format").and_then(|v| v.as_str()).unwrap_or("json");
                let sv = parse_smart_view_str(view_name, uid_or_id)?;
                if format == "md" {
                    let md = db.format_view_markdown(&sv, view_name, None)?;
                    Ok((text_tool_result(md, None, false), false))
                } else {
                    let items = db.query_smart_view(&sv, limit, offset, None)?;
                    let data = json!({ "view": view_name, "count": items.len(), "items": items });
                    Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
                }
            }
            "list_lists_and_sections" => {
                let sb = db.get_sidebar_counts(None)?;
                let sections = db.list_sections(None)?;
                let data = json!({ "lists": sb.lists, "sections": sections });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "list_tags" => {
                let sb = db.get_sidebar_counts(None)?;
                let data = json!({ "tags": sb.tags });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "list_filters" => {
                let filters = db.list_custom_filters()?;
                let data = json!({ "filters": filters });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "get_item_detail" => {
                let uid = args.get("uid").and_then(|v| v.as_str()).context("missing uid")?;
                let detail = db.get_item_detail(uid)?;
                let activity = if detail.is_some() {
                    db.list_item_activity(uid, 30).unwrap_or_default()
                } else {
                    Vec::new()
                };
                let data = json!({ "item": detail, "activity": activity });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "query_calendar" => {
                let now = Utc::now();
                let start_ms = parse_flexible_iso_bound(
                    args.get("start_iso").and_then(|v| v.as_str()),
                    now - Duration::days(7),
                );
                let end_ms = parse_flexible_iso_bound(
                    args.get("end_iso").and_then(|v| v.as_str()),
                    now + Duration::days(30),
                );
                let include_completed = args
                    .get("include_completed")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let items = db.query_calendar_range(start_ms, end_ms, include_completed)?;
                let ext = db.list_external_calendar_events(Some(start_ms), Some(end_ms))?;
                let data = json!({ "items": items, "external_events": ext });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "list_habits" => {
                let habits = db.list_habits()?;
                let data = json!({ "habits": habits });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "get_focus_stats" => {
                let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(50).clamp(1, 500);
                let config = db.load_focus_config()?;
                let (tc, tm, dc, dm) = db.get_focus_totals()?;
                let log = db.list_focus_log(limit)?;
                let data = json!({
                    "config": config,
                    "totals": {
                        "total_sessions_all_time": tc,
                        "total_minutes_all_time": tm,
                        "today_sessions": dc,
                        "today_minutes": dm,
                    },
                    "recent_sessions": log,
                });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "search_items" => {
                let q = args.get("query").and_then(|v| v.as_str()).context("missing query")?;
                let include_completed = args
                    .get("include_completed")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(30).clamp(1, 200) as usize;
                let res = db.search_fts(q, include_completed, limit)?;
                let data = serde_json::to_value(&res)?;
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "list_window_groups" => {
                let groups = db.list_window_groups()?;
                let data = json!({ "window_groups": groups });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            "get_jedi_today_anchor" => {
                let limit = args
                    .get("limit")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(3)
                    .clamp(1, 10) as usize;
                let anchor = crate::jedi::get_jedi_today_anchor(db, limit, None)?;
                let data = serde_json::to_value(&anchor)?;
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), false))
            }
            // Write tools (only reachable when allow_write == true)
            "create_item" => {
                let title = args.get("title").and_then(|v| v.as_str()).context("missing title")?.trim().to_string();
                anyhow::ensure!(!title.is_empty(), "title cannot be empty");
                let list_uid = match args.get("list_uid").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                    Some(l) => l.to_string(),
                    None => db.default_inbox_uid()?,
                };
                let (due_at, parsed_all_day) = match args.get("due_at").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
                    Some(raw) if parse_rfc3339_ms(raw).is_some() => (Some(raw.to_string()), false),
                    Some(raw) => {
                        let p = parse_quick_add(raw, Utc::now(), None);
                        (p.due_at, p.all_day)
                    }
                    None => (None, false),
                };
                let all_day = args.get("all_day").and_then(|v| v.as_bool()).unwrap_or(parsed_all_day);
                let tags: Vec<String> = args
                    .get("tags")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let created = db.upsert_item(UpsertItemInput {
                    uid: None,
                    kind: args.get("kind").and_then(|v| v.as_str()).map(String::from),
                    title,
                    desc: None,
                    content: args.get("content").and_then(|v| v.as_str()).map(String::from),
                    list_uid,
                    section_uid: None,
                    parent_uid: None,
                    priority: args.get("priority").and_then(|v| v.as_str()).map(String::from),
                    pinned: Some(false),
                    tags,
                    start_at: due_at.clone(),
                    due_at,
                    all_day: Some(all_day),
                    timezone: None,
                    repeat_rrule: None,
                    reminders: None,
                })?;
                let data = json!({ "created": created });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), true))
            }
            "update_item" => {
                let uid = args.get("uid").and_then(|v| v.as_str()).context("missing uid")?;
                let existing = db
                    .get_item_detail(uid)?
                    .with_context(|| format!("Задача не найдена: {uid}"))?;
                let title = args
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or(existing.title);
                let content = match args.get("content") {
                    Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => existing.content,
                };
                let list_uid = args
                    .get("list_uid")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or(existing.list_uid);
                let due_at_present = args.get("due_at").is_some();
                let start_at_present = args.get("start_at").is_some();
                let due_at = match args.get("due_at") {
                    Some(Value::Null) => None,
                    Some(Value::String(s)) if s.trim().is_empty() => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => existing.due_at.clone(),
                };
                let mut start_at = if start_at_present {
                    match args.get("start_at") {
                        Some(Value::Null) => None,
                        Some(Value::String(s)) if s.trim().is_empty() => None,
                        Some(Value::String(s)) => Some(s.clone()),
                        _ => existing.start_at.clone(),
                    }
                } else if due_at_present && due_at.is_none() {
                    None
                } else if due_at_present {
                    let old_st_ms = existing.start_at.as_deref().and_then(parse_rfc3339_ms);
                    let old_due_ms = existing.due_at.as_deref().and_then(parse_rfc3339_ms);
                    let new_due_ms = due_at.as_deref().and_then(parse_rfc3339_ms);
                    match (old_st_ms, old_due_ms, new_due_ms) {
                        // Single-point task (start == due) or multi-day/long (>12h) block -> move start with due
                        (Some(ost), Some(odue), Some(_)) if ost >= odue || (odue - ost) > 12 * 3_600_000 => {
                            due_at.clone()
                        }
                        // Same-day timed block (0 < dur <= 12h) -> shift start preserving duration
                        (Some(ost), Some(odue), Some(ndue)) if ost < odue => {
                            let dur_ms = odue - ost;
                            chrono::DateTime::from_timestamp_millis(ndue - dur_ms)
                                .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
                                .or_else(|| due_at.clone())
                        }
                        // Inverted or unparseable -> align start to due
                        (Some(ost), None, Some(ndue)) if ost > ndue => due_at.clone(),
                        _ => existing.start_at.clone(),
                    }
                } else {
                    existing.start_at.clone()
                };
                // Never leave inverted explicit start_at > due_at
                if let (Some(st_ms), Some(due_ms)) = (
                    start_at.as_deref().and_then(parse_rfc3339_ms),
                    due_at.as_deref().and_then(parse_rfc3339_ms),
                ) {
                    if st_ms > due_ms {
                        start_at = due_at.clone();
                    }
                }
                let all_day = args.get("all_day").and_then(|v| v.as_bool()).unwrap_or(existing.all_day);
                let priority = args
                    .get("priority")
                    .and_then(|v| v.as_str())
                    .map(|p| {
                        let _ = priority_to_int(p);
                        p.to_string()
                    })
                    .unwrap_or(existing.priority);
                let repeat_rrule = match args.get("repeat_rrule") {
                    Some(Value::Null) => None,
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => existing.repeat_rrule,
                };
                let updated = db.upsert_item(UpsertItemInput {
                    uid: Some(existing.uid),
                    kind: Some(existing.kind),
                    title,
                    desc: existing.desc,
                    content,
                    list_uid,
                    section_uid: existing.section_uid,
                    parent_uid: existing.parent_uid,
                    priority: Some(priority),
                    pinned: Some(existing.pinned),
                    tags: existing.tags,
                    start_at,
                    due_at,
                    all_day: Some(all_day),
                    timezone: existing.timezone,
                    repeat_rrule,
                    reminders: Some(existing.reminders),
                })?;
                let data = json!({ "updated": updated });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), true))
            }
            "complete_item" => {
                let uid = args.get("uid").and_then(|v| v.as_str()).context("missing uid")?;
                let want_completed = args.get("completed").and_then(|v| v.as_bool()).unwrap_or(true);
                let existing = db
                    .get_item_detail(uid)?
                    .with_context(|| format!("Задача не найдена: {uid}"))?;
                let updated = if want_completed {
                    let (det, _) = db.complete_item_with_cascade(uid)?;
                    det
                } else if existing.status != "open" {
                    db.set_item_status(uid, "open")?
                } else {
                    Some(existing)
                };
                let data = json!({ "item": updated });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), true))
            }
            "manage_checklist" => {
                let item_uid = args.get("item_uid").and_then(|v| v.as_str()).context("missing item_uid")?;
                let action = args.get("action").and_then(|v| v.as_str()).context("missing action")?;
                let updated = match action {
                    "add" => {
                        let title = args.get("title").and_then(|v| v.as_str()).context("missing title")?;
                        db.add_checklist_item(item_uid, title)?
                    }
                    "toggle" => {
                        let cid = args.get("checklist_id").and_then(|v| v.as_str()).context("missing checklist_id")?;
                        db.toggle_checklist_item(item_uid, cid)?
                    }
                    "delete" => {
                        let cid = args.get("checklist_id").and_then(|v| v.as_str()).context("missing checklist_id")?;
                        db.delete_checklist_item(item_uid, cid)?
                    }
                    other => anyhow::bail!("Unknown manage_checklist action: {other}"),
                };
                let data = json!({ "item": updated });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), true))
            }
            "create_subtask" => {
                let parent_uid = args.get("parent_uid").and_then(|v| v.as_str()).context("missing parent_uid")?;
                let title = args.get("title").and_then(|v| v.as_str()).context("missing title")?;
                let sub = db.create_subtask(parent_uid, title)?;
                let data = json!({ "subtask": sub });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), true))
            }
            "set_item_tags" => {
                let item_uid = args.get("item_uid").and_then(|v| v.as_str()).context("missing item_uid")?;
                let tags: Vec<String> = args
                    .get("tags")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .context("missing tags array")?;
                let updated = db.set_item_tags(item_uid, tags)?;
                let data = json!({ "item": updated });
                Ok((text_tool_result(serde_json::to_string_pretty(&data)?, Some(data), false), true))
            }
            other => anyhow::bail!("Unknown MCP tool: {other}"),
        }
    };

    exec().map_err(|e| (-32602, e.to_string()))
}

pub fn handle_jsonrpc_message(db: &mut Database, allow_write: bool, req: Value) -> McpDispatchResult {
    let Some(method) = req.get("method").and_then(|v| v.as_str()) else {
        if let Some(id) = req.get("id").cloned() {
            return McpDispatchResult {
                response: Some(err_resp(id, -32600, "Invalid JSON-RPC request: missing method")),
                mutated: false,
            };
        }
        return McpDispatchResult { response: None, mutated: false };
    };

    let id_opt = req.get("id").cloned();
    // Notifications have no `id`
    let Some(id) = id_opt else {
        return McpDispatchResult { response: None, mutated: false };
    };

    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or(MCP_PROTOCOL_VERSION);
            let proto = if client_ver == "2025-03-26" || client_ver == MCP_PROTOCOL_VERSION {
                client_ver
            } else {
                MCP_PROTOCOL_VERSION
            };
            McpDispatchResult {
                response: Some(ok_resp(
                    id,
                    json!({
                        "protocolVersion": proto,
                        "capabilities": {
                            "tools": { "listChanged": false },
                            "resources": { "subscribe": false, "listChanged": false }
                        },
                        "serverInfo": {
                            "name": "ticklite-mcp",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "instructions": if allow_write {
                            "TickLite Local MCP Server (Read+Write enabled). Prefer get_overview / query_view / search_items before editing tasks."
                        } else {
                            "TickLite Local MCP Server (Read-Only mode). Write tools are disabled."
                        }
                    }),
                )),
                mutated: false,
            }
        }
        "ping" => McpDispatchResult {
            response: Some(ok_resp(id, json!({}))),
            mutated: false,
        },
        "tools/list" => {
            let mut tools = read_tool_schemas();
            if allow_write {
                tools.extend(write_tool_schemas());
            }
            McpDispatchResult {
                response: Some(ok_resp(id, json!({ "tools": tools }))),
                mutated: false,
            }
        }
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match call_tool(db, allow_write, name, &args) {
                Ok((res, mutated)) => McpDispatchResult {
                    response: Some(ok_resp(id, res)),
                    mutated,
                },
                Err((code, msg)) => McpDispatchResult {
                    response: Some(err_resp(id, code, msg)),
                    mutated: false,
                },
            }
        }
        "resources/list" => McpDispatchResult {
            response: Some(ok_resp(
                id,
                json!({
                    "resources": [
                        { "uri": "ticklite://overview", "name": "TickLite Overview", "mimeType": "application/json" },
                        { "uri": "ticklite://view/today", "name": "Today Tasks", "mimeType": "text/markdown" },
                        { "uri": "ticklite://view/inbox", "name": "Inbox Tasks", "mimeType": "text/markdown" },
                        { "uri": "ticklite://lists", "name": "Lists & Sections", "mimeType": "application/json" },
                        { "uri": "ticklite://tags", "name": "Tags Tree", "mimeType": "application/json" },
                        { "uri": "ticklite://habits", "name": "Habits", "mimeType": "application/json" },
                        { "uri": "ticklite://focus", "name": "Focus Statistics", "mimeType": "application/json" }
                    ]
                }),
            )),
            mutated: false,
        },
        "resources/read" => {
            let uri = params.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            let read_res: Result<(String, String)> = (|| match uri {
                "ticklite://overview" => Ok((
                    "application/json".into(),
                    serde_json::to_string_pretty(&build_overview_json(db)?)?,
                )),
                "ticklite://view/today" => Ok((
                    "text/markdown".into(),
                    db.format_view_markdown(&SmartView::Today, "Сегодня", None)?,
                )),
                "ticklite://view/inbox" => Ok((
                    "text/markdown".into(),
                    db.format_view_markdown(&SmartView::Inbox, "Входящие", None)?,
                )),
                "ticklite://lists" => {
                    let sb = db.get_sidebar_counts(None)?;
                    let sections = db.list_sections(None)?;
                    Ok(("application/json".into(), serde_json::to_string_pretty(&json!({ "lists": sb.lists, "sections": sections }))?))
                }
                "ticklite://tags" => {
                    let sb = db.get_sidebar_counts(None)?;
                    Ok(("application/json".into(), serde_json::to_string_pretty(&json!({ "tags": sb.tags }))?))
                }
                "ticklite://habits" => {
                    let habits = db.list_habits()?;
                    Ok(("application/json".into(), serde_json::to_string_pretty(&json!({ "habits": habits }))?))
                }
                "ticklite://focus" => {
                    let cfg = db.load_focus_config()?;
                    let (tc, tm, dc, dm) = db.get_focus_totals()?;
                    Ok(("application/json".into(), serde_json::to_string_pretty(&json!({ "config": cfg, "totals": [tc, tm, dc, dm] }))?))
                }
                other => anyhow::bail!("Unknown resource URI: {other}"),
            })();
            match read_res {
                Ok((mime, text)) => McpDispatchResult {
                    response: Some(ok_resp(
                        id,
                        json!({
                            "contents": [{ "uri": uri, "mimeType": mime, "text": text }]
                        }),
                    )),
                    mutated: false,
                },
                Err(e) => McpDispatchResult {
                    response: Some(err_resp(id, -32602, e.to_string())),
                    mutated: false,
                },
            }
        }
        other => McpDispatchResult {
            response: Some(err_resp(id, -32601, format!("Method not found: {other}"))),
            mutated: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn mcp_read_only_lists_all_read_slices_and_blocks_writes() {
        let mut db = Database::open_in_memory("mcp-ro").unwrap();
        db.ensure_default_inbox().unwrap();
        db.create_tag("McpTag", Some("#BC13FE"), None).unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("item1".into()),
            kind: Some("task".into()),
            title: "MCP Test Task".into(),
            desc: None,
            content: Some("Body".into()),
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("high".into()),
            pinned: Some(false),
            tags: vec!["McpTag".into()],
            start_at: None,
            due_at: Some("2026-12-17T10:00:00Z".into()),
            all_day: Some(false),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();

        let init = handle_jsonrpc_message(&mut db, false, json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": MCP_PROTOCOL_VERSION }
        }));
        assert_eq!(init.response.as_ref().unwrap()["result"]["serverInfo"]["name"], "ticklite-mcp");

        let list = handle_jsonrpc_message(&mut db, false, json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}
        }));
        let tools = list.response.as_ref().unwrap()["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 12);
        assert!(tools.iter().any(|t| t["name"] == "get_jedi_today_anchor"));
        assert!(!tools.iter().any(|t| t["name"] == "create_item"));

        for (idx, (tname, args)) in [
            ("get_overview", json!({})),
            ("query_view", json!({ "view": "inbox" })),
            ("list_lists_and_sections", json!({})),
            ("list_tags", json!({})),
            ("list_filters", json!({})),
            ("get_item_detail", json!({ "uid": "item1" })),
            ("query_calendar", json!({ "start_iso": "2026-12-01", "end_iso": "2026-12-30" })),
            ("list_habits", json!({})),
            ("get_focus_stats", json!({})),
            ("search_items", json!({ "query": "MCP" })),
            ("list_window_groups", json!({})),
            ("get_jedi_today_anchor", json!({ "limit": 3 })),
        ]
        .into_iter()
        .enumerate()
        {
            let res = handle_jsonrpc_message(&mut db, false, json!({
                "jsonrpc": "2.0",
                "id": 10 + idx,
                "method": "tools/call",
                "params": { "name": tname, "arguments": args }
            }));
            let r = res.response.unwrap();
            assert!(r.get("error").is_none(), "tool {tname} returned error: {r}");
        }

        // Write call in Read-Only mode MUST be rejected with -32001
        let blocked = handle_jsonrpc_message(&mut db, false, json!({
            "jsonrpc": "2.0",
            "id": 99,
            "method": "tools/call",
            "params": { "name": "create_item", "arguments": { "title": "Should fail" } }
        }));
        assert_eq!(blocked.response.unwrap()["error"]["code"], -32001);
        assert!(!blocked.mutated);
    }

    #[test]
    fn mcp_write_mode_and_concurrent_wal_reads_work() {
        let tmp = std::env::temp_dir().join(format!("ticklite_mcp_wal_{}.db", Uuid::new_v4().simple()));
        let mut db_writer = Database::open(&tmp, "writer").unwrap();
        db_writer.ensure_default_inbox().unwrap();

        let list = handle_jsonrpc_message(&mut db_writer, true, json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}
        }));
        assert_eq!(list.response.unwrap()["result"]["tools"].as_array().unwrap().len(), 18);

        let created = handle_jsonrpc_message(&mut db_writer, true, json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "create_item",
                "arguments": { "title": "Создано через MCP", "priority": "high", "tags": ["mcp"] }
            }
        }));
        assert!(created.mutated);
        let new_uid = created.response.unwrap()["result"]["structuredContent"]["created"]["uid"]
            .as_str()
            .unwrap()
            .to_string();

        // Open a second concurrent WAL handle (simulating CLI mcp-stdio while app is open)
        let mut db_reader = Database::open(&tmp, "mcp-cli").unwrap();
        let ov = handle_jsonrpc_message(&mut db_reader, false, json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "get_item_detail", "arguments": { "uid": new_uid } }
        }));
        let det_title = ov.response.unwrap()["result"]["structuredContent"]["item"]["title"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(det_title, "Создано через MCP");
        assert!(db_writer.pending_ops(20).unwrap().iter().any(|(_, op)| op.entity_uid == new_uid));

        drop(db_reader);
        drop(db_writer);
        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_file(format!("{}-wal", tmp.display()));
        let _ = std::fs::remove_file(format!("{}-shm", tmp.display()));
    }

    #[test]
    fn bl165_update_item_preserves_start_at_time_block() {
        let mut db = Database::open_in_memory("bl165-mcp").unwrap();
        db.ensure_default_inbox().unwrap();
        db.upsert_item(UpsertItemInput {
            uid: Some("tb-1".into()),
            kind: Some("task".into()),
            title: "Time-blocked task".into(),
            desc: None,
            content: None,
            list_uid: "inbox".into(),
            section_uid: None,
            parent_uid: None,
            priority: Some("medium".into()),
            pinned: Some(false),
            tags: vec![],
            start_at: Some("2026-12-20T09:00:00Z".into()),
            due_at: Some("2026-12-20T11:00:00Z".into()),
            all_day: Some(false),
            timezone: Some("UTC".into()),
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();

        // 1) Updating only title preserves start_at..due_at
        let r1 = handle_jsonrpc_message(&mut db, true, json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "update_item", "arguments": { "uid": "tb-1", "title": "Renamed" } }
        }));
        assert!(r1.response.unwrap().get("error").is_none());
        let d1 = db.get_item_detail("tb-1").unwrap().unwrap();
        assert_eq!(d1.title, "Renamed");
        assert_eq!(d1.start_at.as_deref(), Some("2026-12-20T09:00:00Z"));
        assert_eq!(d1.due_at.as_deref(), Some("2026-12-20T11:00:00Z"));

        // 2) Moving due_at earlier on a 2h time block (09:00..11:00 -> due 08:00) shifts start_at to 06:00 preserving duration
        let r2 = handle_jsonrpc_message(&mut db, true, json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "update_item", "arguments": { "uid": "tb-1", "due_at": "2026-12-20T08:00:00Z" } }
        }));
        assert!(r2.response.unwrap().get("error").is_none());
        let d2 = db.get_item_detail("tb-1").unwrap().unwrap();
        assert_eq!(d2.start_at.as_deref(), Some("2026-12-20T06:00:00Z"));
        assert_eq!(d2.due_at.as_deref(), Some("2026-12-20T08:00:00Z"));

        // 3) Explicit start_at update works
        let r3 = handle_jsonrpc_message(&mut db, true, json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "update_item", "arguments": { "uid": "tb-1", "start_at": "2026-12-20T07:00:00Z" } }
        }));
        assert!(r3.response.unwrap().get("error").is_none());
        let d3 = db.get_item_detail("tb-1").unwrap().unwrap();
        assert_eq!(d3.start_at.as_deref(), Some("2026-12-20T07:00:00Z"));

        // 4) Explicit due_at: null clears start_at as well
        let r4 = handle_jsonrpc_message(&mut db, true, json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "update_item", "arguments": { "uid": "tb-1", "due_at": null } }
        }));
        assert!(r4.response.unwrap().get("error").is_none());
        let d4 = db.get_item_detail("tb-1").unwrap().unwrap();
        assert!(d4.due_at.is_none());
        assert!(d4.start_at.is_none());
    }
}
