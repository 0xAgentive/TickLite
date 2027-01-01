use chrono::{Local, Utc};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use ticklite_core::{
    ai::{
        apply_changeset, build_agent_prompt_with_jedi, build_changeset_json_schema, build_context_payload,
        dismiss_agent_run, estimate_tokens, list_agent_runs, preview_changeset,
        record_failed_agent_run, record_proposed_agent_run, rollback_agent_run,
    },
    db::{HabitMonthDetailDto, HabitViewDto, SaveIntegrationInput, SyncConfigDto, UpsertItemInput},
    jedi::{
        apply_jedi_migration_hint, compute_jedi_metrics, detect_jedi_migration_hint,
        get_jedi_library, get_jedi_today_anchor, install_jedi_templates,
        is_pending_summary_valid, JediAuxTimerState,
    },
    models::{NoteFolderDto, NoteFolderPreviewDto, NoteImportSummaryDto},
    integrations::{
        fetch_gmail_mail_days, refresh_oauth_token, start_oauth_pkce_loopback, sync_gmail_tasks,
        sync_google_calendar_oauth, sync_google_two_way, sync_ics_calendar,
        sync_outlook_calendar_oauth, TwoWaySyncItemPayload,
    },
    smart_date::{parse_quick_add, ParsedQuickAdd},
    stats::{compute_statistics_bundle, render_statistics_markdown},
    sync_client::{
        cancel_remote_ai_job, create_remote_ai_job, delete_blob_remote,
        download_blob_bytes, fetch_blob_quota, fetch_snapshot_bytes, get_account_me,
        get_ai_worker_status, get_remote_ai_job, list_cloud_shares_remote, login_account,
        logout_account, push_snapshot_bytes, push_stats_report_to_server,
        revoke_cloud_share_remote, run_sync_cycle, upload_blob_bytes, AccountLoginResponse,
        AccountMeResponse, AiWorkerStatusResp, CreateRemoteAiJobReq, StatsReportRecord,
        SyncRunReport,
    },
    telegram::{
        detect_local_bridge_telegram_creds, render_telegram_message, send_telegram_message,
        TelegramEventContext,
    },
    AdvancedSearchQuery, AiApplyResultDto, AiChangeSetDto, AiModelsDiscoveryDto,
    AiProposalResponseDto, AiRunRecordDto, AppPrefsDto, AppUpdateInfoDto, BulkItemActionDto,
    CloudShareDto, CustomFilterDto, Database, DatePresetDto, DemoModeStatusDto, DesktopWindowInfoDto,
    ExternalCalendarEventDto, FocusConfig, FocusImportSummaryDto,
    FocusLogEntryDto, FocusSnapshot, FocusStateMachine, FocusTransition, FullBackupSummaryDto,
    GmailMailDaysDto, HabitJournalEntryDto,
    HabitSaveInputDto, ImportSummary, IntegrationConnectionDto, ItemActivityDto, ItemDetailDto,
    ItemSummaryDto, JediDailyReflectionDto, JediLibraryDto, JediMetricsDto,
    JediMigrationApplyResultDto, JediMigrationHintDto, JediTimerSnapshotDto, JediTodayAnchorDto,
    ListDto, ListSaveInputDto, McpStatusDto, ObsidianSyncReportDto, PendingPomodoroSummaryDto,
    PlatformCapabilitiesDto, RuntimePathsDto, SearchHistoryEntryDto, SearchResponseDto,
    SettingsBundleDto, SettingsImportReportDto, SidebarCountsDto, SmartRecogPrefsDto, SmartView,
    StatisticsBundleDto, StatsReportDto, SyncSnapshotStats, SystemMediaSnapshotDto, TagDto,
    TaskTemplateDto, TelegramPrefsDto, TelegramSendResultDto, ViewPrefsDto, VpsBlobQuotaDto,
    WindowGroupDto, WindowGroupStatusDto, WindowPinResultDto,
};

mod ai_runner;
mod attachments;
mod diag;
#[cfg(desktop)]
mod desktop;
#[cfg(desktop)]
mod mcp_http;
mod media_control;
mod runtime_engine;
mod updater;

pub struct SharedState {
    pub db: Arc<Mutex<Database>>,
    pub focus: Arc<Mutex<FocusStateMachine>>,
    pub jedi_timer: Arc<Mutex<JediAuxTimerState>>,
    pub pending_summary: Arc<Mutex<Option<PendingPomodoroSummaryDto>>>,
    pub data_dir: PathBuf,
    pub personal_db_path: PathBuf,
    pub demo_mode: Arc<AtomicBool>,
    #[cfg(desktop)]
    pub mcp: mcp_http::McpHttpRuntime,
}

fn emit_items_changed(app: &AppHandle, uid: &str) {
    let _ = app.emit("items:changed", uid);
}

fn read_path_or_uri_bytes(app: &AppHandle, raw: &str) -> Result<Vec<u8>, String> {
    if raw.starts_with("content://") || raw.starts_with("file://") {
        use std::io::Read;
        use tauri_plugin_fs::FsExt;
        let url = tauri::Url::parse(raw).map_err(|e| format!("Invalid URI: {e}"))?;
        let mut opts = tauri_plugin_fs::OpenOptions::new();
        opts.read(true);
        let mut f = app
            .fs()
            .open(tauri_plugin_fs::FilePath::Url(url), opts)
            .map_err(|e| format!("Не удалось открыть URI: {e}"))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)
            .map_err(|e| format!("Не удалось прочитать URI: {e}"))?;
        return Ok(buf);
    }
    std::fs::read(raw).map_err(|e| format!("Не удалось прочитать файл: {e}"))
}

fn write_path_or_uri_bytes(app: &AppHandle, raw: &str, bytes: &[u8]) -> Result<(), String> {
    if raw.starts_with("content://") || raw.starts_with("file://") {
        use std::io::Write;
        use tauri_plugin_fs::FsExt;
        let url = tauri::Url::parse(raw).map_err(|e| format!("Invalid URI: {e}"))?;
        let mut opts = tauri_plugin_fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        let mut f = app
            .fs()
            .open(tauri_plugin_fs::FilePath::Url(url), opts)
            .map_err(|e| format!("Не удалось открыть URI для записи: {e}"))?;
        f.write_all(bytes)
            .map_err(|e| format!("Не удалось записать URI: {e}"))?;
        return Ok(());
    }
    std::fs::write(raw, bytes).map_err(|e| format!("Не удалось записать файл: {e}"))
}

fn trigger_obsidian_item_push_if_enabled(state: &SharedState, uid: String) {
    #[cfg(desktop)]
    {
        let job = state.db.lock().ok().and_then(|db| {
            let prefs = db.get_app_prefs().ok()?;
            if !prefs.obsidian.auto_sync_enabled || prefs.obsidian.vault_dir.trim().is_empty() {
                return None;
            }
            Some((
                prefs.obsidian,
                db.db_path().to_path_buf(),
                db.device_id().to_string(),
                state.data_dir.clone(),
            ))
        });
        if let Some((obs_prefs, db_path, dev_id, data_dir)) = job {
            tauri::async_runtime::spawn(async move {
                let Some(_guard) = desktop::try_acquire_obsidian_sync_guard() else {
                    return;
                };
                let _ = tokio::task::spawn_blocking(move || {
                    if let Ok(db) = Database::open(&db_path, &dev_id) {
                        if let Err(e) =
                            db.export_item_to_obsidian(&uid, &obs_prefs.vault_dir, &data_dir, &obs_prefs)
                        {
                            diag::log_err("obsidian.item_push", &e);
                        }
                    }
                })
                .await;
            });
        }
    }
    #[cfg(not(desktop))]
    let _ = (state, uid);
}

fn resolve_data_dir(app: &tauri::AppHandle) -> PathBuf {
    if let Ok(custom) = std::env::var("TICKLITE_DATA_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom);
        }
    }
    app.path()
        .app_local_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
}

pub(crate) fn local_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| {
            if cfg!(target_os = "android") {
                "Android".into()
            } else {
                "Desktop".into()
            }
        })
}

pub fn toggle_focus_internal(state: &SharedState) -> FocusSnapshot {
    let (transitions, tc, tm, dc, dm, snap) = {
        let mut focus = state.focus.lock().unwrap_or_else(|e| e.into_inner());
        let transitions = focus.toggle_pause();
        let mut db = state.db.lock().unwrap_or_else(|e| e.into_inner());
        let now_ms = Utc::now().timestamp_millis();
        let _ = db.save_focus_runtime_state(&focus.export_runtime_state(Utc::now().timestamp()));
        if focus.config.sync_across_devices {
            let dev_id = db.device_id().to_string();
            let rt_payload = focus.export_runtime_sync_payload(
                now_ms,
                &dev_id,
                &local_device_name(),
                "toggle_pause",
            );
            let _ = db.emit_focus_runtime_sync_op(&rt_payload);
        }
        let (tc, tm, dc, dm) = db.get_focus_totals().unwrap_or((0, 0, 0, 0));
        let snap = focus.snapshot(tc, tm, dc, dm);
        (transitions, tc, tm, dc, dm, snap)
    };
    let _ = (tc, tm, dm);
    runtime_engine::dispatch_telegram_transitions(Arc::clone(&state.db), transitions, dc);
    snap
}

#[tauri::command]
async fn get_sidebar_counts(state: State<'_, SharedState>) -> Result<SidebarCountsDto, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard
            .get_sidebar_counts(None)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn query_smart_view(
    state: State<'_, SharedState>,
    view: SmartView,
    limit: i64,
    offset: i64,
    include_completed: Option<bool>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
) -> Result<Vec<ItemSummaryDto>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard
            .query_smart_view_ext(
                &view,
                limit,
                offset,
                None,
                include_completed.unwrap_or(false),
                sort_by.as_deref(),
                sort_dir.as_deref(),
            )
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_item_detail(state: State<'_, SharedState>, uid: String) -> Result<Option<ItemDetailDto>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard.get_item_detail(&uid).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn preview_quick_add(text: String) -> ParsedQuickAdd {
    parse_quick_add(&text, Utc::now(), Some("Europe/Moscow"))
}

fn apply_smart_recog_title(raw: &str, parsed: &ParsedQuickAdd, recog: &SmartRecogPrefsDto, is_en: bool) -> String {
    let empty_fallback = if is_en { "Untitled" } else { "Без названия" };
    if recog.parse_date && recog.strip_date_text && recog.strip_tag_text {
        let trimmed = parsed.clean_title.trim();
        return if trimmed.is_empty() {
            empty_fallback.to_string()
        } else {
            trimmed.to_string()
        };
    }
    let tokens: Vec<&str> = raw.split_whitespace().collect();
    let date_words: Vec<String> = parsed
        .matched_text
        .as_deref()
        .unwrap_or("")
        .split_whitespace()
        .map(|s| s.to_lowercase())
        .collect();
    let mut out = Vec::with_capacity(tokens.len());
    for tok in tokens {
        // Strip recognized #tag tokens (never URL fragments like https://...#anchor and never bare "#").
        if recog.strip_tag_text {
            let is_url = tok.contains("://") || tok.starts_with("www.");
            if !is_url {
                if let Some(after) = tok.strip_prefix('#') {
                    if !after.is_empty() && after.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                }
                if let Some(after) = tok.strip_prefix('~') {
                    if !after.is_empty() {
                        continue;
                    }
                }
                if tok.starts_with('!') && tok.len() > 1 {
                    continue;
                }
            }
        }
        if recog.strip_date_text && recog.parse_date && date_words.contains(&tok.to_lowercase()) {
            continue;
        }
        out.push(tok);
    }
    let joined = out.join(" ").trim().to_string();
    if joined.is_empty() {
        empty_fallback.to_string()
    } else {
        joined
    }
}

#[tauri::command]
fn quick_add_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    text: String,
    list_uid: Option<String>,
    section_uid: Option<String>,
    kind: Option<String>,
    due_at: Option<String>,
    all_day: Option<bool>,
    fallback_due_at: Option<String>,
    fallback_all_day: Option<bool>,
    priority: Option<String>,
    tags: Option<Vec<String>>,
    repeat_rrule: Option<String>,
    reminders: Option<Vec<String>>,
) -> Result<ItemDetailDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let prefs = db.get_app_prefs().unwrap_or_default();
    let recog = prefs.smart_recognition.clone();
    let parsed = parse_quick_add(&text, Utc::now(), Some("Europe/Moscow"));

    let target_list = match list_uid {
        Some(l) if !l.is_empty() => l,
        _ => prefs
            .defaults
            .default_list_uid
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| db.default_inbox_uid().unwrap_or_else(|_| "inbox".into())),
    };

    let mut merged_tags = if recog.parse_tags {
        parsed.tags.clone()
    } else {
        Vec::new()
    };
    if let Some(extra) = tags {
        for tg in extra {
            if !merged_tags.iter().any(|x| x.eq_ignore_ascii_case(&tg)) {
                merged_tags.push(tg);
            }
        }
    }
    if let Some(def_tag) = prefs.defaults.default_tag.as_deref().filter(|s| !s.trim().is_empty()) {
        if !merged_tags.iter().any(|x| x.eq_ignore_ascii_case(def_tag)) {
            merged_tags.push(def_tag.to_string());
        }
    }

    let final_prio = match priority {
        Some(p) if !p.is_empty() && p != "none" => p,
        _ if parsed.priority != "none" => parsed.priority.clone(),
        _ => prefs.defaults.priority.clone(),
    };

    let (raw_start, final_all_day) = if due_at.is_some() {
        (due_at, all_day.unwrap_or(false))
    } else if recog.parse_date && parsed.due_at.is_some() {
        (parsed.due_at.clone(), parsed.all_day)
    } else if let Some(fb_due) = fallback_due_at.filter(|s| !s.trim().is_empty()) {
        (Some(fb_due), fallback_all_day.unwrap_or(true))
    } else if prefs.defaults.default_date == "today" {
        let p = parse_quick_add("сегодня", Utc::now(), Some("Europe/Moscow"));
        (p.due_at, true)
    } else if prefs.defaults.default_date == "tomorrow" {
        let p = parse_quick_add("завтра", Utc::now(), Some("Europe/Moscow"));
        (p.due_at, true)
    } else {
        (None, false)
    };

    let final_due = if let Some(ref st) = raw_start {
        if !final_all_day && prefs.defaults.duration_min > 0 {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(st) {
                Some((dt + chrono::Duration::minutes(i64::from(prefs.defaults.duration_min))).to_rfc3339())
            } else {
                Some(st.clone())
            }
        } else {
            Some(st.clone())
        }
    } else {
        None
    };

    let final_repeat = repeat_rrule.or_else(|| {
        if recog.parse_date {
            parsed.repeat_rrule.clone()
        } else {
            None
        }
    });
    let final_title = apply_smart_recog_title(&text, &parsed, &recog, prefs.language == "en");
    let explicit_rems: Option<Vec<String>> = reminders.map(|list| {
        let mut out: Vec<String> = Vec::new();
        for s in list {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                continue;
            }
            let canon = if trimmed.len() >= 8 && trimmed[..8].eq_ignore_ascii_case("TRIGGER:") {
                format!("TRIGGER:{}", trimmed[8..].trim())
            } else {
                format!("TRIGGER:{trimmed}")
            };
            if !out.iter().any(|x| x.eq_ignore_ascii_case(&canon)) {
                out.push(canon);
            }
        }
        out
    });
    let final_reminders = if let Some(list) = explicit_rems {
        list
    } else if raw_start.is_some() {
        let trig = if final_all_day {
            match prefs.defaults.all_day_reminder.as_str() {
                "morning_9" => Some("TRIGGER:PT9H".to_string()),
                _ => None,
            }
        } else {
            match prefs.defaults.timed_reminder.as_str() {
                "none" => None,
                "min_10" => Some("TRIGGER:-PT10M".to_string()),
                "min_30" => Some("TRIGGER:-PT30M".to_string()),
                _ => Some("TRIGGER:PT0S".to_string()),
            }
        };
        trig.map(|t| vec![t]).unwrap_or_default()
    } else {
        vec![]
    };

    let res = db
        .upsert_item(UpsertItemInput {
            uid: None,
            kind,
            title: final_title,
            desc: None,
            content: None,
            list_uid: target_list,
            section_uid: section_uid.filter(|s| !s.trim().is_empty()),
            parent_uid: None,
            priority: Some(final_prio),
            pinned: Some(false),
            tags: merged_tags,
            start_at: raw_start,
            due_at: final_due,
            all_day: Some(final_all_day),
            timezone: Some("Europe/Moscow".into()),
            repeat_rrule: final_repeat,
            reminders: Some(final_reminders),
        })
        .map_err(|e| {
            diag::log_err("cmd.quick_add_item", &e);
            e.to_string()
        })?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, res.uid.clone());
    emit_items_changed(&app, &res.uid);
    Ok(res)
}

#[tauri::command]
fn upsert_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    input: UpsertItemInput,
) -> Result<ItemDetailDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = diag::log_cmd_result("upsert_item", db.upsert_item(input))?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, res.uid.clone());
    emit_items_changed(&app, &res.uid);
    Ok(res)
}

#[tauri::command]
fn toggle_complete(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = diag::log_cmd_result("toggle_complete", db.toggle_complete(&uid))?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn toggle_complete_with_cascade(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
) -> Result<(Option<ItemDetailDto>, Vec<String>), String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = diag::log_cmd_result(
        "toggle_complete_with_cascade",
        db.toggle_complete_with_cascade(&uid),
    )?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn reopen_items_batch(
    app: AppHandle,
    state: State<'_, SharedState>,
    uids: Vec<String>,
) -> Result<usize, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let count = diag::log_cmd_result("reopen_items_batch", db.reopen_items_batch(&uids))?;
    drop(db);
    if count > 0 {
        emit_items_changed(&app, "undo_reopen");
    }
    Ok(count)
}

#[tauri::command]
fn move_to_trash(app: AppHandle, state: State<'_, SharedState>, uid: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db.move_to_trash(&uid).map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(ok)
}

#[tauri::command]
fn set_item_status(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    status: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.set_item_status(&uid, &status).map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn set_item_due(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    due_at: Option<String>,
    all_day: Option<bool>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = diag::log_cmd_result(
        "set_item_due",
        db.set_item_due(&uid, due_at.as_deref(), all_day),
    )?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn toggle_item_pin(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.toggle_item_pin(&uid).map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn move_item_to_list(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    list_uid: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.move_item_to_list(&uid, &list_uid).map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn reorder_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    sort_order: i64,
    list_uid: Option<String>,
    parent_uid: Option<String>,
    update_parent: Option<bool>,
) -> Result<bool, String> {
    let p_opt = if update_parent.unwrap_or(false) {
        Some(parent_uid.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    } else {
        None
    };
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db
        .reorder_item(&uid, sort_order, list_uid.as_deref(), p_opt)
        .map_err(|e| e.to_string())?;
    drop(db);
    if ok {
        trigger_obsidian_item_push_if_enabled(&state, uid.clone());
        emit_items_changed(&app, &uid);
    }
    Ok(ok)
}

#[tauri::command]
fn set_item_tags(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    tags: Vec<String>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.set_item_tags(&uid, tags).map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn convert_item_kind(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    kind: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.convert_item_kind(&uid, &kind).map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn list_subtasks_tree(state: State<'_, SharedState>, parent_uids: Vec<String>) -> Result<Vec<ItemSummaryDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_subtasks_tree(&parent_uids).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_subtask(
    app: AppHandle,
    state: State<'_, SharedState>,
    parent_uid: String,
    title: String,
) -> Result<ItemDetailDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.create_subtask(&parent_uid, &title).map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, res.uid.clone());
    trigger_obsidian_item_push_if_enabled(&state, parent_uid.clone());
    emit_items_changed(&app, &parent_uid);
    Ok(res)
}

#[tauri::command]
fn link_parent_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    parent_uid: Option<String>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .link_parent_item(&uid, parent_uid.as_deref())
        .map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, uid.clone());
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn duplicate_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.duplicate_item(&uid).map_err(|e| e.to_string())?;
    if let Some(ref cloned) = res {
        let new_uid = cloned.uid.clone();
        drop(db);
        trigger_obsidian_item_push_if_enabled(&state, new_uid);
    }
    emit_items_changed(&app, &uid);
    Ok(res)
}

async fn attach_prepared_bytes_helper(
    app: &AppHandle,
    state: &State<'_, SharedState>,
    item_uid: &str,
    file_name: &str,
    raw_bytes: &[u8],
) -> Result<Option<ItemDetailDto>, String> {
    let (prepared_name, final_bytes, _) = attachments::prepare_attachment_bytes(file_name, raw_bytes)?;
    let data_dir = state.data_dir.clone();
    let uid_cl = item_uid.to_string();
    let db_arc = Arc::clone(&state.db);
    let (res, endpoint, token, upload_info) = tokio::task::spawn_blocking(move || -> Result<_, String> {
        let mut db = db_arc.lock().map_err(|e| e.to_string())?;
        let res = db
            .attach_bytes_to_item(&uid_cl, &prepared_name, &final_bytes, &data_dir)
            .map_err(|e| {
                diag::log_err("cmd.attach_bytes_to_item", &e);
                e.to_string()
            })?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        let upload_info = res
            .as_ref()
            .and_then(|d| d.attachments.last())
            .and_then(|a| a.sha256.clone().zip(a.vault_rel_path.clone()));
        Ok((res, endpoint, token, upload_info))
    })
    .await
    .map_err(|e| e.to_string())??;

    if !endpoint.is_empty() {
        if let Some((sha, rel_path)) = upload_info {
            let full = state.data_dir.join(rel_path);
            if let Ok(bytes) = std::fs::read(&full) {
                if let Err(e) = upload_blob_bytes(&endpoint, &token, &sha, bytes).await {
                    diag::log_err("sync.upload_blob", &e);
                    if e.to_string().contains("500 МБ") {
                        emit_items_changed(app, item_uid);
                        return Err(e.to_string());
                    }
                }
            }
        }
    }
    trigger_obsidian_item_push_if_enabled(state, item_uid.to_string());
    emit_items_changed(app, item_uid);
    Ok(res)
}

#[tauri::command]
async fn attach_file_to_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    source_path: String,
) -> Result<Option<ItemDetailDto>, String> {
    let fname = source_path
        .rsplit(['/', '\\'])
        .next()
        .and_then(|s| s.split('?').next())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("attachment.bin")
        .to_string();
    let app_cl = app.clone();
    let src_cl = source_path.clone();
    let raw_bytes = tokio::task::spawn_blocking(move || read_path_or_uri_bytes(&app_cl, &src_cl))
        .await
        .map_err(|e| e.to_string())??;
    attach_prepared_bytes_helper(&app, &state, &item_uid, &fname, &raw_bytes).await
}

#[tauri::command]
async fn attach_clipboard_image(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    file_name: Option<String>,
    base64_data: String,
) -> Result<Option<ItemDetailDto>, String> {
    let raw_bytes = attachments::decode_base64_payload(&base64_data)?;
    let fname = file_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("screenshot_{}.png", Local::now().format("%Y%m%d_%H%M%S")));
    attach_prepared_bytes_helper(&app, &state, &item_uid, &fname, &raw_bytes).await
}

#[cfg(target_os = "windows")]
fn read_os_clipboard_files_or_image() -> Result<Vec<(String, Vec<u8>)>, String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

    const CF_HDROP: u32 = 15;
    const CF_DIB: u32 = 8;

    struct ClipGuard;
    impl Drop for ClipGuard {
        fn drop(&mut self) {
            unsafe {
                CloseClipboard();
            }
        }
    }

    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Ok(Vec::new());
        }
        let _guard = ClipGuard;

        // 1) Explorer copied files (CF_HDROP)
        if IsClipboardFormatAvailable(CF_HDROP) != 0 {
            let h = GetClipboardData(CF_HDROP);
            if !h.is_null() {
                let hdrop = h as HDROP;
                let count = DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0).min(10);
                let mut out = Vec::new();
                for idx in 0..count {
                    let len = DragQueryFileW(hdrop, idx, std::ptr::null_mut(), 0);
                    if len == 0 {
                        continue;
                    }
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let written = DragQueryFileW(hdrop, idx, buf.as_mut_ptr(), len + 1);
                    if written == 0 {
                        continue;
                    }
                    let path_str = String::from_utf16_lossy(&buf[..written as usize]);
                    let p = PathBuf::from(&path_str);
                    if p.is_file() {
                        let meta = std::fs::metadata(&p).map_err(|e| e.to_string())?;
                        if meta.len() > attachments::MAX_RAW_FILE_BYTES as u64 {
                            return Err(format!(
                                "Файл «{}» превышает лимит 10 МБ ({:.1} МБ)",
                                p.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
                                meta.len() as f64 / (1024.0 * 1024.0)
                            ));
                        }
                        let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
                        let fname = p
                            .file_name()
                            .and_then(|s| s.to_str())
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or("attachment.bin")
                            .to_string();
                        out.push((fname, bytes));
                    }
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
        }

        // 2) Registered "PNG" clipboard format (preserves lossless screenshot/alpha from Snipping Tool / browsers)
        let png_name: Vec<u16> = "PNG\0".encode_utf16().collect();
        let cf_png = RegisterClipboardFormatW(png_name.as_ptr());
        if cf_png != 0 && IsClipboardFormatAvailable(cf_png) != 0 {
            let h = GetClipboardData(cf_png);
            if !h.is_null() {
                let sz = GlobalSize(h);
                if sz > 0 && sz <= attachments::MAX_RAW_FILE_BYTES {
                    let ptr = GlobalLock(h) as *const u8;
                    if !ptr.is_null() {
                        let slice = std::slice::from_raw_parts(ptr, sz);
                        let data = slice.to_vec();
                        let _ = GlobalUnlock(h);
                        let fname = format!("screenshot_{}.png", Local::now().format("%Y%m%d_%H%M%S"));
                        return Ok(vec![(fname, data)]);
                    }
                }
            }
        }

        // 3) CF_DIB fallback -> prepend 14-byte BITMAPFILEHEADER so `image` decodes BMP cleanly
        if IsClipboardFormatAvailable(CF_DIB) != 0 {
            let h = GetClipboardData(CF_DIB);
            if !h.is_null() {
                let sz = GlobalSize(h);
                if sz >= 40 && sz <= attachments::MAX_RAW_FILE_BYTES {
                    let ptr = GlobalLock(h) as *const u8;
                    if !ptr.is_null() {
                        let dib = std::slice::from_raw_parts(ptr, sz);
                        let bi_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]);
                        let bpp = u16::from_le_bytes([dib[14], dib[15]]);
                        let clr_used = u32::from_le_bytes([dib[32], dib[33], dib[34], dib[35]]);
                        let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);
                        let palette_entries = if clr_used > 0 {
                            clr_used
                        } else if bpp <= 8 {
                            1u32 << bpp
                        } else if compression == 3 && bi_size == 40 {
                            3
                        } else {
                            0
                        };
                        let bf_off = 14u32.saturating_add(bi_size).saturating_add(palette_entries * 4);
                        let total = 14usize.saturating_add(sz);
                        let mut bmp = Vec::with_capacity(total);
                        bmp.extend_from_slice(b"BM");
                        bmp.extend_from_slice(&(total as u32).to_le_bytes());
                        bmp.extend_from_slice(&0u32.to_le_bytes());
                        bmp.extend_from_slice(&bf_off.to_le_bytes());
                        bmp.extend_from_slice(dib);
                        let _ = GlobalUnlock(h);
                        let fname = format!("screenshot_{}.bmp", Local::now().format("%Y%m%d_%H%M%S"));
                        return Ok(vec![(fname, bmp)]);
                    }
                }
            }
        }

        Ok(Vec::new())
    }
}

#[tauri::command]
async fn attach_clipboard_from_os(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
) -> Result<Option<ItemDetailDto>, String> {
    #[cfg(target_os = "windows")]
    {
        let entries = tokio::task::spawn_blocking(read_os_clipboard_files_or_image)
            .await
            .map_err(|e| e.to_string())??;
        if entries.is_empty() {
            return Ok(None);
        }
        let mut last: Option<ItemDetailDto> = None;
        for (fname, bytes) in entries {
            if let Some(det) = attach_prepared_bytes_helper(&app, &state, &item_uid, &fname, &bytes).await? {
                last = Some(det);
            }
        }
        Ok(last)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, state, item_uid);
        Ok(None)
    }
}

#[tauri::command]
async fn delete_attachment(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    att_id: String,
) -> Result<Option<ItemDetailDto>, String> {
    let (orphan_sha, det_opt, endpoint, token) = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let pair = db
            .delete_attachment(&item_uid, &att_id, &state.data_dir)
            .map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        match pair {
            Some((sha, det)) => (sha, det, endpoint, token),
            None => return Ok(None),
        }
    };
    if let (Some(sha), false) = (orphan_sha, endpoint.is_empty()) {
        if let Err(e) = delete_blob_remote(&endpoint, &token, &sha).await {
            diag::log_err("sync.delete_blob_remote", &e);
        }
    }
    trigger_obsidian_item_push_if_enabled(&state, item_uid.clone());
    emit_items_changed(&app, &item_uid);
    Ok(det_opt)
}

#[tauri::command]
async fn get_attachment_preview(
    state: State<'_, SharedState>,
    item_uid: String,
    att_id: String,
) -> Result<Option<String>, String> {
    let (att, data_dir, endpoint, token) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let att = db
            .get_attachment_file_info(&item_uid, &att_id)
            .map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (att, state.data_dir.clone(), endpoint, token)
    };
    let Some(att) = att else { return Ok(None) };
    let fname = att.file_name.as_deref().unwrap_or("image.jpg").to_string();
    let local_path = att.vault_rel_path.as_ref().map(|rel| data_dir.join(rel));
    if let Some(ref lp) = local_path {
        if lp.is_file() {
            let lp_cl = lp.clone();
            let fname_cl = fname.clone();
            if let Ok(Ok(Some(url))) = tokio::task::spawn_blocking(move || {
                attachments::read_image_data_url_if_supported(&lp_cl, &fname_cl)
            })
            .await
            {
                return Ok(Some(url));
            }
        }
    }
    if !endpoint.is_empty() {
        if let Some(ref sha) = att.sha256 {
            if let Ok(bytes) = download_blob_bytes(&endpoint, &token, sha).await {
                let att_dir = data_dir.join("attachments");
                let _ = std::fs::create_dir_all(&att_dir);
                let prefix: String = sha.chars().take(12).collect();
                let rel_path = format!("attachments/{prefix}_{fname}");
                let full_path = data_dir.join(&rel_path);
                let _ = std::fs::write(&full_path, &bytes);
                if let Ok(db) = state.db.lock() {
                    let _ = db.mark_attachment_available(&item_uid, &att_id, &rel_path);
                }
                if attachments::is_image_candidate(&fname, &bytes) && bytes.len() <= 4 * 1024 * 1024 {
                    let mime = attachments::guess_mime_from_ext(&fname);
                    let eff_mime = if mime == "application/octet-stream" {
                        if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
                            "image/png"
                        } else if bytes.len() >= 3 && &bytes[0..3] == b"\xFF\xD8\xFF" {
                            "image/jpeg"
                        } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
                            "image/webp"
                        } else {
                            mime
                        }
                    } else {
                        mime
                    };
                    return Ok(Some(attachments::encode_base64_data_url(eff_mime, &bytes)));
                }
            }
        }
    }
    Ok(None)
}

fn validate_safe_rel_path(rel: &str) -> Result<PathBuf, String> {
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return Err("Путь вложения пуст".into());
    }
    let p = std::path::Path::new(trimmed);
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            std::path::Component::Normal(seg) => clean.push(seg),
            _ => return Err("Недопустимый относительный путь вложения".into()),
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("Путь вложения пуст".into());
    }
    Ok(clean)
}

async fn resolve_attachment_local_path(
    state: &State<'_, SharedState>,
    item_uid: &str,
    att_id: &str,
) -> Result<(ticklite_core::AttachmentRef, PathBuf), String> {
    let (att, data_dir, vault_root, endpoint, token) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let att = db
            .get_attachment_file_info(item_uid, att_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Вложение не найдено".to_string())?;
        let vault_root = db.get_setting("vault_attachments_root").ok().flatten();
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (att, state.data_dir.clone(), vault_root, endpoint, token)
    };

    let mut candidate: Option<PathBuf> = None;
    if let Some(ref rel) = att.vault_rel_path {
        let safe_rel = validate_safe_rel_path(rel)?;
        let p1 = data_dir.join(&safe_rel);
        if p1.exists() {
            candidate = Some(p1);
        } else if let Some(ref vr) = vault_root {
            let p2 = PathBuf::from(vr).join(&safe_rel);
            if p2.exists() {
                candidate = Some(p2);
            }
        }
    }
    if candidate.is_none() {
        if let (Some(ref vr), Some(ref fname)) = (&vault_root, &att.file_name) {
            if let Ok(safe_name) = validate_safe_rel_path(fname) {
                let p = PathBuf::from(vr).join(&safe_name);
                if p.exists() {
                    candidate = Some(p);
                }
            }
        }
    }

    if candidate.is_none() && !endpoint.is_empty() {
        if let Some(ref sha) = att.sha256 {
            let bytes = download_blob_bytes(&endpoint, &token, sha)
                .await
                .map_err(|e| {
                    diag::log_err("sync.download_blob", &e);
                    format!("Не удалось скачать вложение с VPS: {e}")
                })?;
            let att_dir = data_dir.join("attachments");
            std::fs::create_dir_all(&att_dir).map_err(|e| e.to_string())?;
            let fname = att.file_name.as_deref().unwrap_or("attachment.bin");
            let prefix: String = sha.chars().take(12).collect();
            let rel_path = format!("attachments/{prefix}_{fname}");
            let full_path = data_dir.join(&rel_path);
            std::fs::write(&full_path, &bytes).map_err(|e| e.to_string())?;
            if let Ok(db) = state.db.lock() {
                let _ = db.mark_attachment_available(item_uid, att_id, &rel_path);
            }
            candidate = Some(full_path);
        }
    }

    let final_path = candidate.ok_or_else(|| "Файл вложения недоступен локально и на сервере".to_string())?;
    Ok((att, final_path))
}

#[cfg(target_os = "windows")]
fn normalize_windows_shell_path(path: &std::path::Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut s = resolved.to_string_lossy().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    s.replace('/', "\\")
}

#[cfg(target_os = "windows")]
fn open_file_shell_windows(path: &std::path::Path) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let norm = normalize_windows_shell_path(path);
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = norm.encode_utf16().chain(std::iter::once(0)).collect();
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (rc as isize) <= 32 {
        return Err(format!("ShellExecuteW failed (code {}) for {norm}", rc as isize));
    }
    Ok(())
}

#[tauri::command]
async fn open_attachment(
    state: State<'_, SharedState>,
    item_uid: String,
    att_id: String,
) -> Result<String, String> {
    let (_att, final_path) = resolve_attachment_local_path(&state, &item_uid, &att_id).await?;
    #[cfg(target_os = "windows")]
    {
        open_file_shell_windows(&final_path)?;
    }
    #[cfg(all(desktop, not(target_os = "windows")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(&final_path).spawn();
    }
    Ok(final_path.display().to_string())
}

#[tauri::command]
async fn read_attachment_data_url(
    state: State<'_, SharedState>,
    item_uid: String,
    att_id: String,
) -> Result<Option<String>, String> {
    let (att, final_path) = resolve_attachment_local_path(&state, &item_uid, &att_id).await?;
    let fname = att.file_name.as_deref().unwrap_or("attachment.bin").to_string();
    tokio::task::spawn_blocking(move || {
        if !final_path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&final_path).map_err(|e| e.to_string())?;
        if bytes.len() > 12 * 1024 * 1024 {
            return Err("Файл слишком большой для встроенного предпросмотра (>12 МБ)".into());
        }
        let mime = attachments::guess_mime_from_ext(&fname);
        Ok(Some(attachments::encode_base64_data_url(mime, &bytes)))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_attachment_copy(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    att_id: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let (att, final_path) = resolve_attachment_local_path(&state, &item_uid, &att_id).await?;
    let fname = att
        .file_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("attachment.bin")
        .to_string();
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(&final_path).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())??;
    let app_dlg = app.clone();
    let fname_dlg = fname.clone();
    let picked = tokio::task::spawn_blocking(move || {
        app_dlg
            .dialog()
            .file()
            .set_file_name(&fname_dlg)
            .blocking_save_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(dest) = picked else {
        return Ok(None);
    };
    let dest_str = dest.to_string();
    let app_write = app.clone();
    let dest_cl = dest_str.clone();
    tokio::task::spawn_blocking(move || write_path_or_uri_bytes(&app_write, &dest_cl, &bytes))
        .await
        .map_err(|e| e.to_string())??;
    Ok(Some(dest_str))
}

#[tauri::command]
fn toggle_tag_pin(app: AppHandle, state: State<'_, SharedState>, uid: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let pinned = db.toggle_tag_pin(&uid).map_err(|e| e.to_string())?;
    emit_items_changed(&app, &uid);
    Ok(pinned)
}

#[tauri::command]
fn get_view_prefs(state: State<'_, SharedState>, view_key: String) -> Result<ViewPrefsDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_view_prefs(&view_key).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_view_prefs(state: State<'_, SharedState>, view_key: String, prefs: ViewPrefsDto) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.set_view_prefs(&view_key, &prefs).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_date_presets(state: State<'_, SharedState>) -> Result<Vec<DatePresetDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_date_presets().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_date_presets(state: State<'_, SharedState>, presets: Vec<DatePresetDto>) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.save_date_presets(&presets).map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_item_markdown(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    out_path: Option<String>,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    let app_cl = app.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        let md = guard.format_item_markdown(&uid).map_err(|e| e.to_string())?;
        if let Some(p) = out_path {
            if !p.trim().is_empty() {
                write_path_or_uri_bytes(&app_cl, &p, md.as_bytes())?;
            }
        }
        Ok(md)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_view_markdown(
    app: AppHandle,
    state: State<'_, SharedState>,
    view: SmartView,
    title: String,
    out_path: Option<String>,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    let app_cl = app.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        let md = guard
            .format_view_markdown(&view, &title, Some("Europe/Moscow"))
            .map_err(|e| e.to_string())?;
        if let Some(p) = out_path {
            if !p.trim().is_empty() {
                write_path_or_uri_bytes(&app_cl, &p, md.as_bytes())?;
            }
        }
        Ok(md)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_search_history(state: State<'_, SharedState>, limit: Option<i64>) -> Result<Vec<SearchHistoryEntryDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_search_history(limit.unwrap_or(15)).map_err(|e| e.to_string())
}

#[tauri::command]
fn add_search_history(state: State<'_, SharedState>, query: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.add_search_history(&query).map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_search_history(state: State<'_, SharedState>) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.clear_search_history().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_focus_log(state: State<'_, SharedState>, limit: Option<i64>) -> Result<Vec<FocusLogEntryDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_focus_log(limit.unwrap_or(100)).map_err(|e| e.to_string())
}

#[tauri::command]
fn add_manual_focus_record(
    state: State<'_, SharedState>,
    item_uid: Option<String>,
    started_at: String,
    ended_at: String,
    mode: String,
) -> Result<FocusLogEntryDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.add_manual_focus_record(item_uid.as_deref(), &started_at, &ended_at, &mode)
        .map_err(|e| e.to_string())?;
    runtime_engine::mark_focus_totals_dirty();
    Ok(res)
}

#[tauri::command]
fn delete_focus_record(state: State<'_, SharedState>, id: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db.delete_focus_record(&id).map_err(|e| e.to_string())?;
    if ok {
        runtime_engine::mark_focus_totals_dirty();
    }
    Ok(ok)
}

#[tauri::command]
fn update_focus_config(
    app: AppHandle,
    state: State<'_, SharedState>,
    config: FocusConfig,
) -> Result<FocusSnapshot, String> {
    // Enforce global lock order: focus -> db (prevents AB-BA deadlock with runtime_engine & focus_action).
    let mut focus = state.focus.lock().map_err(|e| e.to_string())?;
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.save_focus_config(&config).map_err(|e| e.to_string())?;
    focus.config = config.clone();
    if focus.phase == ticklite_core::FocusPhase::Idle {
        focus.target_secs = config.pomo_minutes * 60;
    }
    let _ = db.save_focus_runtime_state(&focus.export_runtime_state(Utc::now().timestamp()));
    let (tc, tm, dc, dm) = db.get_focus_totals().map_err(|e| e.to_string())?;
    let snap = focus.snapshot(tc, tm, dc, dm);
    drop(db);
    drop(focus);
    let _ = app.emit("pomo:tick", &snap);
    Ok(snap)
}

#[tauri::command]
async fn query_calendar_range(
    state: State<'_, SharedState>,
    start_epoch_ms: i64,
    end_epoch_ms: i64,
    include_completed: bool,
) -> Result<Vec<ItemSummaryDto>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard
            .query_calendar_range(start_epoch_ms, end_epoch_ms, include_completed)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_popout_window(
    app: AppHandle,
    target_kind: String,
    target_id: String,
    title: String,
    always_on_top: Option<bool>,
    spacious: Option<bool>,
) -> Result<String, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "open_popout_window",
            desktop::open_popout_window(
                &app,
                &target_kind,
                &target_id,
                &title,
                always_on_top.unwrap_or(false),
                spacious.unwrap_or(false),
            ),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, target_kind, target_id, title, always_on_top, spacious);
        Err("Multi-window unavailable on mobile".into())
    }
}

#[tauri::command]
fn update_popout_target(label: String, target_kind: String, target_id: String) -> Result<(), String> {
    #[cfg(desktop)]
    desktop::update_popout_target(&label, &target_kind, &target_id);
    #[cfg(not(desktop))]
    let _ = (label, target_kind, target_id);
    Ok(())
}

#[tauri::command]
fn window_control_action(app: AppHandle, label: String, action: String) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "window_control_action",
            desktop::window_control_action(&app, &label, &action),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, label, action);
        Ok(false)
    }
}

#[tauri::command]
fn is_window_maximized(app: AppHandle, label: String) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        desktop::is_window_maximized(&app, &label)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, label);
        Ok(false)
    }
}

#[tauri::command]
fn get_platform_capabilities() -> PlatformCapabilitiesDto {
    PlatformCapabilitiesDto::current(cfg!(desktop))
}

#[tauri::command]
async fn toggle_window_pin(app: AppHandle, label: String, pinned: bool) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        desktop::toggle_window_pin(&app, &label, pinned)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, label, pinned);
        Ok(false)
    }
}

#[tauri::command]
async fn toggle_window_pin_smart(
    app: AppHandle,
    state: State<'_, SharedState>,
    label: String,
    pinned: bool,
) -> Result<WindowPinResultDto, String> {
    #[cfg(desktop)]
    {
        desktop::toggle_window_pin_smart(&app, &state, &label, pinned)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state, label, pinned);
        Ok(WindowPinResultDto { pinned: false, group_name: None, affected_count: 0 })
    }
}

#[tauri::command]
async fn pin_window_group(
    app: AppHandle,
    state: State<'_, SharedState>,
    group_id: String,
    pinned: bool,
) -> Result<WindowPinResultDto, String> {
    #[cfg(desktop)]
    {
        desktop::pin_window_group(&app, &state, &group_id, pinned)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state, group_id, pinned);
        Ok(WindowPinResultDto { pinned: false, group_name: None, affected_count: 0 })
    }
}

#[tauri::command]
async fn show_and_recenter_window_dock(app: AppHandle, state: State<'_, SharedState>) -> Result<(), String> {
    #[cfg(desktop)]
    {
        desktop::show_and_recenter_window_dock(&app, &state)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        Ok(())
    }
}

#[tauri::command]
async fn export_item_to_obsidian(
    state: State<'_, SharedState>,
    uid: String,
) -> Result<String, String> {
    let (prefs, db_path, dev_id, data_dir) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let prefs = db.get_app_prefs().map_err(|e| e.to_string())?.obsidian;
        (prefs, db.db_path().to_path_buf(), db.device_id().to_string(), state.data_dir.clone())
    };
    if prefs.vault_dir.trim().is_empty() {
        return Err("Папка Obsidian Vault не настроена (Настройки → Интеграции и Obsidian)".into());
    }
    #[cfg(desktop)]
    let _guard = desktop::try_acquire_obsidian_sync_guard()
        .ok_or_else(|| "Синхронизация Obsidian уже выполняется, повторите через секунду.".to_string())?;
    tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
        let db = Database::open(&db_path, &dev_id)?;
        let path = db.export_item_to_obsidian(&uid, &prefs.vault_dir, &data_dir, &prefs)?;
        Ok(path.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn sync_obsidian_vault_now(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<ObsidianSyncReportDto, String> {
    let (prefs, db_path, dev_id, data_dir) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let prefs = db.get_app_prefs().map_err(|e| e.to_string())?.obsidian;
        (prefs, db.db_path().to_path_buf(), db.device_id().to_string(), state.data_dir.clone())
    };
    if prefs.vault_dir.trim().is_empty() {
        return Err("Укажите папку Obsidian Vault в настройках".into());
    }
    #[cfg(desktop)]
    let _guard = desktop::try_acquire_obsidian_sync_guard()
        .ok_or_else(|| "Синхронизация Obsidian уже выполняется, повторите через секунду.".to_string())?;
    let rep = tokio::task::spawn_blocking(move || -> anyhow::Result<ObsidianSyncReportDto> {
        let mut db = Database::open(&db_path, &dev_id)?;
        db.sync_obsidian_vault(&prefs.vault_dir, &data_dir, &prefs)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| {
        diag::log_err("cmd.sync_obsidian_vault_now", &e);
        e.to_string()
    })?;
    if rep.pulled > 0 || rep.created_from_obsidian > 0 || rep.moved > 0 {
        emit_items_changed(&app, "obsidian_sync");
    }
    Ok(rep)
}

#[tauri::command]
async fn get_vps_blob_quota(state: State<'_, SharedState>) -> Result<VpsBlobQuotaDto, String> {
    let (endpoint, token) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (endpoint, token)
    };
    if endpoint.trim().is_empty() {
        return Err("URL сервера синхронизации не задан".into());
    }
    fetch_blob_quota(&endpoint, &token)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn share_item_markdown_cloud(
    state: State<'_, SharedState>,
    uid: String,
) -> Result<CloudShareDto, String> {
    let (endpoint, token, title, markdown, att_meta) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        let det = db
            .get_item_detail(&uid)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Задача не найдена".to_string())?;
        let md = db.format_item_markdown(&uid).map_err(|e| e.to_string())?;
        let atts: Vec<serde_json::Value> = det
            .attachments
            .iter()
            .filter_map(|a| {
                let sha = a.sha256.as_deref().filter(|s| s.len() == 64)?;
                Some(serde_json::json!({
                    "id": a.id,
                    "sha256": sha,
                    "file_name": a.file_name.as_deref().unwrap_or("attachment.bin"),
                    "file_type": a.file_type,
                    "size_bytes": a.size_bytes.unwrap_or(0)
                }))
            })
            .collect();
        (endpoint, token, det.title, md, atts)
    };
    if endpoint.trim().is_empty() {
        return Err("Для создания облачной ссылки настройте сервер синхронизации VPS в Настройках".into());
    }
    ticklite_core::sync_client::create_cloud_share_with_attachments(
        &endpoint, &token, &uid, &title, &markdown, &att_meta,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_cloud_shares(state: State<'_, SharedState>) -> Result<Vec<CloudShareDto>, String> {
    let (endpoint, token) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (endpoint, token)
    };
    if endpoint.trim().is_empty() {
        return Ok(Vec::new());
    }
    list_cloud_shares_remote(&endpoint, &token)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn revoke_cloud_share(state: State<'_, SharedState>, token: String) -> Result<bool, String> {
    let (endpoint, auth_token) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let auth_token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (endpoint, auth_token)
    };
    if endpoint.trim().is_empty() {
        return Err("URL сервера не задан".into());
    }
    revoke_cloud_share_remote(&endpoint, &auth_token, &token)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_notification(
    app: AppHandle,
    state: State<'_, SharedState>,
    mode: Option<String>,
) -> Result<String, String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_notification::NotificationExt;
        let (mut np, lang) = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            let ap = db.get_app_prefs().map_err(|e| e.to_string())?;
            (ap.notifications, ap.language)
        };
        let is_en = lang == "en";
        if let Some(m) = mode.filter(|s| !s.trim().is_empty()) {
            np.mode = m;
        }
        let title = if is_en { "TickLite Notification Test" } else { "TickLite Тест уведомления" };
        let body = if is_en {
            format!("Mode: {} · Time {}", np.mode, Local::now().format("%H:%M:%S"))
        } else {
            format!("Режим: {} · Время {}", np.mode, Local::now().format("%H:%M:%S"))
        };
        let sound_kind = Some(np.ringtone.clone());
        let sound_volume = np.volume;
        match np.mode.as_str() {
            "system" => {
                app.notification()
                    .builder()
                    .title(title)
                    .body(&body)
                    .show()
                    .map_err(|e| e.to_string())?;
                Ok(if is_en { "Windows system notification sent".into() } else { "Отправлено системное уведомление Windows".into() })
            }
            "both" => {
                desktop::push_toast_overlay(
                    &app,
                    desktop::ToastOverlayPayload {
                        id: format!("test_{}", uuid::Uuid::now_v7().simple()),
                        kind: "info".into(),
                        title: title.into(),
                        body: body.clone(),
                        item_uid: None,
                        reminder_id: None,
                        created_at: Utc::now().to_rfc3339(),
                        sound_kind,
                        sound_volume,
                        play_sound: true,
                        desc_preview: None,
                        list_name: None,
                        priority: None,
                        due_at: None,
                        checklist: Vec::new(),
                        subtasks: Vec::new(),
                    },
                );
                let _ = app.notification().builder().title(title).body(&body).show();
                Ok(if is_en { "Branded overlay + system toast shown".into() } else { "Показан фирменный оверлей + системный тост".into() })
            }
            "off" => Ok(if is_en { "Notifications disabled (mode = off)".into() } else { "Уведомления отключены (mode = off)".into() }),
            _ => {
                desktop::push_toast_overlay(
                    &app,
                    desktop::ToastOverlayPayload {
                        id: format!("test_{}", uuid::Uuid::now_v7().simple()),
                        kind: "info".into(),
                        title: title.into(),
                        body,
                        item_uid: None,
                        reminder_id: None,
                        created_at: Utc::now().to_rfc3339(),
                        sound_kind,
                        sound_volume,
                        play_sound: true,
                        desc_preview: None,
                        list_name: None,
                        priority: None,
                        due_at: None,
                        checklist: Vec::new(),
                        subtasks: Vec::new(),
                    },
                );
                Ok(if is_en { "Branded always-on-top notification overlay shown".into() } else { "Показан фирменный оверлей уведомления поверх окон".into() })
            }
        }
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state, mode);
        Ok("Отправлено системное уведомление Android".into())
    }
}

#[tauri::command]
fn take_pending_toasts() -> Vec<serde_json::Value> {
    #[cfg(desktop)]
    {
        desktop::take_pending_toasts()
            .into_iter()
            .filter_map(|t| serde_json::to_value(t).ok())
            .collect()
    }
    #[cfg(not(desktop))]
    {
        Vec::new()
    }
}

#[tauri::command]
fn hide_toast_overlay(app: AppHandle) {
    #[cfg(desktop)]
    desktop::hide_toast_overlay(&app);
    #[cfg(not(desktop))]
    let _ = app;
}

#[tauri::command]
fn resize_toast_overlay(app: AppHandle, height_logical: f64) -> Result<(), String> {
    #[cfg(desktop)]
    {
        desktop::resize_toast_overlay(&app, height_logical)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, height_logical);
        Ok(())
    }
}

#[tauri::command]
async fn pick_custom_ringtone(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let app_dlg = app.clone();
    let picked = tokio::task::spawn_blocking(move || {
        app_dlg
            .dialog()
            .file()
            .add_filter("Audio", &["mp3", "wav", "ogg", "m4a"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(file_path) = picked else {
        return Ok(None);
    };
    let raw_str = file_path.to_string();
    let app_read = app.clone();
    let raw_cl = raw_str.clone();
    let raw_bytes = tokio::task::spawn_blocking(move || read_path_or_uri_bytes(&app_read, &raw_cl))
        .await
        .map_err(|e| e.to_string())??;
    if raw_bytes.len() > 3 * 1024 * 1024 {
        return Err("Audio file must be <= 3 MB".into());
    }
    let ext = if raw_bytes.starts_with(b"RIFF") {
        "wav".to_string()
    } else if raw_bytes.starts_with(b"OggS") {
        "ogg".to_string()
    } else if raw_bytes.len() >= 8 && &raw_bytes[4..8] == b"ftyp" {
        "m4a".to_string()
    } else if raw_bytes.starts_with(b"ID3") || (raw_bytes.len() >= 2 && raw_bytes[0] == 0xFF && (raw_bytes[1] & 0xE0) == 0xE0) {
        "mp3".to_string()
    } else {
        raw_str
            .rsplit('.')
            .next()
            .and_then(|s| s.split('?').next())
            .map(|s| s.to_ascii_lowercase())
            .filter(|s| matches!(s.as_str(), "mp3" | "wav" | "ogg" | "m4a"))
            .ok_or_else(|| "Unsupported audio format (use mp3/wav/ogg/m4a)".to_string())?
    };
    let base_name = raw_str
        .rsplit(['/', '\\'])
        .next()
        .and_then(|s| s.split('?').next())
        .unwrap_or("tone");
    let stem_raw = base_name.rsplit_once('.').map(|(a, _)| a).unwrap_or(base_name);
    let stem = stem_raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(36)
        .collect::<String>();
    let sounds_dir = state.data_dir.join("sounds");
    std::fs::create_dir_all(&sounds_dir).map_err(|e| e.to_string())?;
    let dest_name = format!("custom_{}.{ext}", if stem.is_empty() { "tone" } else { stem.as_str() });
    let dest_path = sounds_dir.join(&dest_name);
    std::fs::write(&dest_path, &raw_bytes).map_err(|e| e.to_string())?;
    Ok(Some(format!("custom:{dest_name}")))
}

#[tauri::command]
async fn read_custom_ringtone_data_url(
    state: State<'_, SharedState>,
    sound_id: String,
) -> Result<Option<String>, String> {
    let fname = sound_id
        .strip_prefix("custom:")
        .unwrap_or(&sound_id)
        .trim()
        .to_string();
    if fname.is_empty() || fname.contains('/') || fname.contains('\\') || fname.contains("..") {
        return Ok(None);
    }
    let path = state.data_dir.join("sounds").join(&fname);
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if bytes.len() > 3 * 1024 * 1024 {
        return Ok(None);
    }
    let mime = if fname.ends_with(".wav") {
        "audio/wav"
    } else if fname.ends_with(".ogg") {
        "audio/ogg"
    } else if fname.ends_with(".m4a") {
        "audio/mp4"
    } else {
        "audio/mpeg"
    };
    Ok(Some(attachments::encode_base64_data_url(mime, &bytes)))
}

#[tauri::command]
async fn get_system_media_snapshot() -> Result<SystemMediaSnapshotDto, String> {
    tokio::task::spawn_blocking(media_control::get_system_media_snapshot)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn control_system_media(
    app_id: Option<String>,
    action: String,
    position_secs: Option<i64>,
) -> Result<(), String> {
    tokio::task::spawn_blocking(move || media_control::control_system_media(app_id, action, position_secs))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn pause_external_media() -> Result<usize, String> {
    tokio::task::spawn_blocking(media_control::pause_external_media)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn resume_external_media() -> Result<usize, String> {
    tokio::task::spawn_blocking(media_control::resume_external_media)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn toggle_checklist_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    checklist_id: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .toggle_checklist_item(&item_uid, &checklist_id)
        .map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, item_uid.clone());
    emit_items_changed(&app, &item_uid);
    Ok(res)
}

#[tauri::command]
fn add_checklist_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    title: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .add_checklist_item(&item_uid, &title)
        .map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, item_uid.clone());
    emit_items_changed(&app, &item_uid);
    Ok(res)
}

#[tauri::command]
fn delete_checklist_item(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    checklist_id: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .delete_checklist_item(&item_uid, &checklist_id)
        .map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, item_uid.clone());
    emit_items_changed(&app, &item_uid);
    Ok(res)
}

#[tauri::command]
fn update_checklist_item_title(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    checklist_id: String,
    title: String,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .update_checklist_item_title(&item_uid, &checklist_id, &title)
        .map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, item_uid.clone());
    emit_items_changed(&app, &item_uid);
    Ok(res)
}

#[tauri::command]
fn reorder_checklist_items(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    ordered_ids: Vec<String>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .reorder_checklist_items(&item_uid, &ordered_ids)
        .map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, item_uid.clone());
    emit_items_changed(&app, &item_uid);
    Ok(res)
}

#[tauri::command]
async fn search_fts(
    state: State<'_, SharedState>,
    query: String,
    include_completed: bool,
    limit: usize,
) -> Result<SearchResponseDto, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard
            .search_fts(&query, include_completed, limit)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn get_focus_snapshot(state: State<'_, SharedState>) -> Result<FocusSnapshot, String> {
    let focus = state.focus.lock().map_err(|e| e.to_string())?;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let (tc, tm, dc, dm) = db.get_focus_totals().map_err(|e| e.to_string())?;
    Ok(focus.snapshot(tc, tm, dc, dm))
}

#[tauri::command]
fn focus_action(
    app: AppHandle,
    state: State<'_, SharedState>,
    action: String,
    item_uid: Option<String>,
    item_title: Option<String>,
    delta_secs: Option<i32>,
) -> Result<FocusSnapshot, String> {
    let (transitions, dc, snap, auto_saved_info) = {
        let mut focus = state.focus.lock().map_err(|e| e.to_string())?;
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let mut transitions: Vec<FocusTransition> = Vec::new();
        let mut auto_saved_info: Option<(Option<String>, u32)> = None;
        let mut should_emit_runtime_sync = false;
        match action.as_str() {
            "start_focus" => {
                let prev_title = focus.linked_item_title.clone();
                let dur_override = delta_secs.filter(|&s| s >= 60).map(|s| s as u32);
                let (saved_opt, tr) = focus.start_focus_with_duration(item_uid, item_title, 60, dur_override);
                if let Some(evt) = saved_opt {
                    let mode_s = if evt.mode == ticklite_core::FocusMode::Stopwatch { "stopwatch" } else { "pomo" };
                    let _ = db.record_focus_session_with_id(evt.session_id.as_deref(), evt.item_uid.as_deref(), evt.duration_secs, mode_s);
                    runtime_engine::mark_focus_totals_dirty();
                    auto_saved_info = Some((prev_title, evt.duration_secs));
                }
                transitions = tr;
                should_emit_runtime_sync = true;
            }
            "start_stopwatch" => {
                focus.start_stopwatch(item_uid, item_title);
                should_emit_runtime_sync = true;
            }
            "set_mode" => {
                let target_mode = if item_title.as_deref() == Some("stopwatch") || item_uid.as_deref() == Some("stopwatch") {
                    ticklite_core::FocusMode::Stopwatch
                } else {
                    ticklite_core::FocusMode::Pomodoro
                };
                transitions = focus.set_mode(target_mode);
                should_emit_runtime_sync = true;
            }
            "set_mode_save" => {
                let target_mode = if item_title.as_deref() == Some("stopwatch") || item_uid.as_deref() == Some("stopwatch") {
                    ticklite_core::FocusMode::Stopwatch
                } else {
                    ticklite_core::FocusMode::Pomodoro
                };
                let prev_title = focus.linked_item_title.clone();
                let (saved_opt, tr) = focus.set_mode_with_save(target_mode, true);
                if let Some(evt) = saved_opt {
                    let mode_s = if evt.mode == ticklite_core::FocusMode::Stopwatch { "stopwatch" } else { "pomo" };
                    match db.record_focus_session_with_id(evt.session_id.as_deref(), evt.item_uid.as_deref(), evt.duration_secs, mode_s) {
                        Ok(_) => {
                            runtime_engine::mark_focus_totals_dirty();
                            auto_saved_info = Some((prev_title, evt.duration_secs));
                        }
                        Err(e) => {
                            diag::log_err("cmd.focus_action.set_mode_save", &e);
                            return Err(format!("Не удалось сохранить сессию фокуса: {e}"));
                        }
                    }
                }
                transitions = tr;
                should_emit_runtime_sync = true;
            }
            "switch_task" => {
                // BL-185: Do NOT create pending_summary on task switch.
                let prev_title = focus.linked_item_title.clone();
                if let Some(evt) = focus.switch_task_with_segment(item_uid, item_title, 60) {
                    let mode_s = if evt.mode == ticklite_core::FocusMode::Stopwatch { "stopwatch" } else { "pomo" };
                    let _ = db.record_focus_session_with_id(evt.session_id.as_deref(), evt.item_uid.as_deref(), evt.duration_secs, mode_s);
                    runtime_engine::mark_focus_totals_dirty();
                    auto_saved_info = Some((prev_title, evt.duration_secs));
                }
                should_emit_runtime_sync = true;
            }
            "adjust_secs" => {
                focus.adjust_remaining_secs(delta_secs.unwrap_or(0));
                should_emit_runtime_sync = true;
            }
            "toggle_pause" => {
                transitions = focus.toggle_pause();
                should_emit_runtime_sync = true;
            }
            "reset" => {
                transitions = focus.reset();
                should_emit_runtime_sync = true;
            }
            "skip_break" => {
                transitions = focus.skip_break();
                should_emit_runtime_sync = true;
            }
            "stop_series" | "stop_discard" => {
                let (_, tr) = focus.stop_with_save(false);
                transitions = tr;
                should_emit_runtime_sync = true;
            }
            "stop_save" => {
                let prev_title = focus.linked_item_title.clone();
                let (saved_opt, tr) = focus.stop_with_save(true);
                if let Some(evt) = saved_opt {
                    let mode_s = if evt.mode == ticklite_core::FocusMode::Stopwatch { "stopwatch" } else { "pomo" };
                    let _ = db.record_focus_session_with_id(evt.session_id.as_deref(), evt.item_uid.as_deref(), evt.duration_secs, mode_s);
                    runtime_engine::mark_focus_totals_dirty();
                    auto_saved_info = Some((prev_title, evt.duration_secs));
                }
                transitions = tr;
                should_emit_runtime_sync = true;
            }
            "finish_stopwatch" => {
                if let Some(evt) = focus.finish_stopwatch() {
                    let _ = db.record_focus_session_with_id(evt.session_id.as_deref(), evt.item_uid.as_deref(), evt.duration_secs, "stopwatch");
                    runtime_engine::mark_focus_totals_dirty();
                    transitions = evt.transitions;
                }
                should_emit_runtime_sync = true;
            }
            _ => {}
        }
        let now_ms = Utc::now().timestamp_millis();
        let _ = db.save_focus_runtime_state(&focus.export_runtime_state(Utc::now().timestamp()));
        if should_emit_runtime_sync && focus.config.sync_across_devices {
            let dev_id = db.device_id().to_string();
            let rt_payload = focus.export_runtime_sync_payload(
                now_ms,
                &dev_id,
                &local_device_name(),
                action.as_str(),
            );
            let _ = db.emit_focus_runtime_sync_op(&rt_payload);
        }
        let (tc, tm, dc, dm) = db.get_focus_totals().map_err(|e| e.to_string())?;
        let snap = focus.snapshot(tc, tm, dc, dm);
        (transitions, dc, snap, auto_saved_info)
    };
    let _ = app.emit("pomo:tick", &snap);
    if snap.config.sync_across_devices {
        let _ = app.emit("focus:sync_needed", ());
    }
    if let Some((prev_title, secs)) = auto_saved_info {
        let _ = app.emit(
            "pomo:segment_saved",
            serde_json::json!({ "title": prev_title, "duration_secs": secs }),
        );
        emit_items_changed(&app, "focus_saved");
    }
    runtime_engine::dispatch_telegram_transitions(Arc::clone(&state.db), transitions, dc);
    Ok(snap)
}

#[tauri::command]
fn list_habits(state: State<'_, SharedState>) -> Result<Vec<HabitViewDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_habits().map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_habit_today(state: State<'_, SharedState>, habit_uid: String) -> Result<Vec<HabitViewDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.toggle_habit_today(&habit_uid).map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_habit_date(state: State<'_, SharedState>, habit_uid: String, stamp: i64) -> Result<Vec<HabitViewDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.toggle_habit_date(&habit_uid, stamp).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_habit_checkin_value(
    app: AppHandle,
    state: State<'_, SharedState>,
    habit_uid: String,
    stamp: i64,
    value: f64,
) -> Result<Vec<HabitViewDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .set_habit_checkin_value(&habit_uid, stamp, value)
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "habits");
    Ok(res)
}

#[tauri::command]
fn save_habit_full(app: AppHandle, state: State<'_, SharedState>, input: HabitSaveInputDto) -> Result<HabitViewDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.save_habit_full(&input).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "habits");
    Ok(res)
}

#[tauri::command]
fn archive_habit(app: AppHandle, state: State<'_, SharedState>, uid: String, archived: bool) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db.archive_habit(&uid, archived).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "habits");
    Ok(ok)
}

#[tauri::command]
fn delete_habit(app: AppHandle, state: State<'_, SharedState>, uid: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db.delete_habit(&uid).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "habits");
    Ok(ok)
}

#[tauri::command]
fn get_habit_month_detail(
    state: State<'_, SharedState>,
    uid: String,
    year: i32,
    month: u32,
) -> Result<Option<HabitMonthDetailDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_habit_month_detail(&uid, year, month)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn upsert_habit_journal(
    state: State<'_, SharedState>,
    habit_uid: String,
    stamp: i64,
    mood: Option<String>,
    note: String,
) -> Result<HabitJournalEntryDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.upsert_habit_journal(&habit_uid, stamp, mood.as_deref(), &note)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn export_habit_markdown(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    year: i32,
    month: u32,
    out_path: Option<String>,
) -> Result<String, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let md = db
        .format_habit_markdown(&uid, year, month)
        .map_err(|e| e.to_string())?;
    if let Some(p) = out_path.filter(|s| !s.trim().is_empty()) {
        write_path_or_uri_bytes(&app, &p, md.as_bytes())?;
    }
    Ok(md)
}

#[tauri::command]
fn get_app_prefs(state: State<'_, SharedState>) -> Result<AppPrefsDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_app_prefs().map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_app_prefs(app: AppHandle, state: State<'_, SharedState>, prefs: AppPrefsDto) -> Result<AppPrefsDto, String> {
    let dock_pos: Option<(i32, i32)> = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        diag::log_cmd_result("save_app_prefs", db.save_app_prefs(&prefs))?;
        db.get_setting("window_dock_pos")
            .ok()
            .flatten()
            .and_then(|s| s.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
    };
    #[cfg(desktop)]
    {
        if let Err(e) = desktop::apply_app_icon(&app, &prefs.app_icon) {
            diag::log_err("cmd.apply_app_icon", &e);
        }
        if let Err(e) = desktop::set_windows_autostart(prefs.launch_at_startup) {
            diag::log_err("cmd.set_autostart", &e);
        }
        desktop::sync_window_dock_visibility(&app, prefs.show_window_dock, dock_pos);
        desktop::mark_obsidian_prefs_dirty();
        state.mcp.apply_config(&app, Arc::clone(&state.db), &prefs.mcp);
    }
    #[cfg(not(desktop))]
    let _ = dock_pos;
    runtime_engine::mark_remote_ai_prefs_dirty();
    emit_items_changed(&app, "prefs");
    Ok(prefs)
}

#[tauri::command]
fn create_list(
    app: AppHandle,
    state: State<'_, SharedState>,
    name: String,
    color: Option<String>,
    kind: Option<String>,
) -> Result<ListDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .create_list(&name, color.as_deref(), kind.as_deref())
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "lists");
    Ok(res)
}

#[tauri::command]
fn save_list_full(
    app: AppHandle,
    state: State<'_, SharedState>,
    input: ListSaveInputDto,
) -> Result<ListDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.save_list_full(&input).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "lists");
    Ok(res)
}

#[tauri::command]
fn delete_list(app: AppHandle, state: State<'_, SharedState>, uid: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db.delete_list(&uid).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "lists");
    Ok(ok)
}

#[tauri::command]
async fn get_statistics_bundle(
    state: State<'_, SharedState>,
    period: String,
    custom_from: Option<String>,
    custom_to: Option<String>,
    exclude_anomalies: Option<bool>,
) -> Result<StatisticsBundleDto, String> {
    let db = Arc::clone(&state.db);
    let filter_anom = exclude_anomalies.unwrap_or(true);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        compute_statistics_bundle(
            &guard,
            &period,
            custom_from.as_deref(),
            custom_to.as_deref(),
            Some("Europe/Moscow"),
            filter_anom,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_statistics_markdown(
    app: AppHandle,
    state: State<'_, SharedState>,
    period: String,
    custom_from: Option<String>,
    custom_to: Option<String>,
    out_path: Option<String>,
    exclude_anomalies: Option<bool>,
) -> Result<String, String> {
    let db = Arc::clone(&state.db);
    let filter_anom = exclude_anomalies.unwrap_or(true);
    let app_cl = app.clone();
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        let bundle = compute_statistics_bundle(
            &guard,
            &period,
            custom_from.as_deref(),
            custom_to.as_deref(),
            Some("Europe/Moscow"),
            filter_anom,
        )
        .map_err(|e| e.to_string())?;
        let md = render_statistics_markdown(&bundle);
        if let Some(p) = out_path.filter(|s| !s.trim().is_empty()) {
            write_path_or_uri_bytes(&app_cl, &p, md.as_bytes())?;
        }
        Ok(md)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_and_sync_statistics_report(
    state: State<'_, SharedState>,
    period: String,
    custom_from: Option<String>,
    custom_to: Option<String>,
    scope: Option<String>,
    title: Option<String>,
    exclude_anomalies: Option<bool>,
) -> Result<StatsReportDto, String> {
    let filter_anom = exclude_anomalies.unwrap_or(true);
    let (saved, endpoint, token) = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let bundle = compute_statistics_bundle(
            &db,
            &period,
            custom_from.as_deref(),
            custom_to.as_deref(),
            Some("Europe/Moscow"),
            filter_anom,
        )
        .map_err(|e| e.to_string())?;
        let md = render_statistics_markdown(&bundle);
        let summary_json = serde_json::json!({
            "period": bundle.period,
            "date_from": bundle.from_date,
            "date_to": bundle.to_date,
            "overview": bundle.overview,
        })
        .to_string();
        let report_title = title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Статистика ({}) {} — {}", bundle.period, bundle.from_date, bundle.to_date));
        let saved = db
            .save_stats_report(StatsReportDto {
                id: String::new(),
                period_key: bundle.period.clone(),
                scope: scope.unwrap_or_else(|| "all".into()),
                title: report_title,
                summary_json,
                markdown: md,
                created_at: Utc::now().to_rfc3339(),
            })
            .map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (saved, endpoint, token)
    };
    if !endpoint.is_empty() {
        let rec = StatsReportRecord {
            id: saved.id.clone(),
            period_key: saved.period_key.clone(),
            scope: saved.scope.clone(),
            title: saved.title.clone(),
            summary_json: saved.summary_json.clone(),
            markdown: saved.markdown.clone(),
            created_at: saved.created_at.clone(),
            updated_at: saved.created_at.clone(),
        };
        if let Err(e) = push_stats_report_to_server(&endpoint, &token, &rec).await {
            diag::log_err("sync.push_stats_report", &e);
        }
    }
    Ok(saved)
}

#[tauri::command]
fn list_statistics_reports(state: State<'_, SharedState>, limit: Option<i64>) -> Result<Vec<StatsReportDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_stats_reports(limit.unwrap_or(50)).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_focus_history_file(
    app: AppHandle,
    state: State<'_, SharedState>,
    json_path: String,
) -> Result<FocusImportSummaryDto, String> {
    let bytes = read_path_or_uri_bytes(&app, &json_path)?;
    let raw = String::from_utf8(bytes).map_err(|e| format!("Файл должен быть в UTF-8: {e}"))?;
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let summary = db.import_focus_history_json(&raw).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "focus_import");
    Ok(summary)
}

#[tauri::command]
fn create_tag(
    app: AppHandle,
    state: State<'_, SharedState>,
    label: String,
    color: Option<String>,
    parent_uid: Option<String>,
) -> Result<TagDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .create_tag(&label, color.as_deref(), parent_uid.as_deref())
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "tags");
    Ok(res)
}

#[tauri::command]
fn reorder_tags(
    app: AppHandle,
    state: State<'_, SharedState>,
    ordered_uids: Vec<String>,
    parent_uid: Option<String>,
) -> Result<(), String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.reorder_tags(&ordered_uids, parent_uid.as_deref())
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "tags");
    Ok(())
}

#[tauri::command]
fn move_tag(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    new_parent_uid: Option<String>,
    ordered_sibling_uids: Vec<String>,
) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let changed = db
        .move_tag(&uid, new_parent_uid.as_deref(), &ordered_sibling_uids)
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "tags");
    Ok(changed)
}

#[tauri::command]
fn list_note_folders(
    state: State<'_, SharedState>,
    list_uid: Option<String>,
) -> Result<Vec<NoteFolderDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_note_folders(list_uid.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_note_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
    list_uid: String,
    parent_uid: Option<String>,
    name: String,
) -> Result<NoteFolderDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let dto = db
        .create_note_folder(&list_uid, parent_uid.as_deref(), &name)
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "note_folders");
    Ok(dto)
}

#[tauri::command]
fn rename_note_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    name: String,
) -> Result<Option<NoteFolderDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let dto = db.rename_note_folder(&uid, &name).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "note_folders");
    Ok(dto)
}

#[tauri::command]
fn move_note_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    new_parent_uid: Option<String>,
    sort_order: Option<i64>,
) -> Result<Option<NoteFolderDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let dto = db
        .move_note_folder(&uid, new_parent_uid.as_deref(), sort_order)
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "note_folders");
    Ok(dto)
}

#[tauri::command]
fn delete_note_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db.delete_note_folder(&uid).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "note_folders");
    Ok(ok)
}

#[tauri::command]
fn set_item_folder(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    folder_uid: Option<String>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let dto = db
        .set_item_folder(&item_uid, folder_uid.as_deref())
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, &item_uid);
    Ok(dto)
}

#[tauri::command]
async fn preview_note_folder_import_cmd(
    state: State<'_, SharedState>,
    dir_path: String,
) -> Result<NoteFolderPreviewDto, String> {
    let (db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string())
    };
    tokio::task::spawn_blocking(move || -> anyhow::Result<NoteFolderPreviewDto> {
        let db = Database::open(&db_path, &dev_id)?;
        db.preview_note_folder_import(&dir_path)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_note_files_cmd(
    app: AppHandle,
    state: State<'_, SharedState>,
    file_paths: Vec<String>,
    list_uid: Option<String>,
    folder_uid: Option<String>,
    extra_tags: Vec<String>,
    dup_policy: String,
) -> Result<NoteImportSummaryDto, String> {
    let (db_path, dev_id, data_dir) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string(), state.data_dir.clone())
    };
    let mut paths: Vec<PathBuf> = Vec::with_capacity(file_paths.len());
    let mut staged_files: Vec<PathBuf> = Vec::new();
    for raw in file_paths {
        if raw.starts_with("content://") {
            let bytes = read_path_or_uri_bytes(&app, &raw)?;
            let tail = raw.rsplit('/').next().unwrap_or("imported_note.md");
            let safe_tail: String = tail
                .split('?')
                .next()
                .unwrap_or("imported_note.md")
                .chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | ' '))
                .collect();
            let fname = if safe_tail.trim().is_empty() {
                "imported_note.md".to_string()
            } else {
                safe_tail.trim().to_string()
            };
            let stage_dir = data_dir.join("tmp_import");
            std::fs::create_dir_all(&stage_dir).map_err(|e| e.to_string())?;
            let staged_path = stage_dir.join(format!("{}_{}", Utc::now().timestamp_nanos_opt().unwrap_or(0), fname));
            std::fs::write(&staged_path, &bytes).map_err(|e| e.to_string())?;
            staged_files.push(staged_path.clone());
            paths.push(staged_path);
        } else {
            paths.push(PathBuf::from(raw));
        }
    }
    let res = tokio::task::spawn_blocking(move || -> anyhow::Result<NoteImportSummaryDto> {
        let mut db = Database::open(&db_path, &dev_id)?;
        db.import_note_files(
            &paths,
            list_uid.as_deref(),
            folder_uid.as_deref(),
            &data_dir,
            &extra_tags,
            &dup_policy,
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string());
    for sp in staged_files {
        let _ = std::fs::remove_file(sp);
    }
    let res = res?;
    emit_items_changed(&app, "note_import");
    Ok(res)
}

#[tauri::command]
async fn import_note_folder_cmd(
    app: AppHandle,
    state: State<'_, SharedState>,
    dir_path: String,
    list_uid: Option<String>,
    parent_folder_uid: Option<String>,
    extra_tags: Vec<String>,
    dup_policy: String,
) -> Result<NoteImportSummaryDto, String> {
    let (db_path, dev_id, data_dir) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string(), state.data_dir.clone())
    };
    let res = tokio::task::spawn_blocking(move || -> anyhow::Result<NoteImportSummaryDto> {
        let mut db = Database::open(&db_path, &dev_id)?;
        db.import_note_folder(
            &dir_path,
            list_uid.as_deref(),
            parent_folder_uid.as_deref(),
            &data_dir,
            &extra_tags,
            &dup_policy,
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "note_import");
    Ok(res)
}

#[tauri::command]
fn import_note_text_cmd(
    app: AppHandle,
    state: State<'_, SharedState>,
    title: Option<String>,
    raw_text: String,
    list_uid: Option<String>,
    folder_uid: Option<String>,
    extra_tags: Vec<String>,
) -> Result<ItemDetailDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let dto = db
        .import_note_text(
            title.as_deref(),
            &raw_text,
            list_uid.as_deref(),
            folder_uid.as_deref(),
            &extra_tags,
        )
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, &dto.uid);
    Ok(dto)
}

#[tauri::command]
async fn read_attachment_bytes_cmd(
    state: State<'_, SharedState>,
    item_uid: String,
    att_id: String,
) -> Result<Vec<u8>, String> {
    let (_att, path) = resolve_attachment_local_path(&state, &item_uid, &att_id).await?;
    tokio::task::spawn_blocking(move || std::fs::read(&path).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn write_binary_file_cmd(
    app: AppHandle,
    path: String,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Путь сохранения пуст".into());
    }
    if !trimmed.starts_with("content://") && !trimmed.to_ascii_lowercase().ends_with(".pdf") {
        return Err("Разрешено сохранение только файлов .pdf".into());
    }
    if bytes.len() > 100 * 1024 * 1024 {
        return Err("Размер файла превышает лимит 100 МБ".into());
    }
    tokio::task::spawn_blocking(move || write_path_or_uri_bytes(&app, &path, &bytes))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn bulk_update_items(
    app: AppHandle,
    state: State<'_, SharedState>,
    req: BulkItemActionDto,
) -> Result<usize, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let count = db.bulk_update_items(&req).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "bulk");
    Ok(count)
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Разрешены только http:// и https:// ссылки".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c == '"') {
        return Err("Недопустимые символы в URL".into());
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let op: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        } as isize;
        if rc <= 32 {
            return Err(format!("Не удалось открыть URL (Win32 {rc})"));
        }
        return Ok(());
    }
    #[cfg(all(desktop, not(target_os = "windows")))]
    {
        std::process::Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(desktop))]
    {
        let _ = trimmed;
        Err("Открытие внешних ссылок выполняется системой на мобильном устройстве".into())
    }
}

#[cfg(any(target_os = "windows", test))]
fn normalize_windows_explorer_path(raw: &std::path::Path) -> Result<String, String> {
    let s = raw.to_string_lossy();
    let mut norm = s.replace('/', "\\");
    if let Some(stripped) = norm.strip_prefix(r"\\?\UNC\") {
        norm = format!(r"\\{stripped}");
    } else if let Some(stripped) = norm.strip_prefix(r"\\?\") {
        norm = stripped.to_string();
    }
    let trimmed = norm.trim_end().to_string();
    if trimmed.is_empty() {
        return Err("Пустой локальный путь".into());
    }
    if trimmed.chars().any(|c| c == '"' || c.is_control()) {
        return Err("Недопустимые символы в пути".into());
    }
    Ok(trimmed)
}

#[cfg(any(target_os = "windows", test))]
fn format_windows_explorer_raw_arg(norm_path: &str, is_file: bool) -> String {
    if is_file {
        format!("/select,\"{norm_path}\"")
    } else {
        format!("\"{norm_path}\"")
    }
}

#[tauri::command]
fn open_file_directly(raw_path: String) -> Result<(), String> {
    let cleaned = raw_path
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim_end_matches(&['.', ',', ';', ')'][..]);
    if cleaned.is_empty() {
        return Err("Пустой локальный путь".into());
    }
    if cleaned.chars().any(|c| c == '"' || c.is_control()) {
        return Err("Недопустимые символы в пути".into());
    }
    if cleaned.starts_with(r"\\") || cleaned.starts_with("//") {
        return Err("Сетевые UNC-пути запрещены для прямого открытия".into());
    }
    let p = PathBuf::from(cleaned);
    if !p.is_file() {
        return Err(format!("Файл не найден на диске: {cleaned}"));
    }
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    const ALLOWED_EXTS: &[&str] = &[
        "pdf", "md", "txt", "csv", "png", "jpg", "jpeg", "webp", "svg", "docx", "xlsx", "pptx", "json",
    ];
    if !ALLOWED_EXTS.contains(&ext.as_str()) {
        return Err(format!("Недопустимый тип файла для прямого открытия: .{ext}"));
    }
    #[cfg(target_os = "windows")]
    {
        open_file_shell_windows(&p)
    }
    #[cfg(all(desktop, target_os = "macos"))]
    {
        std::process::Command::new("open")
            .arg(&p)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(all(desktop, not(target_os = "windows"), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&p)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(desktop))]
    {
        let _ = p;
        Err("Прямое открытие файла недоступно на мобильном устройстве".into())
    }
}

#[tauri::command]
fn open_local_path(raw_path: String) -> Result<String, String> {
    let cleaned = raw_path
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim_end_matches(&['.', ',', ';', ')'][..]);
    if cleaned.is_empty() {
        return Err("Пустой локальный путь".into());
    }
    let p = PathBuf::from(cleaned);
    if !p.exists() {
        return Err(format!("Путь не найден на диске: {cleaned}"));
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let norm = normalize_windows_explorer_path(&p)?;
        let raw_arg = format_windows_explorer_raw_arg(&norm, p.is_file());
        std::process::Command::new("explorer.exe")
            .raw_arg(&raw_arg)
            .spawn()
            .map_err(|e| format!("Не удалось открыть проводник: {e}"))?;
        return Ok(norm);
    }
    #[cfg(all(desktop, not(target_os = "windows")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&p)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(p.display().to_string())
    }
    #[cfg(not(desktop))]
    {
        let _ = p;
        Err("Локальный проводник недоступен на мобильном устройстве".into())
    }
}

#[tauri::command]
fn toggle_window_in_group(
    app: AppHandle,
    state: State<'_, SharedState>,
    group_id: String,
    window_label: String,
) -> Result<Vec<WindowGroupDto>, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "toggle_window_in_group",
            desktop::toggle_window_in_group_by_label(&app, &state, &group_id, &window_label),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state, group_id, window_label);
        Ok(Vec::new())
    }
}

#[tauri::command]
fn quick_create_group_for_window(
    app: AppHandle,
    state: State<'_, SharedState>,
    name: String,
    window_label: String,
) -> Result<WindowGroupDto, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "quick_create_group_for_window",
            desktop::quick_create_group_for_window_label(&app, &state, &name, &window_label),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state, name, window_label);
        Err("Unavailable on mobile".into())
    }
}

#[tauri::command]
fn export_settings_bundle(
    state: State<'_, SharedState>,
    include_secrets: bool,
) -> Result<SettingsBundleDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.export_settings_bundle(include_secrets)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn preview_settings_bundle(
    state: State<'_, SharedState>,
    raw_json: String,
) -> Result<SettingsImportReportDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.preview_settings_bundle(&raw_json)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn import_settings_bundle(
    app: AppHandle,
    state: State<'_, SharedState>,
    raw_json: String,
    apply_secrets: bool,
) -> Result<SettingsImportReportDto, String> {
    let (report, prefs) = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let report = db
            .import_settings_bundle(&raw_json, apply_secrets)
            .map_err(|e| e.to_string())?;
        let prefs = db.get_app_prefs().unwrap_or_default();
        (report, prefs)
    };
    #[cfg(desktop)]
    {
        let _ = desktop::apply_app_icon(&app, &prefs.app_icon);
        desktop::mark_obsidian_prefs_dirty();
        state.mcp.apply_config(&app, Arc::clone(&state.db), &prefs.mcp);
    }
    runtime_engine::mark_remote_ai_prefs_dirty();
    emit_items_changed(&app, "prefs");
    let _ = app.emit("window_groups:changed", "import");
    Ok(report)
}

#[tauri::command]
fn get_mcp_status(state: State<'_, SharedState>) -> Result<McpStatusDto, String> {
    #[cfg(desktop)]
    {
        Ok(state.mcp.status())
    }
    #[cfg(not(desktop))]
    {
        let _ = state;
        Ok(McpStatusDto::default())
    }
}

#[tauri::command]
fn get_runtime_paths(state: State<'_, SharedState>) -> Result<RuntimePathsDto, String> {
    let db_path = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.db_path().display().to_string()
    };
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    let cli_candidate = exe_dir
        .map(|d| d.join(if cfg!(windows) { "ticklite-cli.exe" } else { "ticklite-cli" }))
        .filter(|p| p.is_file())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "ticklite-cli.exe".to_string());
    Ok(RuntimePathsDto {
        db_path,
        cli_exe_path: cli_candidate,
        data_dir: state.data_dir.display().to_string(),
    })
}

#[tauri::command]
fn set_app_icon(app: AppHandle, state: State<'_, SharedState>, icon_id: String) -> Result<AppPrefsDto, String> {
    let updated = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let mut prefs = db.get_app_prefs().unwrap_or_default();
        prefs.app_icon = icon_id.clone();
        db.save_app_prefs(&prefs).map_err(|e| e.to_string())?;
        prefs
    };
    #[cfg(desktop)]
    desktop::apply_app_icon(&app, &icon_id)?;
    emit_items_changed(&app, "prefs");
    Ok(updated)
}

#[tauri::command]
fn log_client_event(level: String, event: String, message: String, detail: Option<Value>) {
    diag::log_event(&level, "ui", &event, &message, detail);
}

#[tauri::command]
fn get_diag_log(max_lines: Option<usize>) -> Vec<String> {
    diag::read_tail(max_lines.unwrap_or(150))
}

#[tauri::command]
fn get_diag_errors(max_lines: Option<usize>) -> Vec<String> {
    diag::read_errors_tail(max_lines.unwrap_or(150))
}

#[tauri::command]
fn get_diag_log_path() -> String {
    diag::log_path()
}

#[tauri::command]
fn clear_diag_log() -> Result<(), String> {
    diag::clear_logs();
    Ok(())
}

#[tauri::command]
fn set_checklist_reminder(
    app: AppHandle,
    state: State<'_, SharedState>,
    item_uid: String,
    checklist_id: String,
    reminder_at: Option<String>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .set_checklist_reminder(&item_uid, &checklist_id, reminder_at.as_deref())
        .map_err(|e| e.to_string())?;
    drop(db);
    trigger_obsidian_item_push_if_enabled(&state, item_uid.clone());
    emit_items_changed(&app, &item_uid);
    Ok(res)
}

#[tauri::command]
async fn list_item_activity(
    state: State<'_, SharedState>,
    item_uid: String,
    limit: Option<i64>,
) -> Result<Vec<ItemActivityDto>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard
            .list_item_activity(&item_uid, limit.unwrap_or(40))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn list_task_templates(state: State<'_, SharedState>) -> Result<Vec<TaskTemplateDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_task_templates().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_task_template(
    state: State<'_, SharedState>,
    id: Option<String>,
    title: String,
    content: Option<String>,
    priority: String,
    tags: Vec<String>,
    checklist: Vec<String>,
) -> Result<TaskTemplateDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.save_task_template(
        id.as_deref(),
        &title,
        content.as_deref(),
        &priority,
        tags,
        checklist,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn create_template_from_item(
    state: State<'_, SharedState>,
    item_uid: String,
    template_title: Option<String>,
) -> Result<Option<TaskTemplateDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.create_template_from_item(&item_uid, template_title.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_task_template(state: State<'_, SharedState>, id: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.delete_task_template(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn instantiate_template(
    app: AppHandle,
    state: State<'_, SharedState>,
    template_id: String,
    list_uid: Option<String>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .instantiate_template(&template_id, list_uid.as_deref())
        .map_err(|e| e.to_string())?;
    if let Some(ref det) = res {
        emit_items_changed(&app, &det.uid);
    }
    Ok(res)
}

#[tauri::command]
fn list_custom_filters(state: State<'_, SharedState>) -> Result<Vec<CustomFilterDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_custom_filters().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_custom_filter(
    app: AppHandle,
    state: State<'_, SharedState>,
    filter: CustomFilterDto,
) -> Result<CustomFilterDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db.save_custom_filter(filter).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "filters");
    Ok(res)
}

#[tauri::command]
fn delete_custom_filter(app: AppHandle, state: State<'_, SharedState>, id: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db.delete_custom_filter(&id).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "filters");
    Ok(ok)
}

#[tauri::command]
async fn search_advanced(
    state: State<'_, SharedState>,
    query: AdvancedSearchQuery,
) -> Result<SearchResponseDto, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard.search_advanced(&query).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn list_integrations(state: State<'_, SharedState>) -> Result<Vec<IntegrationConnectionDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_integrations().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_integration_connection(
    state: State<'_, SharedState>,
    input: SaveIntegrationInput,
) -> Result<IntegrationConnectionDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.save_integration_connection(input).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_integration_connection(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db
        .delete_integration_connection(&id)
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "integrations");
    Ok(ok)
}

#[tauri::command]
async fn list_external_calendar_events(
    state: State<'_, SharedState>,
    start_epoch_ms: Option<i64>,
    end_epoch_ms: Option<i64>,
) -> Result<Vec<ExternalCalendarEventDto>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let guard = db.lock().map_err(|e| e.to_string())?;
        guard
            .list_external_calendar_events(start_epoch_ms, end_epoch_ms)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn open_system_browser_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn start_integration_oauth(
    app: AppHandle,
    state: State<'_, SharedState>,
    connection_id: String,
) -> Result<IntegrationConnectionDto, String> {
    let row = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_integration_secret(&connection_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Подключение не найдено".to_string())?
    };
    let client_id = row
        .client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Укажите OAuth Client ID в настройках подключения".to_string())?
        .to_string();

    let (auth_url, handle) = start_oauth_pkce_loopback(&row.provider, &client_id, row.client_secret.as_deref())
        .await
        .map_err(|e| {
            diag::log_err("integrations.oauth_start", &e);
            e.to_string()
        })?;
    open_system_browser_url(&auth_url)?;

    let tokens = handle
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| {
            diag::log_err("integrations.oauth_exchange", &e);
            if let Ok(db) = state.db.lock() {
                let _ = db.save_integration_sync_status(&connection_id, Some(&e.to_string()));
            }
            e.to_string()
        })?;

    let updated = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.save_integration_tokens(
            &connection_id,
            &tokens.access_token,
            tokens.refresh_token.as_deref(),
            tokens.expires_at_epoch,
        )
        .map_err(|e| e.to_string())?;
        db.list_integrations()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|c| c.id == connection_id)
            .ok_or_else(|| "Подключение не найдено после сохранения токенов".to_string())?
    };
    emit_items_changed(&app, "integrations");
    Ok(updated)
}

#[tauri::command]
async fn sync_integration_now(
    app: AppHandle,
    state: State<'_, SharedState>,
    connection_id: String,
) -> Result<String, String> {
    let (mut row, db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let row = db
            .get_integration_secret(&connection_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Подключение не найдено".to_string())?;
        (row, db.db_path().to_path_buf(), db.device_id().to_string())
    };

    if row.mode == "oauth" {
        let now_ep = Utc::now().timestamp();
        let needs_refresh = row
            .expires_at_epoch
            .map(|exp| exp <= now_ep + 60)
            .unwrap_or(false);
        if (row.access_token.is_none() || needs_refresh) && row.refresh_token.is_some() {
            if let (Some(cid), Some(rtok)) = (row.client_id.as_deref(), row.refresh_token.as_deref()) {
                let refreshed = refresh_oauth_token(&row.provider, cid, row.client_secret.as_deref(), rtok)
                    .await
                    .map_err(|e| {
                        diag::log_err("integrations.oauth_refresh", &e);
                        e.to_string()
                    })?;
                if let Ok(db) = state.db.lock() {
                    let _ = db.save_integration_tokens(
                        &row.id,
                        &refreshed.access_token,
                        refreshed.refresh_token.as_deref(),
                        refreshed.expires_at_epoch,
                    );
                }
                row.access_token = Some(refreshed.access_token);
            }
        }
    }

    let summary_msg: String = if row.mode == "ics" {
        let ics_url = row
            .ics_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Укажите ICS URL календаря".to_string())?;
        let color = if row.provider == "outlook_calendar" {
            Some("#00a2ed")
        } else {
            Some("#bc13fe")
        };
        let events = sync_ics_calendar(&row.id, &row.provider, ics_url, color)
            .await
            .map_err(|e| {
                diag::log_err("integrations.sync_ics", &e);
                if let Ok(db) = state.db.lock() {
                    let _ = db.save_integration_sync_status(&row.id, Some(&e.to_string()));
                }
                e.to_string()
            })?;
        let cnt = events.len();
        let mut wdb = Database::open(&db_path, &dev_id).map_err(|e| e.to_string())?;
        wdb.replace_external_events(&row.id, &events).map_err(|e| e.to_string())?;
        wdb.save_integration_sync_status(&row.id, None).map_err(|e| e.to_string())?;
        format!("Импортировано событий (ICS): {cnt}")
    } else {
        let token = row
            .access_token
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Сначала выполните вход через OAuth2".to_string())?
            .to_string();

        match row.provider.as_str() {
            "google_calendar" => {
                let events = sync_google_calendar_oauth(&row.id, &token, Some("#bc13fe"))
                    .await
                    .map_err(|e| {
                        diag::log_err("integrations.sync_google_cal", &e);
                        if let Ok(db) = state.db.lock() {
                            let _ = db.save_integration_sync_status(&row.id, Some(&e.to_string()));
                        }
                        e.to_string()
                    })?;
                let cnt = events.len();
                let mut wdb = Database::open(&db_path, &dev_id).map_err(|e| e.to_string())?;
                wdb.replace_external_events(&row.id, &events).map_err(|e| e.to_string())?;
                wdb.save_integration_sync_status(&row.id, None).map_err(|e| e.to_string())?;
                format!("Синхронизировано событий Google: {cnt}")
            }
            "outlook_calendar" => {
                let events = sync_outlook_calendar_oauth(&row.id, &token, Some("#00a2ed"))
                    .await
                    .map_err(|e| {
                        diag::log_err("integrations.sync_outlook", &e);
                        if let Ok(db) = state.db.lock() {
                            let _ = db.save_integration_sync_status(&row.id, Some(&e.to_string()));
                        }
                        e.to_string()
                    })?;
                let cnt = events.len();
                let mut wdb = Database::open(&db_path, &dev_id).map_err(|e| e.to_string())?;
                wdb.replace_external_events(&row.id, &events).map_err(|e| e.to_string())?;
                wdb.save_integration_sync_status(&row.id, None).map_err(|e| e.to_string())?;
                format!("Синхронизировано событий Outlook: {cnt}")
            }
            "google_two_way" => {
                let target_list = {
                    let db = state.db.lock().map_err(|e| e.to_string())?;
                    row.sync_list_uid
                        .clone()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| db.default_inbox_uid().unwrap_or_else(|_| "inbox".into()))
                };
                let local_items = {
                    let db = state.db.lock().map_err(|e| e.to_string())?;
                    db.list_open_dated_items_in_list(&target_list)
                        .map_err(|e| e.to_string())?
                };
                let payloads: Vec<TwoWaySyncItemPayload> = local_items
                    .into_iter()
                    .map(|(uid, title, content, start_at, due_at, all_day, source_id)| {
                        TwoWaySyncItemPayload {
                            uid,
                            title,
                            content,
                            start_at,
                            due_at,
                            all_day,
                            source_id,
                        }
                    })
                    .collect();
                let tw = sync_google_two_way(&row.id, &token, &payloads, Some("#9A7CE0"))
                    .await
                    .map_err(|e| {
                        diag::log_err("integrations.sync_google_two_way", &e);
                        if let Ok(db) = state.db.lock() {
                            let _ = db.save_integration_sync_status(&row.id, Some(&e.to_string()));
                        }
                        e.to_string()
                    })?;
                let mut wdb = Database::open(&db_path, &dev_id).map_err(|e| e.to_string())?;
                wdb.replace_external_events(&row.id, &tw.events).map_err(|e| e.to_string())?;
                let mut pushed_gcal_sids = std::collections::HashSet::new();
                for (item_uid, gcal_sid) in &tw.pushed_links {
                    pushed_gcal_sids.insert(gcal_sid.clone());
                    let _ = wdb.link_item_source(item_uid, "gcal_two_way", gcal_sid);
                }
                let mut imported = 0usize;
                for rt in &tw.remote_tasks {
                    let gcal_sid = format!("gcal:{}", rt.external_uid);
                    // Do not overwrite tasks just pushed in this sync cycle with stale pre-push remote snapshots.
                    if pushed_gcal_sids.contains(&gcal_sid) {
                        continue;
                    }
                    let (_, created) = wdb
                        .upsert_imported_task_by_source(
                            "gcal_two_way",
                            &gcal_sid,
                            UpsertItemInput {
                                uid: None,
                                kind: Some("task".into()),
                                title: rt.title.clone(),
                                desc: None,
                                content: rt.description.clone(),
                                list_uid: target_list.clone(),
                                section_uid: None,
                                parent_uid: None,
                                priority: Some("none".into()),
                                pinned: Some(false),
                                tags: row.default_tags.clone(),
                                start_at: rt.start_at.clone(),
                                due_at: rt.due_at.clone().or_else(|| rt.start_at.clone()),
                                all_day: Some(rt.all_day),
                                timezone: Some("Europe/Moscow".into()),
                                repeat_rrule: None,
                                reminders: None,
                            },
                        )
                        .map_err(|e| e.to_string())?;
                    if created {
                        imported += 1;
                    }
                }
                wdb.save_integration_sync_status(&row.id, None).map_err(|e| e.to_string())?;
                format!(
                    "Двусторонняя синхронизация: событий {}, новых задач {}, отправлено {}",
                    tw.events.len(),
                    imported,
                    tw.pushed_links.len()
                )
            }
            "gmail" => {
                let target_list = {
                    let db = state.db.lock().map_err(|e| e.to_string())?;
                    row.sync_list_uid
                        .clone()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| db.default_inbox_uid().unwrap_or_else(|_| "inbox".into()))
                };
                let msgs = sync_gmail_tasks(&token, row.gmail_label.as_deref(), 20)
                    .await
                    .map_err(|e| {
                        diag::log_err("integrations.sync_gmail", &e);
                        if let Ok(db) = state.db.lock() {
                            let _ = db.save_integration_sync_status(&row.id, Some(&e.to_string()));
                        }
                        e.to_string()
                    })?;
                let mut wdb = Database::open(&db_path, &dev_id).map_err(|e| e.to_string())?;
                let mut imported = 0usize;
                for m in &msgs {
                    let body = format!("**От:** {}\n\n{}", m.from, m.snippet);
                    let (_, created) = wdb
                        .upsert_imported_task_by_source(
                            "gmail",
                            &m.message_id,
                            UpsertItemInput {
                                uid: None,
                                kind: Some("task".into()),
                                title: m.subject.clone(),
                                desc: Some(m.from.clone()),
                                content: Some(body),
                                list_uid: target_list.clone(),
                                section_uid: None,
                                parent_uid: None,
                                priority: Some("none".into()),
                                pinned: Some(false),
                                tags: row.default_tags.clone(),
                                start_at: m.date_rfc3339.clone(),
                                due_at: None,
                                all_day: Some(false),
                                timezone: Some("Europe/Moscow".into()),
                                repeat_rrule: None,
                                reminders: None,
                            },
                        )
                        .map_err(|e| e.to_string())?;
                    if created {
                        imported += 1;
                    }
                }
                wdb.save_integration_sync_status(&row.id, None).map_err(|e| e.to_string())?;
                format!("Gmail: просмотрено {} писем, импортировано новых задач: {imported}", msgs.len())
            }
            other => return Err(format!("Неизвестный провайдер: {other}")),
        }
    };

    emit_items_changed(&app, "integrations");
    Ok(summary_msg)
}

#[tauri::command]
async fn snooze_reminder(
    app: AppHandle,
    state: State<'_, SharedState>,
    reminder_id: i64,
    minutes: i64,
) -> Result<bool, String> {
    let db = Arc::clone(&state.db);
    let snoozed = tokio::task::spawn_blocking(move || {
        let mut guard = db.lock().map_err(|e| e.to_string())?;
        guard
            .snooze_reminder(reminder_id, minutes)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some((item_uid, _next_iso)) = snoozed {
        emit_items_changed(&app, &item_uid);
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
async fn import_portable_vault(app: AppHandle, state: State<'_, SharedState>, ndjson_path: String) -> Result<ImportSummary, String> {
    let (db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string())
    };
    let summary = tokio::task::spawn_blocking(move || -> anyhow::Result<ImportSummary> {
        let mut wdb = Database::open(&db_path, &dev_id)?;
        wdb.import_portable_ndjson(&ndjson_path)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    emit_items_changed(&app, "import");
    Ok(summary)
}

#[tauri::command]
async fn export_portable_ndjson(state: State<'_, SharedState>, out_path: String) -> Result<usize, String> {
    let (db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string())
    };
    tokio::task::spawn_blocking(move || -> anyhow::Result<usize> {
        let wdb = Database::open(&db_path, &dev_id)?;
        wdb.export_portable_ndjson(&out_path)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_markdown_vault(state: State<'_, SharedState>, out_dir: String) -> Result<usize, String> {
    let (db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string())
    };
    tokio::task::spawn_blocking(move || -> anyhow::Result<usize> {
        let wdb = Database::open(&db_path, &dev_id)?;
        wdb.export_markdown_vault(&out_dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_full_backup(
    state: State<'_, SharedState>,
    out_path: String,
) -> Result<FullBackupSummaryDto, String> {
    let (db_path, dev_id, att_dir) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (
            db.db_path().to_path_buf(),
            db.device_id().to_string(),
            state.data_dir.join("attachments"),
        )
    };
    tokio::task::spawn_blocking(move || -> anyhow::Result<FullBackupSummaryDto> {
        let wdb = Database::open(&db_path, &dev_id)?;
        wdb.export_full_backup_archive(&att_dir, std::path::Path::new(&out_path))
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn restore_full_backup(
    app: AppHandle,
    state: State<'_, SharedState>,
    archive_path: String,
) -> Result<FullBackupSummaryDto, String> {
    if state.demo_mode.load(Ordering::SeqCst) {
        return Err("Сначала выйдите из демо-режима перед восстановлением бэкапа".into());
    }
    let db_arc = Arc::clone(&state.db);
    let focus_arc = Arc::clone(&state.focus);
    let personal_db = state.personal_db_path.clone();
    let att_dir = state.data_dir.join("attachments");
    let summary = tokio::task::spawn_blocking(move || -> Result<FullBackupSummaryDto, String> {
        let mut focus = focus_arc.lock().map_err(|e| e.to_string())?;
        let mut db = db_arc.lock().map_err(|e| e.to_string())?;
        let dev_id = db.device_id().to_string();
        // Open a temporary in-memory handle so the live SQLite file handle is released before atomic replacement on Windows.
        let placeholder = Database::open_in_memory(&dev_id).map_err(|e| e.to_string())?;
        let old_db = std::mem::replace(&mut *db, placeholder);
        drop(old_db);
        let restore_res = Database::restore_full_backup_archive(
            std::path::Path::new(&archive_path),
            &personal_db,
            &att_dir,
        );
        // Always reopen the live personal DB handle (even if restore validation failed before touching disk).
        let reopened = match Database::open(&personal_db, &dev_id) {
            Ok(conn) => conn,
            Err(open_err) => {
                diag::log_err("cmd.restore_full_backup.reopen", &open_err);
                return Err(format!(
                    "Критическая ошибка переоткрытия БД после восстановления: {open_err}. Перезапустите TickLite."
                ));
            }
        };
        let cfg = reopened.load_focus_config().unwrap_or_default();
        *focus = FocusStateMachine::new(cfg);
        *db = reopened;
        restore_res.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    emit_items_changed(&app, "full_restore");
    Ok(summary)
}

#[tauri::command]
async fn push_full_snapshot(state: State<'_, SharedState>) -> Result<SyncSnapshotStats, String> {
    if state.demo_mode.load(Ordering::SeqCst) {
        return Err("Синхронизация с VPS отключена в демо-режиме".into());
    }
    let (endpoint, token, db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").map_err(|e| e.to_string())?.unwrap_or_default();
        let token = db.get_setting("sync_token").map_err(|e| e.to_string())?.unwrap_or_default();
        (endpoint, token, db.db_path().to_path_buf(), db.device_id().to_string())
    };
    if endpoint.is_empty() {
        return Err("URL сервера синхронизации не задан".into());
    }
    let (gz_bytes, stats, _base_seq) = tokio::task::spawn_blocking(move || -> anyhow::Result<(Vec<u8>, SyncSnapshotStats, i64)> {
        let mut sync_db = Database::open(&db_path, &dev_id)?;
        sync_db.export_sync_snapshot_gz_with_seq()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    push_snapshot_bytes(gz_bytes, stats, &dev_id_clone(&state)?, &endpoint, &token)
        .await
        .map_err(|e| {
            diag::log_err("cmd.push_full_snapshot", &e);
            e.to_string()
        })
}

fn dev_id_clone(state: &State<'_, SharedState>) -> Result<String, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    Ok(db.device_id().to_string())
}

#[tauri::command]
async fn pull_full_snapshot(app: AppHandle, state: State<'_, SharedState>) -> Result<Option<SyncSnapshotStats>, String> {
    if state.demo_mode.load(Ordering::SeqCst) {
        return Err("Синхронизация с VPS отключена в демо-режиме".into());
    }
    let (endpoint, token, db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let endpoint = db.get_setting("sync_endpoint").map_err(|e| e.to_string())?.unwrap_or_default();
        let token = db.get_setting("sync_token").map_err(|e| e.to_string())?.unwrap_or_default();
        (endpoint, token, db.db_path().to_path_buf(), db.device_id().to_string())
    };
    if endpoint.is_empty() {
        return Err("URL сервера синхронизации не задан".into());
    }
    let Some((gz_bytes, seq)) = fetch_snapshot_bytes(&endpoint, &token)
        .await
        .map_err(|e| {
            diag::log_err("cmd.pull_full_snapshot", &e);
            e.to_string()
        })?
    else {
        return Ok(None);
    };
    let db_path_c = db_path.clone();
    let dev_id_c = dev_id.clone();
    let mut stats = tokio::task::spawn_blocking(move || -> anyhow::Result<SyncSnapshotStats> {
        let mut sync_db = Database::open(&db_path_c, &dev_id_c)?;
        let mut st = sync_db.import_sync_snapshot_gz(&gz_bytes)?;
        st.server_seq = seq;
        sync_db.set_setting("sync_last_seq", &seq.to_string())?;
        sync_db.set_setting("bg_reminder_last_seq", &seq.to_string())?;
        Ok(st)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    // BL-158: Immediately pull any delta ops > snapshot base_seq so concurrent writes are never skipped.
    // Note: import_sync_snapshot_gz clears local op_log so run_sync_cycle only pulls tail deltas.
    let db_path_tail = db_path.clone();
    let dev_id_tail = dev_id.clone();
    let mut sync_db = tokio::task::spawn_blocking(move || Database::open(&db_path_tail, &dev_id_tail))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    match run_sync_cycle(&mut sync_db, &endpoint, &token).await {
        Ok(report) => {
            stats.server_seq = report.server_seq;
        }
        Err(e) => {
            diag::log_err("cmd.pull_full_snapshot_tail_sync", &e);
        }
    }
    emit_items_changed(&app, "snapshot_pull");
    Ok(Some(stats))
}

#[tauri::command]
fn get_sync_config(state: State<'_, SharedState>) -> Result<SyncConfigDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_sync_config().map_err(|e| e.to_string())
}

fn percent_encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

#[tauri::command]
fn get_sync_pairing_uri(state: State<'_, SharedState>) -> Result<String, String> {
    let (endpoint, token) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let ep = db
            .get_setting("sync_endpoint")
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let tk = db
            .get_setting("sync_token")
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        (ep.trim().to_string(), tk.trim().to_string())
    };
    if endpoint.is_empty() || token.is_empty() {
        return Err("Сначала сохраните URL сервера синхронизации и Bearer-токен".into());
    }
    if !(endpoint.starts_with("https://") || endpoint.starts_with("http://")) {
        return Err("Некорректный URL сервера синхронизации".into());
    }
    Ok(format!(
        "ticklite://pair?e={}&t={}",
        percent_encode_uri_component(&endpoint),
        percent_encode_uri_component(&token)
    ))
}

#[tauri::command]
fn save_sync_config(
    state: State<'_, SharedState>,
    endpoint_url: String,
    bearer_token: String,
) -> Result<SyncConfigDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.set_setting("sync_endpoint", endpoint_url.trim())
        .map_err(|e| e.to_string())?;
    if !bearer_token.trim().is_empty() {
        db.set_setting("sync_token", bearer_token.trim())
            .map_err(|e| e.to_string())?;
    }
    runtime_engine::mark_remote_ai_prefs_dirty();
    db.get_sync_config().map_err(|e| e.to_string())
}

#[tauri::command]
async fn login_sync_account(
    state: State<'_, SharedState>,
    endpoint_url: String,
    username: String,
    password: String,
) -> Result<AccountLoginResponse, String> {
    let ep = endpoint_url.trim().trim_end_matches('/').to_string();
    if ep.is_empty() || !(ep.starts_with("https://") || ep.starts_with("http://")) {
        return Err("Укажите корректный URL сервера (https://...)".into());
    }
    let dev_id = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.device_id().to_string()
    };
    let dev_name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| if cfg!(target_os = "android") { "Android".into() } else { "Desktop".into() });
    let resp = login_account(&ep, &username, &password, &dev_id, &dev_name)
        .await
        .map_err(|e| {
            diag::log_err("cmd.login_sync_account", &e);
            e.to_string()
        })?;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let prev_tenant = db
        .get_setting("sync_tenant_id")
        .ok()
        .flatten()
        .unwrap_or_default();
    if !prev_tenant.is_empty() && prev_tenant != resp.tenant_id {
        let _ = db.set_setting("sync_last_seq", "0");
        let _ = db.set_setting("bg_reminder_last_seq", "0");
    }
    db.set_setting("sync_endpoint", &ep).map_err(|e| e.to_string())?;
    db.set_setting("sync_token", &resp.token).map_err(|e| e.to_string())?;
    db.set_setting("sync_account_username", &resp.username).map_err(|e| e.to_string())?;
    db.set_setting("sync_account_label", &resp.label).map_err(|e| e.to_string())?;
    db.set_setting("sync_tenant_id", &resp.tenant_id).map_err(|e| e.to_string())?;
    runtime_engine::mark_remote_ai_prefs_dirty();
    Ok(resp)
}

#[tauri::command]
async fn get_sync_account_me(
    state: State<'_, SharedState>,
) -> Result<Option<AccountMeResponse>, String> {
    let (ep, tok) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let ep = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let tok = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (ep, tok)
    };
    if ep.trim().is_empty() || tok.trim().is_empty() {
        return Ok(None);
    }
    match get_account_me(&ep, &tok).await {
        Ok(Some(me)) => {
            if let Ok(db) = state.db.lock() {
                let _ = db.set_setting("sync_account_username", &me.username);
                let _ = db.set_setting("sync_account_label", &me.label);
                let _ = db.set_setting("sync_tenant_id", &me.tenant_id);
            }
            Ok(Some(me))
        }
        Ok(None) => Ok(None),
        Err(e) => {
            diag::log_err("cmd.get_sync_account_me", &e);
            Ok(None)
        }
    }
}

#[tauri::command]
async fn logout_sync_account(state: State<'_, SharedState>) -> Result<bool, String> {
    let (ep, tok) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let ep = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
        let tok = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
        (ep, tok)
    };
    if !ep.trim().is_empty() && !tok.trim().is_empty() {
        let _ = logout_account(&ep, &tok).await;
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    for key in [
        "sync_token",
        "sync_account_username",
        "sync_account_label",
        "sync_tenant_id",
        "sync_last_seq",
        "bg_reminder_last_seq",
    ] {
        let _ = db.set_setting(key, "");
    }
    runtime_engine::mark_remote_ai_prefs_dirty();
    Ok(true)
}

#[tauri::command]
fn drain_native_pending_actions(app: AppHandle, state: State<'_, SharedState>) -> Result<usize, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let count = db
        .drain_native_pending_actions()
        .map_err(|e| e.to_string())?;
    drop(db);
    if count > 0 {
        emit_items_changed(&app, "native_actions");
    }
    Ok(count)
}

#[tauri::command]
async fn trigger_sync_now(app: AppHandle, state: State<'_, SharedState>) -> Result<SyncRunReport, String> {
    if state.demo_mode.load(Ordering::SeqCst) {
        return Err("Синхронизация с VPS отключена в демо-режиме".into());
    }
    let (endpoint, token, db_path, dev_id, local_blobs, local_reports, synced_shas_raw, synced_rep_raw) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let endpoint = db
            .get_setting("sync_endpoint")
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let token = db
            .get_setting("sync_token")
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let local_blobs = db.list_local_attachments_with_sha().unwrap_or_default();
        let local_reports = db.list_stats_reports(20).unwrap_or_default();
        let synced_shas_raw = db.get_setting("synced_blob_shas").ok().flatten().unwrap_or_default();
        let synced_rep_raw = db.get_setting("synced_stats_report_ids").ok().flatten().unwrap_or_default();
        (
            endpoint,
            token,
            db.db_path().to_path_buf(),
            db.device_id().to_string(),
            local_blobs,
            local_reports,
            synced_shas_raw,
            synced_rep_raw,
        )
    };
    if endpoint.is_empty() {
        return Err("URL сервера синхронизации не задан".into());
    }
    // Open a short-lived SQLite WAL connection inside async sync so the UI mutex isn't held across HTTP I/O
    let mut sync_db = Database::open(&db_path, &dev_id).map_err(|e| {
        diag::log_err("cmd.trigger_sync_now.open_db", &e);
        e.to_string()
    })?;
    if let Err(e) = sync_db.drain_native_pending_actions() {
        diag::log_err("cmd.trigger_sync_now.drain_native", &e);
    }
    let prev_remote_rt = sync_db.get_remote_focus_runtime_sync().ok().flatten();
    let mut report = run_sync_cycle(&mut sync_db, &endpoint, &token)
        .await
        .map_err(|e| {
            diag::log_err("cmd.trigger_sync_now", &e);
            e.to_string()
        })?;
    let mut post_drained = 0usize;
    if report.applied_ops > 0 {
        match sync_db.drain_native_pending_actions() {
            Ok(n) if n > 0 => {
                post_drained = n;
                match run_sync_cycle(&mut sync_db, &endpoint, &token).await {
                    Ok(rep2) => {
                        report.pushed_ops += rep2.pushed_ops;
                        report.pulled_ops += rep2.pulled_ops;
                        report.applied_ops += rep2.applied_ops;
                        report.server_seq = rep2.server_seq.max(report.server_seq);
                    }
                    Err(e) => {
                        diag::log_err("cmd.trigger_sync_now.post_sync", &e);
                    }
                }
            }
            Ok(_) => {}
            Err(e) => {
                diag::log_err("cmd.trigger_sync_now.drain_native_post", &e);
            }
        }
    }
    if post_drained > 0 {
        emit_items_changed(&app, "native_actions");
    }

    // Best-effort incremental upload of unsynced local attachment blobs and stats reports
    let mut synced_shas: std::collections::HashSet<String> =
        serde_json::from_str::<Vec<String>>(&synced_shas_raw)
            .unwrap_or_default()
            .into_iter()
            .collect();
    let mut shas_changed = false;
    for (sha, rel_path) in local_blobs {
        if synced_shas.contains(&sha) {
            continue;
        }
        let full = state.data_dir.join(&rel_path);
        if let Ok(bytes) = std::fs::read(&full) {
            match upload_blob_bytes(&endpoint, &token, &sha, bytes).await {
                Ok(()) => {
                    synced_shas.insert(sha);
                    shas_changed = true;
                }
                Err(e) => {
                    diag::log_err("sync.upload_blob_cycle", &e);
                    break;
                }
            }
        }
    }
    if shas_changed {
        let mut sorted: Vec<String> = synced_shas.into_iter().collect();
        sorted.sort();
        if let Ok(json) = serde_json::to_string(&sorted) {
            let _ = sync_db.set_setting("synced_blob_shas", &json);
        }
    }

    let mut synced_reps: std::collections::HashSet<String> =
        serde_json::from_str::<Vec<String>>(&synced_rep_raw)
            .unwrap_or_default()
            .into_iter()
            .collect();
    let mut reps_changed = false;
    for rep in local_reports {
        if synced_reps.contains(&rep.id) {
            continue;
        }
        let rec = StatsReportRecord {
            id: rep.id.clone(),
            period_key: rep.period_key,
            scope: rep.scope,
            title: rep.title,
            summary_json: rep.summary_json,
            markdown: rep.markdown,
            created_at: rep.created_at.clone(),
            updated_at: rep.created_at,
        };
        match push_stats_report_to_server(&endpoint, &token, &rec).await {
            Ok(()) => {
                synced_reps.insert(rep.id);
                reps_changed = true;
            }
            Err(e) => {
                diag::log_err("sync.push_stats_report_cycle", &e);
                break;
            }
        }
    }
    if reps_changed {
        let mut sorted: Vec<String> = synced_reps.into_iter().collect();
        sorted.sort();
        if let Ok(json) = serde_json::to_string(&sorted) {
            let _ = sync_db.set_setting("synced_stats_report_ids", &json);
        }
    }

    if report.applied_ops > 0 {
        let next_remote_rt = sync_db.get_remote_focus_runtime_sync().ok().flatten();
        let remote_rt_changed = next_remote_rt.is_some() && next_remote_rt != prev_remote_rt;
        let mut _should_restore_tunnel = false;
        // Reload synced focus_config and apply remote focus_runtime into the live FocusStateMachine (strict lock order: focus -> db).
        let updated_snap = if let (Ok(mut focus), Ok(mut db)) = (state.focus.lock(), state.db.lock()) {
            if let Ok(cfg) = db.load_focus_config() {
                focus.config = cfg.clone();
                if focus.phase == ticklite_core::FocusPhase::Idle {
                    focus.target_secs = if focus.mode == ticklite_core::FocusMode::Pomodoro {
                        cfg.pomo_minutes.max(1) * 60
                    } else {
                        0
                    };
                }
            }
            if remote_rt_changed && focus.config.sync_across_devices {
                if let Some(ref rt_payload) = next_remote_rt {
                    if rt_payload.origin_device_id != dev_id {
                        let now_ms = Utc::now().timestamp_millis();
                        _should_restore_tunnel = focus.apply_remote_runtime_sync(rt_payload, now_ms);
                        let _ = db.save_focus_runtime_state(&focus.export_runtime_state(Utc::now().timestamp()));
                    }
                }
            }
            let (tc, tm, dc, dm) = db.get_focus_totals().unwrap_or((0, 0, 0, 0));
            Some(focus.snapshot(tc, tm, dc, dm))
        } else {
            None
        };
        if let Some(snap) = updated_snap {
            runtime_engine::mark_focus_totals_dirty();
            let _ = app.emit("pomo:tick", &snap);
        }
        #[cfg(desktop)]
        desktop::mark_obsidian_prefs_dirty();
        runtime_engine::mark_remote_ai_prefs_dirty();
        emit_items_changed(&app, "sync_pull");
    }
    Ok(report)
}

// ============================================================================
// Window Groups & Mini-Dock Commands
// ============================================================================

#[tauri::command]
fn list_desktop_windows(app: AppHandle) -> Vec<DesktopWindowInfoDto> {
    #[cfg(desktop)]
    {
        desktop::enumerate_desktop_windows(&app)
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        Vec::new()
    }
}

#[tauri::command]
fn list_window_groups(state: State<'_, SharedState>) -> Result<Vec<WindowGroupDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_window_groups().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_window_groups_status(app: AppHandle, state: State<'_, SharedState>) -> Result<Vec<WindowGroupStatusDto>, String> {
    let groups = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_window_groups().map_err(|e| e.to_string())?
    };
    #[cfg(desktop)]
    {
        Ok(desktop::compute_window_groups_status(&app, &groups))
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, groups);
        Ok(Vec::new())
    }
}

#[tauri::command]
fn save_window_group(
    app: AppHandle,
    state: State<'_, SharedState>,
    group: WindowGroupDto,
) -> Result<WindowGroupDto, String> {
    let (saved, all_groups) = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let saved = diag::log_cmd_result("save_window_group", db.save_window_group(group))?;
        let all = db.list_window_groups().map_err(|e| e.to_string())?;
        (saved, all)
    };
    #[cfg(desktop)]
    desktop::sync_window_group_hotkeys(&app, &all_groups);
    #[cfg(not(desktop))]
    let _ = all_groups;
    let _ = app.emit("window_groups:changed", &saved.id);
    Ok(saved)
}

#[tauri::command]
fn reorder_window_groups(
    app: AppHandle,
    state: State<'_, SharedState>,
    ordered_ids: Vec<String>,
) -> Result<Vec<WindowGroupDto>, String> {
    let reordered = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        diag::log_cmd_result("reorder_window_groups", db.reorder_window_groups(&ordered_ids))?
    };
    let _ = app.emit("window_groups:changed", "reorder");
    Ok(reordered)
}

#[tauri::command]
fn delete_window_group(app: AppHandle, state: State<'_, SharedState>, id: String) -> Result<bool, String> {
    let (ok, all_groups) = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let ok = diag::log_cmd_result("delete_window_group", db.delete_window_group(&id))?;
        let all = db.list_window_groups().map_err(|e| e.to_string())?;
        (ok, all)
    };
    #[cfg(desktop)]
    {
        desktop::clear_last_active_group_id(Some(&id));
        desktop::sync_window_group_hotkeys(&app, &all_groups);
    }
    #[cfg(not(desktop))]
    let _ = all_groups;
    let _ = app.emit("window_groups:changed", &id);
    Ok(ok)
}

#[tauri::command]
fn capture_window_group(
    app: AppHandle,
    state: State<'_, SharedState>,
    name: String,
    include_external: bool,
    include_hwnds: Option<Vec<isize>>,
    hotkey: Option<String>,
    group_id: Option<String>,
) -> Result<WindowGroupDto, String> {
    let existing = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        if let Some(ref gid) = group_id {
            db.get_window_group(gid).map_err(|e| e.to_string())?
        } else {
            None
        }
    };
    #[cfg(desktop)]
    let captured = desktop::capture_window_group_from_desktop(
        &app,
        name,
        include_external,
        include_hwnds,
        hotkey,
        existing,
    );
    #[cfg(not(desktop))]
    let captured = {
        let _ = (include_external, include_hwnds, hotkey);
        let mut dto = existing.unwrap_or_default();
        dto.name = name;
        dto
    };

    let (saved, all_groups) = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let saved = diag::log_cmd_result("capture_window_group", db.save_window_group(captured))?;
        let all = db.list_window_groups().map_err(|e| e.to_string())?;
        (saved, all)
    };
    #[cfg(desktop)]
    desktop::sync_window_group_hotkeys(&app, &all_groups);
    #[cfg(not(desktop))]
    let _ = all_groups;
    let _ = app.emit("window_groups:changed", &saved.id);
    Ok(saved)
}

#[tauri::command]
async fn toggle_window_group(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
    caller_label: Option<String>,
    force_action: Option<String>,
) -> Result<WindowGroupStatusDto, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "toggle_window_group",
            desktop::toggle_window_group_by_id(
                &app,
                &state,
                &id,
                caller_label.as_deref(),
                force_action.as_deref(),
            ),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state, caller_label, force_action);
        Ok(WindowGroupStatusDto {
            id,
            state: "closed".into(),
            open_count: 0,
            total_count: 0,
        })
    }
}

#[tauri::command]
async fn minimize_all_window_groups(
    app: AppHandle,
    state: State<'_, SharedState>,
) -> Result<usize, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "minimize_all_window_groups",
            desktop::minimize_all_window_groups(&app, &state),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state);
        Ok(0)
    }
}

#[tauri::command]
async fn close_all_windows_except_main(
    app: AppHandle,
    state: State<'_, SharedState>,
    minimize_only: Option<bool>,
) -> Result<usize, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "close_all_windows_except_main",
            desktop::close_all_windows_except_main(&app, &state, minimize_only.unwrap_or(false)),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, state, minimize_only);
        Ok(0)
    }
}

#[tauri::command]
fn update_window_group_layout(
    app: AppHandle,
    state: State<'_, SharedState>,
    id: String,
) -> Result<WindowGroupDto, String> {
    let cur = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_window_group(&id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Группа не найдена: {id}"))?
    };
    #[cfg(desktop)]
    let updated = desktop::refresh_group_layout_from_desktop(&app, cur);
    #[cfg(not(desktop))]
    let updated = cur;

    let saved = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        diag::log_cmd_result("update_window_group_layout", db.save_window_group(updated))?
    };
    let _ = app.emit("window_groups:changed", &saved.id);
    Ok(saved)
}

#[tauri::command]
async fn pick_window_for_group(
    app: AppHandle,
    _state: State<'_, SharedState>,
    group_id: String,
) -> Result<Option<ticklite_core::WindowGroupMemberDto>, String> {
    #[cfg(desktop)]
    {
        let app_cl = app.clone();
        let state_ref = app.clone();
        let res = tokio::task::spawn_blocking(move || {
            let st = state_ref.state::<SharedState>();
            desktop::pick_window_for_group_blocking(&app_cl, &st, &group_id)
        })
        .await
        .map_err(|e| e.to_string())?;
        diag::log_cmd_result("pick_window_for_group", res)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, _state, group_id);
        Ok(None)
    }
}

#[tauri::command]
async fn open_window_group_editor(app: AppHandle, group_id: Option<String>) -> Result<String, String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "open_window_group_editor",
            desktop::open_window_group_editor_win(&app, group_id),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, group_id);
        Err("Unavailable on mobile".into())
    }
}

#[tauri::command]
async fn resize_window_dock(app: AppHandle, width: f64, height: f64) -> Result<(), String> {
    #[cfg(desktop)]
    {
        diag::log_cmd_result(
            "resize_window_dock",
            desktop::resize_window_dock(&app, width, height),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, width, height);
        Ok(())
    }
}

#[tauri::command]
fn save_window_dock_pos(app: AppHandle, state: State<'_, SharedState>, x: i32, y: i32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let (cx, cy) = {
        let win_opt = app.get_webview_window("window_dock");
        let (w, h) = win_opt
            .as_ref()
            .and_then(|win| win.outer_size().ok().map(|s| (s.width.max(90), s.height.max(30))))
            .unwrap_or((280, 36));
        let (clamped_x, clamped_y) = desktop::clamp_rect_to_work_area(x, y, w, h);
        if let Some(win) = win_opt {
            if (clamped_x - x).abs() > 1 || (clamped_y - y).abs() > 1 {
                let _ = win.set_position(tauri::PhysicalPosition::new(clamped_x, clamped_y));
            }
        }
        (clamped_x, clamped_y)
    };
    #[cfg(not(target_os = "windows"))]
    let (cx, cy) = (x, y);
    let _ = &app;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.set_setting("window_dock_pos", &format!("{cx},{cy}"))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_window_dock_visible(app: AppHandle, state: State<'_, SharedState>, visible: bool) -> Result<(), String> {
    let pos: Option<(i32, i32)> = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let mut prefs = db.get_app_prefs().unwrap_or_default();
        prefs.show_window_dock = visible;
        db.save_app_prefs(&prefs).map_err(|e| e.to_string())?;
        db.get_setting("window_dock_pos")
            .ok()
            .flatten()
            .and_then(|s| s.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
    };
    #[cfg(desktop)]
    desktop::sync_window_dock_visibility(&app, visible, pos);
    #[cfg(not(desktop))]
    let _ = pos;
    emit_items_changed(&app, "prefs");
    Ok(())
}

// ============================================================================
// Telegram Bot & Full Importers Commands
// ============================================================================

#[tauri::command]
fn get_telegram_prefs(state: State<'_, SharedState>) -> Result<TelegramPrefsDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_telegram_prefs().map_err(|e| e.to_string())
}

#[tauri::command]
fn save_telegram_prefs(state: State<'_, SharedState>, prefs: TelegramPrefsDto) -> Result<TelegramPrefsDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.save_telegram_prefs(&prefs).map_err(|e| e.to_string())?;
    Ok(prefs)
}

#[tauri::command]
async fn test_telegram_notification(
    state: State<'_, SharedState>,
    prefs: Option<TelegramPrefsDto>,
) -> Result<TelegramSendResultDto, String> {
    let cfg = match prefs {
        Some(p) => p,
        None => {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            db.get_telegram_prefs().map_err(|e| e.to_string())?
        }
    };
    let ctx = TelegramEventContext {
        event_key: "pomo_start".into(),
        emoji: "🍅".into(),
        event_label: "Тест уведомления (Фокус запущен)".into(),
        task: "Тестовая задача TickLite".into(),
        duration: "25 мин".into(),
        time: Local::now().format("%H:%M").to_string(),
        list: "Входящие".into(),
        due: Local::now().format("%d.%m 18:00").to_string(),
        cycle: 1,
        today_pomo: 1,
    };
    let html = render_telegram_message(&cfg, &ctx);
    Ok(send_telegram_message(&cfg, &html).await)
}

#[tauri::command]
fn detect_local_telegram_config() -> Option<(String, String)> {
    detect_local_bridge_telegram_creds()
}

#[tauri::command]
fn detect_ticktick_desktop_db() -> Option<String> {
    Database::detect_ticktick_desktop_db().map(|p| p.display().to_string())
}

#[tauri::command]
async fn import_ticktick_desktop_db(
    app: AppHandle,
    state: State<'_, SharedState>,
    db_path: Option<String>,
) -> Result<ImportSummary, String> {
    let target = db_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(Database::detect_ticktick_desktop_db)
        .ok_or_else(|| "Локальная база TickTick.db не найдена. Укажите путь вручную.".to_string())?;

    let (local_db_path, dev_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string())
    };
    let summary = tokio::task::spawn_blocking(move || -> anyhow::Result<ImportSummary> {
        let mut wdb = Database::open(&local_db_path, &dev_id)?;
        wdb.import_ticktick_desktop_db(&target)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| {
        diag::log_err("cmd.import_ticktick_desktop_db", &e);
        e.to_string()
    })?;
    emit_items_changed(&app, "import");
    Ok(summary)
}

#[tauri::command]
async fn import_ticktick_csv(
    app: AppHandle,
    state: State<'_, SharedState>,
    csv_path: String,
    merge_preserve_rich: Option<bool>,
) -> Result<ImportSummary, String> {
    let (local_db_path, dev_id, data_dir) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (db.db_path().to_path_buf(), db.device_id().to_string(), state.data_dir.clone())
    };
    let effective_path = if csv_path.starts_with("content://") || csv_path.starts_with("file://") {
        let bytes = read_path_or_uri_bytes(&app, &csv_path)?;
        let tmp = data_dir.join("tmp_import_ticktick.csv");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        tmp.display().to_string()
    } else {
        csv_path
    };
    let cleanup_tmp = effective_path.ends_with("tmp_import_ticktick.csv");
    let merge = merge_preserve_rich.unwrap_or(true);
    let summary = tokio::task::spawn_blocking(move || -> anyhow::Result<ImportSummary> {
        let mut wdb = Database::open(&local_db_path, &dev_id)?;
        let res = wdb.import_ticktick_csv(&effective_path, merge);
        if cleanup_tmp {
            let _ = std::fs::remove_file(&effective_path);
        }
        res
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| {
        diag::log_err("cmd.import_ticktick_csv", &e);
        e.to_string()
    })?;
    emit_items_changed(&app, "import");
    Ok(summary)
}

// ============================================================================
// AI Agent (`BL-025`), Entity AI Shield & App Lock (`BL-031`) Commands
// ============================================================================

#[tauri::command]
fn set_entity_ai_protected(
    app: AppHandle,
    state: State<'_, SharedState>,
    entity_type: String,
    uid: String,
    protected: bool,
) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let ok = db
        .set_entity_ai_protected(&entity_type, &uid, protected)
        .map_err(|e| e.to_string())?;
    emit_items_changed(&app, &uid);
    Ok(ok)
}

#[tauri::command]
fn set_app_lock_pin(app: AppHandle, state: State<'_, SharedState>, pin: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let enabled = db.set_app_lock_pin(&pin).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "prefs");
    Ok(enabled)
}

#[tauri::command]
fn has_app_lock_pin(state: State<'_, SharedState>) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.has_app_lock_pin().map_err(|e| e.to_string())
}

#[tauri::command]
fn verify_app_lock_pin(state: State<'_, SharedState>, pin: String) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.verify_app_lock_pin(&pin).map_err(|e| e.to_string())
}

#[tauri::command]
async fn ai_remote_worker_status(
    state: State<'_, SharedState>,
) -> Result<AiWorkerStatusResp, String> {
    let (endpoint, token) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let ep = db
            .get_setting("sync_endpoint")
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        let tk = db
            .get_setting("sync_token")
            .map_err(|e| e.to_string())?
            .unwrap_or_default();
        (ep.trim().to_string(), tk.trim().to_string())
    };
    if endpoint.is_empty() || token.is_empty() {
        return Ok(AiWorkerStatusResp::default());
    }
    get_ai_worker_status(&endpoint, &token)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ai_list_models(
    state: State<'_, SharedState>,
    provider_kind: String,
    api_base_url: Option<String>,
    api_key: Option<String>,
) -> Result<AiModelsDiscoveryDto, String> {
    if provider_kind == "desktop_relay" {
        let (endpoint, token) = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            let ep = db
                .get_setting("sync_endpoint")
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            let tk = db
                .get_setting("sync_token")
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            (ep.trim().to_string(), tk.trim().to_string())
        };
        if endpoint.is_empty() || token.is_empty() {
            return Ok(AiModelsDiscoveryDto {
                agy_detected: false,
                agy_path: None,
                claude_detected: false,
                claude_path: None,
                provider_kind: "desktop_relay".into(),
                models: Vec::new(),
                warning: Some(
                    "Сначала настройте синхронизацию с VPS в Настройках, чтобы подключиться к AI CLI на ПК."
                        .into(),
                ),
            });
        }
        match get_ai_worker_status(&endpoint, &token).await {
            Ok(st) if st.online => {
                let mut models: Vec<ticklite_core::AiModelDto> = st
                    .models_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_default();
                let worker_provider = st.provider_kind.clone().unwrap_or_default();
                for m in &mut models {
                    m.provider = "desktop_relay".into();
                }
                if models.is_empty() {
                    if let Some(mid) = st.model_id.as_deref().filter(|s| !s.trim().is_empty()) {
                        models.push(ticklite_core::AiModelDto {
                            id: mid.to_string(),
                            label: mid.to_string(),
                            provider: "desktop_relay".into(),
                            supports_effort: true,
                        });
                    }
                }
                return Ok(AiModelsDiscoveryDto {
                    agy_detected: worker_provider == "agy_cli",
                    agy_path: st.device_name.clone(),
                    claude_detected: worker_provider == "claude_code",
                    claude_path: st.device_name,
                    provider_kind: "desktop_relay".into(),
                    models,
                    warning: None,
                });
            }
            Ok(_) => {
                return Ok(AiModelsDiscoveryDto {
                    agy_detected: false,
                    agy_path: None,
                    claude_detected: false,
                    claude_path: None,
                    provider_kind: "desktop_relay".into(),
                    models: Vec::new(),
                    warning: Some(
                        "ПК сейчас оффлайн. Запустите TickLite на ПК с включённым «Удалённым AI-релеем» или выберите HTTP API."
                            .into(),
                    ),
                });
            }
            Err(e) => {
                return Ok(AiModelsDiscoveryDto {
                    agy_detected: false,
                    agy_path: None,
                    claude_detected: false,
                    claude_path: None,
                    provider_kind: "desktop_relay".into(),
                    models: Vec::new(),
                    warning: Some(format!("Не удалось проверить статус ПК через VPS: {e}")),
                });
            }
        }
    }
    Ok(ai_runner::discover_models(
        &provider_kind,
        api_base_url.as_deref(),
        api_key.as_deref(),
    )
    .await)
}

#[tauri::command]
fn ai_register_mcp(state: State<'_, SharedState>) -> Result<String, String> {
    let prefs = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_app_prefs().map_err(|e| e.to_string())?
    };
    let port = if prefs.mcp.port == 0 { 38451 } else { prefs.mcp.port };
    let url = format!("http://127.0.0.1:{port}/mcp");
    let tok = if prefs.mcp.bearer_token.trim().is_empty() {
        None
    } else {
        Some(prefs.mcp.bearer_token.clone())
    };
    #[cfg(desktop)]
    {
        ai_runner::register_mcp_in_agy(&url, tok.as_deref())
    }
    #[cfg(not(desktop))]
    {
        let _ = (url, tok);
        Err("Доступно только в desktop-версии".into())
    }
}

#[tauri::command]
fn ai_register_claude_mcp(state: State<'_, SharedState>) -> Result<String, String> {
    let prefs = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_app_prefs().map_err(|e| e.to_string())?
    };
    let port = if prefs.mcp.port == 0 { 38451 } else { prefs.mcp.port };
    let url = format!("http://127.0.0.1:{port}/mcp");
    let tok = if prefs.mcp.bearer_token.trim().is_empty() {
        None
    } else {
        Some(prefs.mcp.bearer_token.clone())
    };
    #[cfg(desktop)]
    {
        ai_runner::register_mcp_in_claude(&url, tok.as_deref())
    }
    #[cfg(not(desktop))]
    {
        let _ = (url, tok);
        Err("Доступно только в desktop-версии".into())
    }
}

#[tauri::command]
async fn ai_propose_changes(
    app: AppHandle,
    state: State<'_, SharedState>,
    scope: String,
    scope_id: Option<String>,
    prompt: String,
    session_id: Option<String>,
    override_model: Option<String>,
    override_effort: Option<String>,
    run_id: Option<String>,
) -> Result<AiProposalResponseDto, String> {
    let run_id = run_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 96 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .unwrap_or_else(|| format!("ai_{}", uuid::Uuid::now_v7().simple()));
    let (mut ai_prefs, prompt_text, schema, est_input_tokens, ctx_val, sync_ep, sync_tok, dev_id, db_path) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let app_prefs = db.get_app_prefs().map_err(|e| e.to_string())?;
        let mut p = app_prefs.ai.clone();
        if let Some(m) = override_model.filter(|s| !s.trim().is_empty()) {
            p.model_id = m;
        }
        if let Some(ef) = override_effort.filter(|s| !s.trim().is_empty()) {
            p.effort = ef;
        }
        let ctx = build_context_payload(&db, &scope, scope_id.as_deref(), p.exclude_protected, 50)
            .map_err(|e| e.to_string())?;
        let full_prompt = build_agent_prompt_with_jedi(
            &prompt,
            &ctx,
            Some(p.custom_system_prompt.as_str()),
            &app_prefs.jedi_mode,
            &scope,
        );
        let schema = build_changeset_json_schema();
        let est_tokens = estimate_tokens(&full_prompt) + estimate_tokens(&schema.to_string());
        let ep = db
            .get_setting("sync_endpoint")
            .ok()
            .flatten()
            .unwrap_or_default()
            .trim()
            .to_string();
        let tok = db
            .get_setting("sync_token")
            .ok()
            .flatten()
            .unwrap_or_default()
            .trim()
            .to_string();
        (
            p,
            full_prompt,
            schema,
            est_tokens,
            ctx,
            ep,
            tok,
            db.device_id().to_string(),
            db.db_path().to_path_buf(),
        )
    };
    if ai_prefs.model_id.trim().is_empty() && ai_prefs.provider_kind != "desktop_relay" {
        ai_prefs.model_id = "gemini-4-neon-high".into();
    }

    let _ = session_id;

    let use_remote_relay = if cfg!(not(desktop)) {
        ai_prefs.provider_kind == "desktop_relay"
            || (matches!(
                ai_prefs.provider_kind.as_str(),
                "agy_cli" | "claude_code" | "custom_cli"
            ) && !sync_ep.is_empty()
                && !sync_tok.is_empty())
    } else {
        ai_prefs.provider_kind == "desktop_relay"
    };

    if use_remote_relay {
        if state.demo_mode.load(Ordering::SeqCst) {
            return Err("Удалённый AI-релей отключён в демо-режиме (изолированные данные).".into());
        }
        if sync_ep.is_empty() || sync_tok.is_empty() {
            return Err(
                "Для удалённого запуска AI на ПК сначала настройте синхронизацию VPS в Настройках."
                    .into(),
            );
        }
        let status = get_ai_worker_status(&sync_ep, &sync_tok)
            .await
            .map_err(|e| format!("Не удалось связаться с VPS релеем: {e}"))?;
        if !status.online {
            return Err(
                "ПК сейчас оффлайн. Запустите TickLite на ПК с включённым «Удалённым AI-релеем» или выберите HTTP API."
                    .into(),
            );
        }
        let _ = app.emit(
            "ai:progress",
            serde_json::json!({
                "run_id": run_id,
                "line": format!(
                    "Отправка задачи на ПК ({})...",
                    status.device_name.as_deref().unwrap_or("Desktop PC")
                ),
                "kind": "remote",
            }),
        );
        // Best-effort push of pending local mutations so Desktop sees fresh state.
        if let Ok(mut sync_db) = Database::open(&db_path, &dev_id) {
            let _ = run_sync_cycle(&mut sync_db, &sync_ep, &sync_tok).await;
        }
        let model_opt = if ai_prefs.model_id.trim().is_empty() {
            None
        } else {
            Some(ai_prefs.model_id.clone())
        };
        let effort_opt = if ai_prefs.effort.trim().is_empty() {
            None
        } else {
            Some(ai_prefs.effort.clone())
        };
        let sys_opt = if ai_prefs.custom_system_prompt.trim().is_empty() {
            None
        } else {
            Some(ai_prefs.custom_system_prompt.clone())
        };
        let fallback_str = serde_json::to_string(&ctx_val).ok();
        let scope_saved = scope.clone();
        let scope_id_saved = scope_id.clone();
        let req = CreateRemoteAiJobReq {
            job_id: Some(run_id.clone()),
            requester_device_id: dev_id,
            scope,
            scope_id,
            prompt: prompt.clone(),
            model_id: model_opt,
            effort: effort_opt,
            exclude_protected: ai_prefs.exclude_protected,
            custom_system_prompt: sys_opt,
            context_fallback_json: fallback_str,
        };
        create_remote_ai_job(&sync_ep, &sync_tok, &req)
            .await
            .map_err(|e| {
                let msg = format!("Не удалось поставить AI-задачу в очередь VPS: {e}");
                diag::log_err("cmd.ai_propose_changes.remote_create", &msg);
                msg
            })?;

        let started = std::time::Instant::now();
        let mut seen_count: usize = 0;
        let mut last_line_seen = String::new();
        loop {
            if started.elapsed() >= std::time::Duration::from_secs(185) {
                let _ = cancel_remote_ai_job(&sync_ep, &sync_tok, &run_id).await;
                let msg = "Превышено время ожидания ответа от ПК (185 с).".to_string();
                if let Ok(mut db) = state.db.lock() {
                    let _ = record_failed_agent_run(
                        &mut db,
                        &run_id,
                        "desktop_relay",
                        &ai_prefs.model_id,
                        &prompt,
                        &msg,
                        None,
                    );
                }
                return Err(msg);
            }
            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            let Ok(job) = get_remote_ai_job(&sync_ep, &sync_tok, &run_id).await else {
                continue;
            };
            if job.progress_lines.len() > seen_count {
                for line in &job.progress_lines[seen_count..] {
                    let _ = app.emit(
                        "ai:progress",
                        serde_json::json!({
                            "run_id": run_id,
                            "line": line,
                            "kind": "remote",
                        }),
                    );
                    last_line_seen = line.clone();
                }
                seen_count = job.progress_lines.len();
            } else if let Some(tail) = job.progress_lines.last() {
                if *tail != last_line_seen {
                    let _ = app.emit(
                        "ai:progress",
                        serde_json::json!({
                            "run_id": run_id,
                            "line": tail,
                            "kind": "remote",
                        }),
                    );
                    last_line_seen = tail.clone();
                    seen_count = job.progress_lines.len();
                }
            }
            match job.status.as_str() {
                "completed" => {
                    let raw_res = job
                        .result_json
                        .ok_or_else(|| "Пустой ответ от удалённого ПК-воркера.".to_string())?;
                    let mut resp: AiProposalResponseDto = serde_json::from_str(&raw_res)
                        .map_err(|e| format!("Некорректный JSON-ответ от ПК: {e}"))?;
                    resp.run_id = run_id;
                    let diff = {
                        let mut db = state.db.lock().map_err(|e| e.to_string())?;
                        let d = preview_changeset(&db, &resp.changeset).map_err(|e| e.to_string())?;
                        let _ = record_proposed_agent_run(
                            &mut db,
                            &resp.run_id,
                            &resp.provider,
                            &resp.model_id,
                            resp.session_id.as_deref(),
                            &scope_saved,
                            scope_id_saved.as_deref(),
                            &prompt,
                            &resp.changeset,
                            &d,
                            resp.est_input_tokens,
                            None,
                        );
                        d
                    };
                    resp.diff = diff;
                    let _ = app.emit(
                        "ai:proposal_ready",
                        serde_json::json!({
                            "run_id": resp.run_id,
                            "summary": resp.changeset.summary,
                            "ops_count": resp.changeset.ops.len(),
                            "scope": scope_saved,
                        }),
                    );
                    return Ok(resp);
                }
                "failed" => {
                    let msg = job
                        .error
                        .unwrap_or_else(|| "Ошибка выполнения AI-агента на ПК.".into());
                    diag::log_err("cmd.ai_propose_changes.remote_failed", &msg);
                    if let Ok(mut db) = state.db.lock() {
                        let _ = record_failed_agent_run(
                            &mut db,
                            &run_id,
                            "desktop_relay",
                            &ai_prefs.model_id,
                            &prompt,
                            &msg,
                            None,
                        );
                    }
                    return Err(msg);
                }
                "cancelled" => {
                    return Err("Запрос AI отменён.".into());
                }
                _ => {}
            }
        }
    }

    let res = ai_runner::run_ai_proposal(
        &app,
        &ai_prefs,
        &run_id,
        &prompt_text,
        &schema,
        None,
    )
    .await;
    match res {
        Ok((raw_output, next_sid, changeset)) => {
            let diff = {
                let mut db = state.db.lock().map_err(|e| e.to_string())?;
                let d = preview_changeset(&db, &changeset).map_err(|e| e.to_string())?;
                let _ = record_proposed_agent_run(
                    &mut db,
                    &run_id,
                    &ai_prefs.provider_kind,
                    &ai_prefs.model_id,
                    next_sid.as_deref(),
                    &scope,
                    scope_id.as_deref(),
                    &prompt,
                    &changeset,
                    &d,
                    est_input_tokens,
                    None,
                );
                d
            };
            let _ = app.emit(
                "ai:proposal_ready",
                serde_json::json!({
                    "run_id": run_id,
                    "summary": changeset.summary,
                    "ops_count": changeset.ops.len(),
                    "scope": scope,
                }),
            );
            Ok(AiProposalResponseDto {
                run_id,
                provider: ai_prefs.provider_kind,
                model_id: ai_prefs.model_id,
                session_id: next_sid,
                changeset,
                diff,
                raw_output,
                est_input_tokens,
            })
        }
        Err(err_msg) => {
            diag::log_err("cmd.ai_propose_changes", &err_msg);
            if let Ok(mut db) = state.db.lock() {
                let _ = record_failed_agent_run(
                    &mut db,
                    &run_id,
                    &ai_prefs.provider_kind,
                    &ai_prefs.model_id,
                    &prompt,
                    &err_msg,
                    None,
                );
            }
            Err(err_msg)
        }
    }
}

#[tauri::command]
fn ai_apply_proposal(
    app: AppHandle,
    state: State<'_, SharedState>,
    run_id: Option<String>,
    provider: String,
    model_id: String,
    session_id: Option<String>,
    prompt: String,
    changeset: AiChangeSetDto,
) -> Result<AiApplyResultDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = apply_changeset(
        &mut db,
        run_id.as_deref(),
        &provider,
        &model_id,
        session_id.as_deref(),
        &prompt,
        &changeset,
    )
    .map_err(|e| {
        diag::log_err("cmd.ai_apply_proposal", &e);
        e.to_string()
    })?;
    emit_items_changed(&app, "ai_apply");
    Ok(res)
}

#[tauri::command]
fn ai_rollback_run(
    app: AppHandle,
    state: State<'_, SharedState>,
    run_id: String,
) -> Result<AiApplyResultDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = rollback_agent_run(&mut db, &run_id).map_err(|e| e.to_string())?;
    emit_items_changed(&app, "ai_rollback");
    Ok(res)
}

#[tauri::command]
fn ai_list_runs(state: State<'_, SharedState>, limit: Option<usize>) -> Result<Vec<AiRunRecordDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let default_lim = db
        .get_app_prefs()
        .map(|p| p.ai.history_limit)
        .unwrap_or(20)
        .clamp(5, 200);
    list_agent_runs(&db, limit.unwrap_or(default_lim)).map_err(|e| e.to_string())
}

#[tauri::command]
fn ai_dismiss_run(state: State<'_, SharedState>, run_id: String) -> Result<bool, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    dismiss_agent_run(&mut db, &run_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn ai_cancel_run(state: State<'_, SharedState>, run_id: String) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        let cancelled = ai_runner::cancel_ai_run(&run_id)?;
        if cancelled {
            return Ok(true);
        }
        let (ep, tok) = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            let e = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
            let t = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
            (e.trim().to_string(), t.trim().to_string())
        };
        if !ep.is_empty() && !tok.is_empty() {
            let _ = cancel_remote_ai_job(&ep, &tok, &run_id).await;
            return Ok(true);
        }
        Ok(false)
    }
    #[cfg(not(desktop))]
    {
        let (ep, tok) = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            let e = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
            let t = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
            (e.trim().to_string(), t.trim().to_string())
        };
        if ep.is_empty() || tok.is_empty() {
            return Ok(false);
        }
        match cancel_remote_ai_job(&ep, &tok, &run_id).await {
            Ok(()) => Ok(true),
            Err(e) => {
                diag::log_err("cmd.ai_cancel_run.remote", &e);
                Ok(false)
            }
        }
    }
}

#[tauri::command]
fn ai_launch_tui(
    state: State<'_, SharedState>,
    item_uid: Option<String>,
    initial_prompt: Option<String>,
    working_dir: Option<String>,
) -> Result<String, String> {
    let (ai_prefs, session_id) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let prefs = db.get_app_prefs().map_err(|e| e.to_string())?;
        let sid = item_uid
            .as_deref()
            .and_then(|u| db.get_item_detail(u).ok().flatten())
            .and_then(|d| d.ai_session_id);
        (prefs.ai, sid)
    };
    #[cfg(desktop)]
    {
        ai_runner::launch_tui_session(
            &ai_prefs,
            session_id.as_deref(),
            initial_prompt.as_deref(),
            working_dir.as_deref(),
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (ai_prefs, session_id, initial_prompt, working_dir);
        Err("TUI доступен только в desktop-версии".into())
    }
}

#[tauri::command]
fn get_demo_mode_status(state: State<'_, SharedState>) -> Result<DemoModeStatusDto, String> {
    let active = state.demo_mode.load(Ordering::SeqCst);
    let db_path = state
        .db
        .lock()
        .map(|d| d.db_path().display().to_string())
        .unwrap_or_default();
    Ok(DemoModeStatusDto { active, db_path })
}

#[tauri::command]
fn toggle_demo_mode(
    app: AppHandle,
    state: State<'_, SharedState>,
    enable: bool,
) -> Result<DemoModeStatusDto, String> {
    let target_path = if enable {
        state.data_dir.join("ticklite-demo.db")
    } else {
        state.personal_db_path.clone()
    };
    let mut next_db = Database::open(&target_path, "auto").map_err(|e| e.to_string())?;
    if enable {
        let item_cnt: i64 = next_db
            .conn()
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
            .unwrap_or(0);
        if item_cnt == 0 {
            next_db.seed_demo_database().map_err(|e| e.to_string())?;
        }
    } else {
        next_db.ensure_default_inbox().map_err(|e| e.to_string())?;
    }
    let focus_cfg = next_db.load_focus_config().unwrap_or_default();
    {
        let mut db_guard = state.db.lock().map_err(|e| e.to_string())?;
        *db_guard = next_db;
    }
    {
        let mut focus_guard = state.focus.lock().map_err(|e| e.to_string())?;
        *focus_guard = FocusStateMachine::new(focus_cfg);
    }
    state.demo_mode.store(enable, Ordering::SeqCst);
    #[cfg(desktop)]
    desktop::mark_obsidian_prefs_dirty();
    runtime_engine::mark_focus_totals_dirty();
    runtime_engine::mark_remote_ai_prefs_dirty();
    emit_items_changed(&app, "demo_mode");
    let _ = app.emit("demo:changed", enable);
    Ok(DemoModeStatusDto {
        active: enable,
        db_path: target_path.display().to_string(),
    })
}

#[tauri::command]
fn reset_demo_mode(app: AppHandle, state: State<'_, SharedState>) -> Result<bool, String> {
    let demo_path = state.data_dir.join("ticklite-demo.db");
    let mut demo_db = Database::open(&demo_path, "auto").map_err(|e| e.to_string())?;
    demo_db.seed_demo_database().map_err(|e| e.to_string())?;
    if state.demo_mode.load(Ordering::SeqCst) {
        let focus_cfg = demo_db.load_focus_config().unwrap_or_default();
        let mut db_guard = state.db.lock().map_err(|e| e.to_string())?;
        *db_guard = demo_db;
        let mut focus_guard = state.focus.lock().map_err(|e| e.to_string())?;
        *focus_guard = FocusStateMachine::new(focus_cfg);
        #[cfg(desktop)]
        desktop::mark_obsidian_prefs_dirty();
        runtime_engine::mark_focus_totals_dirty();
        runtime_engine::mark_remote_ai_prefs_dirty();
        emit_items_changed(&app, "demo_reset");
    }
    Ok(true)
}

#[tauri::command]
fn move_item_jedi_box(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    target_box: String,
    defer_until_ms: Option<i64>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = diag::log_cmd_result(
        "move_item_jedi_box",
        db.move_item_jedi_box(&uid, &target_box, defer_until_ms, None),
    )?;
    drop(db);
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn set_item_jedi_flags(
    app: AppHandle,
    state: State<'_, SharedState>,
    uid: String,
    jedi_box: Option<String>,
    clear_jedi_box: Option<bool>,
    is_green: Option<bool>,
    is_project: Option<bool>,
    defer_until_ms: Option<i64>,
    clear_defer_until: Option<bool>,
    repeat_mode: Option<String>,
    mark_rephrased: Option<bool>,
) -> Result<Option<ItemDetailDto>, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let jb = if clear_jedi_box == Some(true) {
        Some(None)
    } else {
        jedi_box.as_deref().map(|s| if s.trim().is_empty() || s == "auto" { None } else { Some(s) })
    };
    let du = if clear_defer_until == Some(true) {
        Some(None)
    } else {
        defer_until_ms.map(Some)
    };
    let res = diag::log_cmd_result(
        "set_item_jedi_flags",
        db.set_item_jedi_fields(
            &uid,
            jb,
            is_green,
            is_project,
            du,
            repeat_mode.as_deref(),
            mark_rephrased.unwrap_or(false),
        ),
    )?;
    drop(db);
    emit_items_changed(&app, &uid);
    Ok(res)
}

#[tauri::command]
fn get_jedi_metrics_cmd(state: State<'_, SharedState>) -> Result<JediMetricsDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    compute_jedi_metrics(&db, None).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_jedi_reflection_cmd(
    state: State<'_, SharedState>,
    day_key: Option<String>,
) -> Result<JediDailyReflectionDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.get_jedi_reflection(day_key.as_deref().unwrap_or(""))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_jedi_reflections_cmd(
    state: State<'_, SharedState>,
    limit: Option<usize>,
) -> Result<Vec<JediDailyReflectionDto>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_jedi_reflections(limit.unwrap_or(14))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn save_jedi_reflection_cmd(
    state: State<'_, SharedState>,
    input: JediDailyReflectionDto,
) -> Result<JediDailyReflectionDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    db.save_jedi_reflection(&input).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_jedi_library_cmd(lang: Option<String>) -> JediLibraryDto {
    get_jedi_library(lang.as_deref().unwrap_or("ru"))
}

#[tauri::command]
fn install_jedi_templates_cmd(
    app: AppHandle,
    state: State<'_, SharedState>,
    lang: Option<String>,
) -> Result<usize, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let eff_lang = lang.unwrap_or_else(|| {
        db.get_app_prefs()
            .map(|p| p.language)
            .unwrap_or_else(|_| "ru".into())
    });
    let cnt = install_jedi_templates(&mut db, &eff_lang).map_err(|e| e.to_string())?;
    drop(db);
    emit_items_changed(&app, "jedi_templates");
    Ok(cnt)
}

#[tauri::command]
fn detect_jedi_migration_hint_cmd(
    state: State<'_, SharedState>,
) -> Result<JediMigrationHintDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    detect_jedi_migration_hint(&db).map_err(|e| e.to_string())
}

#[tauri::command]
fn apply_jedi_migration_hint_cmd(
    app: AppHandle,
    state: State<'_, SharedState>,
    apply_lists: bool,
    migrate_green_tag: bool,
) -> Result<JediMigrationApplyResultDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = apply_jedi_migration_hint(&mut db, apply_lists, migrate_green_tag)
        .map_err(|e| e.to_string())?;
    drop(db);
    emit_items_changed(&app, "jedi_migration");
    Ok(res)
}

#[tauri::command]
fn get_jedi_today_anchor_cmd(
    state: State<'_, SharedState>,
    limit: Option<usize>,
) -> Result<JediTodayAnchorDto, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    get_jedi_today_anchor(&db, limit.unwrap_or(3), None).map_err(|e| e.to_string())
}

#[tauri::command]
fn create_waiting_followup_task_cmd(
    app: AppHandle,
    state: State<'_, SharedState>,
    source_uid: String,
) -> Result<ItemDetailDto, String> {
    let mut db = state.db.lock().map_err(|e| e.to_string())?;
    let res = db
        .create_waiting_followup_task(&source_uid, None)
        .map_err(|e| e.to_string())?;
    drop(db);
    emit_items_changed(&app, &res.uid);
    Ok(res)
}

#[tauri::command]
fn start_jedi_timer_cmd(
    app: AppHandle,
    state: State<'_, SharedState>,
    kind: String,
    item_uid: Option<String>,
    item_title: Option<String>,
    duration_secs: Option<u32>,
) -> Result<JediTimerSnapshotDto, String> {
    let now_ms = Utc::now().timestamp_millis();
    let mut jt = state.jedi_timer.lock().map_err(|e| e.to_string())?;
    let snap = jt.start(&kind, item_uid, item_title, duration_secs, now_ms);
    let _ = app.emit("jedi:timer_tick", &snap);
    Ok(snap)
}

#[tauri::command]
fn stop_jedi_timer_cmd(app: AppHandle, state: State<'_, SharedState>) -> Result<bool, String> {
    let mut jt = state.jedi_timer.lock().map_err(|e| e.to_string())?;
    jt.stop();
    let _ = app.emit("jedi:timer_stopped", serde_json::json!({}));
    Ok(true)
}

#[tauri::command]
fn get_jedi_timer_cmd(state: State<'_, SharedState>) -> Result<Option<JediTimerSnapshotDto>, String> {
    let jt = state.jedi_timer.lock().map_err(|e| e.to_string())?;
    Ok(jt.snapshot())
}

#[tauri::command]
fn get_pending_pomodoro_summary_cmd(
    state: State<'_, SharedState>,
) -> Result<Option<PendingPomodoroSummaryDto>, String> {
    let now_ms = Utc::now().timestamp_millis();
    let mut ps = state.pending_summary.lock().map_err(|e| e.to_string())?;
    if let Some(ref s) = *ps {
        if !is_pending_summary_valid(s, now_ms) {
            *ps = None;
        }
    }
    Ok(ps.clone())
}

#[tauri::command]
fn dismiss_pending_pomodoro_summary_cmd(state: State<'_, SharedState>) -> Result<bool, String> {
    let mut ps = state.pending_summary.lock().map_err(|e| e.to_string())?;
    *ps = None;
    Ok(true)
}

#[tauri::command]
fn apply_jedi_review_2windows_cmd(app: AppHandle) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        desktop::apply_jedi_review_2windows(&app)
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        Ok(false)
    }
}

#[tauri::command]
async fn get_jedi_gmail_mail_days_cmd(
    state: State<'_, SharedState>,
    force_refresh: Option<bool>,
) -> Result<GmailMailDaysDto, String> {
    const CACHE_KEY: &str = "jedi_gmail_maildays_cache";
    const CACHE_TTL_MS: i64 = 30 * 60 * 1000;
    let force = force_refresh.unwrap_or(false);
    let now_ms = Utc::now().timestamp_millis();

    let (conn_opt, cached_opt) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let secrets = db
            .list_integrations()
            .unwrap_or_default()
            .into_iter()
            .find(|c| c.provider == "gmail" && c.enabled)
            .and_then(|c| db.get_integration_secret(&c.id).ok().flatten());
        let cached: Option<GmailMailDaysDto> = db
            .get_setting(CACHE_KEY)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok());
        (secrets, cached)
    };

    let Some(mut conn) = conn_opt else {
        return Ok(GmailMailDaysDto {
            connected: false,
            ..Default::default()
        });
    };

    if !force {
        if let Some(c) = cached_opt.clone() {
            if c.connected && now_ms.saturating_sub(c.fetched_at_ms) < CACHE_TTL_MS {
                return Ok(c);
            }
        }
    }

    let now_secs = Utc::now().timestamp();
    let needs_refresh = conn.access_token.as_deref().map(|s| s.trim().is_empty()).unwrap_or(true)
        || conn.expires_at_epoch.map(|e| e <= now_secs + 60).unwrap_or(false);
    if needs_refresh {
        if let (Some(cid), Some(rtok)) = (conn.client_id.as_deref(), conn.refresh_token.as_deref()) {
            match refresh_oauth_token("gmail", cid, conn.client_secret.as_deref(), rtok).await {
                Ok(toks) => {
                    if let Ok(db) = state.db.lock() {
                        let _ = db.save_integration_tokens(
                            &conn.id,
                            &toks.access_token,
                            toks.refresh_token.as_deref(),
                            toks.expires_at_epoch,
                        );
                    }
                    conn.access_token = Some(toks.access_token);
                }
                Err(e) => {
                    let mut fallback = cached_opt.unwrap_or_default();
                    fallback.connected = true;
                    fallback.account_label = Some(conn.account_label);
                    fallback.error = Some(e.to_string());
                    return Ok(fallback);
                }
            }
        }
    }

    let Some(token) = conn.access_token.as_deref().filter(|s| !s.trim().is_empty()) else {
        return Ok(GmailMailDaysDto {
            connected: true,
            account_label: Some(conn.account_label),
            error: Some("Gmail OAuth token missing".into()),
            ..Default::default()
        });
    };

    match fetch_gmail_mail_days(token).await {
        Ok(mut dto) => {
            dto.account_label = Some(conn.account_label);
            if let Ok(db) = state.db.lock() {
                if let Ok(raw) = serde_json::to_string(&dto) {
                    let _ = db.set_setting(CACHE_KEY, &raw);
                }
            }
            Ok(dto)
        }
        Err(e) => {
            let mut fallback = cached_opt.unwrap_or_default();
            fallback.connected = true;
            fallback.account_label = Some(conn.account_label);
            fallback.error = Some(e.to_string());
            Ok(fallback)
        }
    }
}

#[tauri::command]
async fn check_app_update() -> Result<AppUpdateInfoDto, String> {
    updater::check_app_update().await
}

#[tauri::command]
async fn download_and_install_update(
    app: AppHandle,
    state: State<'_, SharedState>,
    info: AppUpdateInfoDto,
) -> Result<String, String> {
    updater::download_and_prepare_update(&app, &state.db, &state.data_dir, info).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    desktop::init_process_aumid_early();

    let should_exit = Arc::new(AtomicBool::new(false));
    let exit_flag = Arc::clone(&should_exit);

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_notification::init());

    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        desktop::show_or_recreate_main(app);
    }));

    builder
        .setup(move |app| {
            let data_dir = resolve_data_dir(app.handle());
            std::fs::create_dir_all(&data_dir)?;
            diag::init(&data_dir);
            diag::install_panic_hook();
            diag::log_event(
                "info",
                "rust",
                "startup",
                if cfg!(desktop) {
                    "TickLite desktop backend starting"
                } else {
                    "TickLite mobile backend starting"
                },
                Some(serde_json::json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "custom_protocol": cfg!(feature = "custom-protocol"),
                    "data_dir": data_dir.display().to_string(),
                })),
            );

            let db_path = data_dir.join("ticklite.db");
            let mut db = Database::open(&db_path, "auto").map_err(|e| {
                diag::log_err("setup.open_db", &e);
                anyhow::anyhow!(e)
            })?;
            db.ensure_default_inbox().map_err(|e| {
                diag::log_err("setup.ensure_inbox", &e);
                anyhow::anyhow!(e)
            })?;
            let focus_cfg = db.load_focus_config().unwrap_or_default();
            let mut focus_sm = FocusStateMachine::new(focus_cfg);
            if let Ok(Some(saved_focus)) = db.load_focus_runtime_state() {
                if let Some(evt) = focus_sm.restore_runtime_state(saved_focus, Utc::now().timestamp()) {
                    let mode_str = match evt.mode {
                        ticklite_core::FocusMode::Pomodoro => "pomo",
                        ticklite_core::FocusMode::Stopwatch => "stopwatch",
                    };
                    if let Err(e) = db.record_focus_session(evt.item_uid.as_deref(), evt.duration_secs, mode_str) {
                        diag::log_err("setup.restore_focus_record", &e);
                    }
                }
                let _ = db.save_focus_runtime_state(&focus_sm.export_runtime_state(Utc::now().timestamp()));
            }
            let app_prefs_init = db.get_app_prefs().unwrap_or_default();
            let initial_icon = app_prefs_init.app_icon.clone();

            #[cfg(desktop)]
            desktop::register_windows_aumid(&data_dir, &initial_icon);

            let db_arc = Arc::new(Mutex::new(db));
            #[cfg(desktop)]
            let mcp_rt = mcp_http::McpHttpRuntime::new();
            #[cfg(desktop)]
            if app_prefs_init.mcp.enabled {
                mcp_rt.apply_config(app.handle(), Arc::clone(&db_arc), &app_prefs_init.mcp);
            }

            app.manage(SharedState {
                db: db_arc,
                focus: Arc::new(Mutex::new(focus_sm)),
                jedi_timer: Arc::new(Mutex::new(JediAuxTimerState::default())),
                pending_summary: Arc::new(Mutex::new(None)),
                data_dir,
                personal_db_path: db_path,
                demo_mode: Arc::new(AtomicBool::new(false)),
                #[cfg(desktop)]
                mcp: mcp_rt,
            });

            #[cfg(desktop)]
            {
                desktop::setup_desktop(app.handle(), Arc::clone(&should_exit))?;
                if let Err(e) = desktop::apply_app_icon(app.handle(), &initial_icon) {
                    diag::log_err("setup.apply_initial_icon", &e);
                }
                let start_hidden = app_prefs_init.start_minimized_to_tray
                    && std::env::args().any(|a| a == "--autostart");
                if !start_hidden {
                    if let Some(main_win) = app.get_webview_window("main") {
                        let _ = main_win.show();
                        let _ = main_win.set_focus();
                    }
                }
            }

            #[cfg(not(desktop))]
            runtime_engine::spawn_background_engine(app.handle().clone(), None);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_sidebar_counts,
            query_smart_view,
            get_item_detail,
            preview_quick_add,
            quick_add_item,
            upsert_item,
            toggle_complete,
            toggle_complete_with_cascade,
            reopen_items_batch,
            get_demo_mode_status,
            toggle_demo_mode,
            reset_demo_mode,
            check_app_update,
            download_and_install_update,
            move_to_trash,
            set_item_status,
            set_item_due,
            toggle_item_pin,
            move_item_to_list,
            reorder_item,
            set_item_tags,
            convert_item_kind,
            list_subtasks_tree,
            create_subtask,
            link_parent_item,
            duplicate_item,
            attach_file_to_item,
            attach_clipboard_image,
            attach_clipboard_from_os,
            delete_attachment,
            get_attachment_preview,
            open_attachment,
            read_attachment_data_url,
            save_attachment_copy,
            toggle_tag_pin,
            get_view_prefs,
            set_view_prefs,
            get_date_presets,
            save_date_presets,
            export_item_markdown,
            export_view_markdown,
            export_item_to_obsidian,
            sync_obsidian_vault_now,
            get_vps_blob_quota,
            share_item_markdown_cloud,
            list_cloud_shares,
            revoke_cloud_share,
            test_notification,
            take_pending_toasts,
            hide_toast_overlay,
            resize_toast_overlay,
            pick_custom_ringtone,
            read_custom_ringtone_data_url,
            get_system_media_snapshot,
            control_system_media,
            pause_external_media,
            resume_external_media,
            get_search_history,
            add_search_history,
            clear_search_history,
            list_focus_log,
            add_manual_focus_record,
            delete_focus_record,
            update_focus_config,
            query_calendar_range,
            open_popout_window,
            update_popout_target,
            window_control_action,
            is_window_maximized,
            get_platform_capabilities,
            toggle_window_pin,
            toggle_window_pin_smart,
            pin_window_group,
            show_and_recenter_window_dock,
            toggle_checklist_item,
            add_checklist_item,
            delete_checklist_item,
            update_checklist_item_title,
            reorder_checklist_items,
            set_checklist_reminder,
            list_item_activity,
            list_task_templates,
            save_task_template,
            create_template_from_item,
            delete_task_template,
            instantiate_template,
            list_custom_filters,
            save_custom_filter,
            delete_custom_filter,
            search_fts,
            search_advanced,
            get_focus_snapshot,
            focus_action,
            list_habits,
            toggle_habit_today,
            toggle_habit_date,
            set_habit_checkin_value,
            save_habit_full,
            archive_habit,
            delete_habit,
            get_habit_month_detail,
            upsert_habit_journal,
            export_habit_markdown,
            get_app_prefs,
            save_app_prefs,
            set_app_icon,
            log_client_event,
            get_diag_log,
            get_diag_errors,
            get_diag_log_path,
            clear_diag_log,
            list_integrations,
            save_integration_connection,
            delete_integration_connection,
            list_external_calendar_events,
            start_integration_oauth,
            sync_integration_now,
            snooze_reminder,
            import_portable_vault,
            export_portable_ndjson,
            export_markdown_vault,
            export_full_backup,
            restore_full_backup,
            push_full_snapshot,
            pull_full_snapshot,
            get_sync_config,
            get_sync_pairing_uri,
            save_sync_config,
            login_sync_account,
            get_sync_account_me,
            logout_sync_account,
            drain_native_pending_actions,
            trigger_sync_now,
            list_desktop_windows,
            list_window_groups,
            get_window_groups_status,
            save_window_group,
            reorder_window_groups,
            delete_window_group,
            capture_window_group,
            toggle_window_group,
            minimize_all_window_groups,
            close_all_windows_except_main,
            update_window_group_layout,
            pick_window_for_group,
            open_window_group_editor,
            resize_window_dock,
            save_window_dock_pos,
            set_window_dock_visible,
            get_telegram_prefs,
            save_telegram_prefs,
            test_telegram_notification,
            detect_local_telegram_config,
            detect_ticktick_desktop_db,
            import_ticktick_desktop_db,
            import_ticktick_csv,
            create_list,
            save_list_full,
            delete_list,
            get_statistics_bundle,
            export_statistics_markdown,
            save_and_sync_statistics_report,
            list_statistics_reports,
            import_focus_history_file,
            create_tag,
            reorder_tags,
            move_tag,
            list_note_folders,
            create_note_folder,
            rename_note_folder,
            move_note_folder,
            delete_note_folder,
            set_item_folder,
            preview_note_folder_import_cmd,
            import_note_files_cmd,
            import_note_folder_cmd,
            import_note_text_cmd,
            read_attachment_bytes_cmd,
            write_binary_file_cmd,
            bulk_update_items,
            open_external_url,
            open_local_path,
            open_file_directly,
            toggle_window_in_group,
            quick_create_group_for_window,
            export_settings_bundle,
            preview_settings_bundle,
            import_settings_bundle,
            get_mcp_status,
            get_runtime_paths,
            set_entity_ai_protected,
            set_app_lock_pin,
            has_app_lock_pin,
            verify_app_lock_pin,
            ai_remote_worker_status,
            ai_list_models,
            ai_register_mcp,
            ai_register_claude_mcp,
            ai_propose_changes,
            ai_apply_proposal,
            ai_rollback_run,
            ai_list_runs,
            ai_dismiss_run,
            ai_cancel_run,
            ai_launch_tui,
            move_item_jedi_box,
            set_item_jedi_flags,
            get_jedi_metrics_cmd,
            get_jedi_reflection_cmd,
            list_jedi_reflections_cmd,
            save_jedi_reflection_cmd,
            get_jedi_library_cmd,
            install_jedi_templates_cmd,
            detect_jedi_migration_hint_cmd,
            apply_jedi_migration_hint_cmd,
            get_jedi_today_anchor_cmd,
            create_waiting_followup_task_cmd,
            start_jedi_timer_cmd,
            stop_jedi_timer_cmd,
            get_jedi_timer_cmd,
            get_pending_pomodoro_summary_cmd,
            dismiss_pending_pomodoro_summary_cmd,
            apply_jedi_review_2windows_cmd,
            get_jedi_gmail_mail_days_cmd
        ])
        .build(tauri::generate_context!())
        .expect("error while building TickLite")
        .run(move |app_handle, event| match event {
            RunEvent::ExitRequested { api, .. } => {
                if let Some(state) = app_handle.try_state::<SharedState>() {
                    if let (Ok(focus), Ok(mut db)) = (state.focus.lock(), state.db.lock()) {
                        let _ = db.save_focus_runtime_state(&focus.export_runtime_state(Utc::now().timestamp()));
                    }
                }
                #[cfg(desktop)]
                if !exit_flag.load(Ordering::SeqCst) {
                    api.prevent_exit();
                }
                #[cfg(not(desktop))]
                let _ = (&api, &exit_flag);
            }
            RunEvent::Exit => {
                if let Some(state) = app_handle.try_state::<SharedState>() {
                    if let (Ok(focus), Ok(mut db)) = (state.focus.lock(), state.db.lock()) {
                        let _ = db.save_focus_runtime_state(&focus.export_runtime_state(Utc::now().timestamp()));
                    }
                }
            }
            _ => {}
        });
}

#[cfg(test)]
mod path_tests {
    use super::{format_windows_explorer_raw_arg, normalize_windows_explorer_path};
    use std::path::Path;

    #[test]
    fn windows_explorer_raw_arg_handles_spaces_cyrillic_and_prefix() {
        let p = Path::new(r"\\?\G:/Мои файлы/Notes Vault/1-Projects/Demo Work/Docs/Summary.md");
        let norm = normalize_windows_explorer_path(p).unwrap();
        assert_eq!(norm, r"G:\Мои файлы\Notes Vault\1-Projects\Demo Work\Docs\Summary.md");
        assert_eq!(
            format_windows_explorer_raw_arg(&norm, true),
            r#"/select,"G:\Мои файлы\Notes Vault\1-Projects\Demo Work\Docs\Summary.md""#
        );
        let dir_norm = normalize_windows_explorer_path(Path::new(r"G:\Мои файлы\Demo Work, 2026")).unwrap();
        assert_eq!(
            format_windows_explorer_raw_arg(&dir_norm, false),
            r#""G:\Мои файлы\Demo Work, 2026""#
        );
        assert!(normalize_windows_explorer_path(Path::new("C:\\bad\"path")).is_err());
    }

    #[test]
    fn bl188_smart_recog_title_strips_tags_safely_and_no_trap_verb() {
        let now = chrono::Utc::now();
        let recog_tags_only = ticklite_core::SmartRecogPrefsDto {
            parse_date: false,
            strip_date_text: false,
            parse_tags: true,
            strip_tag_text: true,
            parse_url_title: false,
        };
        let p1 = ticklite_core::smart_date::parse_quick_add("#prompts Заметка", now, Some("Europe/Moscow"));
        assert_eq!(super::apply_smart_recog_title("#prompts Заметка", &p1, &recog_tags_only, false), "Заметка");

        let p2 = ticklite_core::smart_date::parse_quick_add("#my_tag_2 Тест", now, Some("Europe/Moscow"));
        assert_eq!(super::apply_smart_recog_title("#my_tag_2 Тест", &p2, &recog_tags_only, false), "Тест");

        let p3 = ticklite_core::smart_date::parse_quick_add("#prompts", now, Some("Europe/Moscow"));
        assert_eq!(super::apply_smart_recog_title("#prompts", &p3, &recog_tags_only, false), "Без названия");
        assert_eq!(super::apply_smart_recog_title("#prompts", &p3, &recog_tags_only, true), "Untitled");
        assert!(ticklite_core::jedi::detect_trap_verb("Без названия").is_none());
        assert!(ticklite_core::jedi::detect_trap_verb("Untitled").is_none());

        let p4 = ticklite_core::smart_date::parse_quick_add("https://example.com/a#anchor #work", now, Some("Europe/Moscow"));
        assert_eq!(
            super::apply_smart_recog_title("https://example.com/a#anchor #work", &p4, &recog_tags_only, false),
            "https://example.com/a#anchor"
        );

        let p5 = ticklite_core::smart_date::parse_quick_add("Пункт # один", now, Some("Europe/Moscow"));
        assert_eq!(super::apply_smart_recog_title("Пункт # один", &p5, &recog_tags_only, false), "Пункт # один");
    }
}
