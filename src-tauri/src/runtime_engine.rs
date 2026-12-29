use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

static FOCUS_TOTALS_DIRTY: AtomicBool = AtomicBool::new(true);
static REMOTE_AI_PREFS_DIRTY: AtomicBool = AtomicBool::new(true);

pub fn mark_focus_totals_dirty() {
    FOCUS_TOTALS_DIRTY.store(true, Ordering::SeqCst);
}

pub fn mark_remote_ai_prefs_dirty() {
    REMOTE_AI_PREFS_DIRTY.store(true, Ordering::SeqCst);
}

use chrono::{DateTime, Local};
use tauri::{AppHandle, Emitter, Manager};
#[cfg(desktop)]
use tauri::Listener;
#[cfg(not(desktop))]
use tauri_plugin_notification::NotificationExt;
#[cfg(desktop)]
use ticklite_core::{
    ai::{
        build_agent_prompt, build_changeset_json_schema, build_context_payload, estimate_tokens,
        preview_changeset, record_failed_agent_run, record_proposed_agent_run,
    },
    sync_client::{
        claim_remote_ai_job, complete_remote_ai_job, post_ai_worker_heartbeat,
        push_remote_ai_job_progress, run_sync_cycle, AiWorkerHeartbeatReq, RemoteAiJobCompleteReq,
        RemoteAiJobDto,
    },
    AiProposalResponseDto,
};
use ticklite_core::{
    telegram::{render_telegram_message, send_telegram_message, TelegramEventContext},
    Database, FocusPhase, FocusSignal, FocusTransition, NotificationPrefsDto,
};

use crate::diag;
use crate::SharedState;

static TG_DEDUP: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

fn format_duration_loc(secs: u32, is_en: bool) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    if is_en {
        if mins > 0 && rem == 0 {
            format!("{mins} min")
        } else if mins > 0 {
            format!("{mins}m {rem}s")
        } else {
            format!("{secs} sec")
        }
    } else if mins > 0 && rem == 0 {
        format!("{mins} мин")
    } else if mins > 0 {
        format!("{mins}м {rem}с")
    } else {
        format!("{secs} сек")
    }
}

fn format_due_ru(due_opt: Option<&str>) -> String {
    let Some(raw) = due_opt else {
        return String::new();
    };
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return dt.with_timezone(&Local).format("%d.%m %H:%M").to_string();
    }
    raw.chars().take(16).collect()
}

pub fn dispatch_telegram_transitions(
    state_db: Arc<Mutex<Database>>,
    transitions: Vec<FocusTransition>,
    today_pomo: i64,
) {
    if transitions.is_empty() {
        return;
    }
    let (prefs, is_en, resolved) = {
        let Ok(db) = state_db.lock() else { return };
        let prefs = db.get_telegram_prefs().unwrap_or_default();
        if !prefs.enabled || prefs.bot_token.trim().is_empty() || prefs.chat_id.trim().is_empty() {
            return;
        }
        let is_en = db.get_app_prefs().map(|p| p.language == "en").unwrap_or(false);
        let mut items = Vec::new();
        for tr in transitions {
            let (mut title, mut list, mut due) = (
                tr.item_title.clone().unwrap_or_default(),
                String::new(),
                String::new(),
            );
            if let Some(ref uid) = tr.item_uid {
                if let Ok(Some(det)) = db.get_item_detail(uid) {
                    if title.is_empty() {
                        title = det.title;
                    }
                    list = det.list_name.unwrap_or_default();
                    due = format_due_ru(det.due_at.as_deref());
                }
            }
            items.push((tr, title, list, due));
        }
        (prefs, is_en, items)
    };

    let dedup = TG_DEDUP.get_or_init(|| Mutex::new(HashMap::new()));
    let now_inst = Instant::now();
    let time_str = Local::now().format("%H:%M").to_string();
    let mut batch: Vec<(String, String)> = Vec::new();

    for (tr, title, list, due) in resolved {
        let (key, emoji, label) = match tr.signal {
            FocusSignal::PomoStart => (
                "pomo_start",
                "🍅",
                if is_en { "Focus started" } else { "Фокус запущен" },
            ),
            FocusSignal::PomoEnd => (
                "pomo_end",
                "✅",
                if is_en { "Pomodoro completed" } else { "Помодоро завершён" },
            ),
            FocusSignal::BreakStart { is_long } => (
                "break_start",
                "☕",
                if is_long {
                    if is_en { "Long break started" } else { "Начался длинный перерыв" }
                } else if is_en {
                    "Break started"
                } else {
                    "Начался перерыв"
                },
            ),
            FocusSignal::BreakEnd { .. } => (
                "break_end",
                "🔔",
                if is_en { "Break ended" } else { "Перерыв завершён" },
            ),
            FocusSignal::PomoStop => (
                "pomo_stop",
                "🛑",
                if is_en { "Focus stopped" } else { "Фокус остановлен" },
            ),
            FocusSignal::StopwatchEnd => (
                "stopwatch_end",
                "⏱",
                if is_en { "Stopwatch finished" } else { "Секундомер завершён" },
            ),
        };

        let ctx = TelegramEventContext {
            event_key: key.into(),
            emoji: emoji.into(),
            event_label: label.into(),
            task: title,
            duration: format_duration_loc(tr.duration_secs, is_en),
            time: time_str.clone(),
            list,
            due,
            cycle: tr.completed_in_cycle,
            today_pomo,
        };
        if !ctx.is_event_enabled(&prefs) {
            continue;
        }
        let dedup_key = format!(
            "{}:{}",
            ctx.event_key,
            tr.item_uid.as_deref().unwrap_or("global")
        );
        if let Ok(mut map) = dedup.lock() {
            map.retain(|_, ts| now_inst.duration_since(*ts).as_secs_f32() < 60.0);
            if let Some(prev) = map.get(&dedup_key) {
                if now_inst.duration_since(*prev).as_secs_f32() < 5.0 {
                    continue;
                }
            }
            map.insert(dedup_key, now_inst);
        }
        let html = render_telegram_message(&prefs, &ctx);
        batch.push((ctx.event_key, html));
    }

    if batch.is_empty() {
        return;
    }
    let prefs_clone = prefs.clone();
    // Send transition batch sequentially inside ONE task so PomoEnd always precedes BreakStart.
    tauri::async_runtime::spawn(async move {
        for (ev_key, html) in batch {
            let started = Instant::now();
            let res = send_telegram_message(&prefs_clone, &html).await;
            let elapsed_ms = started.elapsed().as_millis();
            if res.ok {
                diag::log_trace(
                    "telegram",
                    "sent",
                    &ev_key,
                    serde_json::json!({ "route": res.route, "elapsed_ms": elapsed_ms }),
                );
            } else if let Some(err) = res.error {
                diag::log_err("telegram.send", &format!("{ev_key} ({}ms): {err}", elapsed_ms));
            }
        }
    });
}

pub fn dispatch_telegram_reminder(
    state_db: Arc<Mutex<Database>>,
    item_uid: &str,
    reminder_id: i64,
    title: &str,
) {
    let dedup_key = format!("task_reminder:{item_uid}:{reminder_id}");
    let dedup = TG_DEDUP.get_or_init(|| Mutex::new(HashMap::new()));
    let now_inst = Instant::now();
    if let Ok(mut map) = dedup.lock() {
        map.retain(|_, ts| now_inst.duration_since(*ts).as_secs_f32() < 120.0);
        if let Some(prev) = map.get(&dedup_key) {
            if now_inst.duration_since(*prev).as_secs_f32() < 60.0 {
                return;
            }
        }
        map.insert(dedup_key, now_inst);
    }

    let (prefs, is_en, list, due, today_pomo) = {
        let Ok(db) = state_db.lock() else { return };
        let prefs = db.get_telegram_prefs().unwrap_or_default();
        if !prefs.enabled
            || !prefs.events.task_reminder
            || prefs.bot_token.trim().is_empty()
            || prefs.chat_id.trim().is_empty()
        {
            return;
        }
        let is_en = db.get_app_prefs().map(|p| p.language == "en").unwrap_or(false);
        let (list, due) = db
            .get_item_detail(item_uid)
            .ok()
            .flatten()
            .map(|d| (d.list_name.unwrap_or_default(), format_due_ru(d.due_at.as_deref())))
            .unwrap_or_default();
        let (_, _, dp, _) = db.get_focus_totals().unwrap_or((0, 0, 0, 0));
        (prefs, is_en, list, due, dp)
    };
    let ctx = TelegramEventContext {
        event_key: "task_reminder".into(),
        emoji: "⏰".into(),
        event_label: if is_en { "Reminder" } else { "Напоминание" }.into(),
        task: title.to_string(),
        duration: if is_en { "now" } else { "сейчас" }.into(),
        time: Local::now().format("%H:%M").to_string(),
        list,
        due,
        cycle: 0,
        today_pomo,
    };
    let html = render_telegram_message(&prefs, &ctx);
    tauri::async_runtime::spawn(async move {
        let started = Instant::now();
        let res = send_telegram_message(&prefs, &html).await;
        let elapsed_ms = started.elapsed().as_millis();
        if res.ok {
            diag::log_trace(
                "telegram",
                "sent",
                "task_reminder",
                serde_json::json!({ "route": res.route, "elapsed_ms": elapsed_ms }),
            );
        } else if let Some(err) = res.error {
            diag::log_err("telegram.reminder", &format!("({elapsed_ms}ms): {err}"));
        }
    });
}

fn dispatch_platform_notification(
    app: &AppHandle,
    notif_prefs: &NotificationPrefsDto,
    title: &str,
    body: &str,
    item_uid: Option<String>,
    reminder_id: Option<i64>,
    kind: &str,
    sound_override: Option<&str>,
    due_ctx: Option<&ticklite_core::db::DueReminderDto>,
) -> bool {
    #[cfg(desktop)]
    {
        crate::desktop::dispatch_desktop_notification(
            app,
            notif_prefs,
            title,
            body,
            item_uid,
            reminder_id,
            kind,
            sound_override,
            due_ctx,
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (item_uid, reminder_id, sound_override, due_ctx);
        // On Android, Kotlin ReminderScheduler owns rich task reminder notifications (actions, exact alarms, SQLite sync).
        // Avoid duplicating them with a bare OS notification from the Rust loop.
        if kind == "reminder" {
            return false;
        }
        if notif_prefs.mode != "off" {
            if let Err(e) = app.notification().builder().title(title).body(body).show() {
                diag::log_err("mobile.notification", &e);
            }
            return true;
        }
        false
    }
}

/// Cross-platform background runtime loop:
/// - 1s Pomodoro/Stopwatch tick + crash-safe DB persistence every 5s
/// - 15s reminder queue poll (works even when WebView is hidden or on mobile)
/// - 6s bidirectional Obsidian vault auto-sync on desktop
/// - Desktop Remote AI CLI worker (heartbeat + claim/execute queued jobs from mobile)
pub fn spawn_background_engine(app: AppHandle, tray_id: Option<String>) {
    #[cfg(desktop)]
    spawn_remote_ai_worker(app.clone());

    let app_bg = app;
    tauri::async_runtime::spawn(async move {
        let mut tick_counter: u64 = 0;
        let mut cached_totals: Option<(chrono::NaiveDate, (i64, i64, i64, i64))> = None;
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        loop {
            interval.tick().await;
            tick_counter += 1;

            let state = app_bg.state::<SharedState>();
            let mut completed_evt = None;
            let mut snap_opt = None;
            let mut today_pomo = 0i64;
            let mut persisted_state = None;
            {
                if let Ok(mut focus) = state.focus.lock() {
                    if focus.running {
                        completed_evt = focus.tick_one_sec();
                        if completed_evt.is_some() || tick_counter % 5 == 0 {
                            persisted_state =
                                Some(focus.export_runtime_state(chrono::Utc::now().timestamp()));
                        }
                        let today_local = Local::now().date_naive();
                        let need_totals = FOCUS_TOTALS_DIRTY.swap(false, Ordering::SeqCst)
                            || cached_totals
                                .as_ref()
                                .map(|(d, _)| *d != today_local)
                                .unwrap_or(true);
                        if need_totals {
                            if let Ok(db) = state.db.lock() {
                                if let Ok(totals) = db.get_focus_totals() {
                                    cached_totals = Some((today_local, totals));
                                }
                            }
                        }
                        if let Some((_, (tc, tm, dc, dm))) = cached_totals {
                            today_pomo = dc;
                            snap_opt = Some(focus.snapshot(tc, tm, dc, dm));
                        }
                    }
                }
            }
            if let Some(pst) = persisted_state {
                if let Ok(mut db) = state.db.lock() {
                    let _ = db.save_focus_runtime_state(&pst);
                }
            }

            if let Some(evt) = completed_evt {
                let mode_str = match evt.mode {
                    ticklite_core::FocusMode::Pomodoro => "pomo",
                    ticklite_core::FocusMode::Stopwatch => "stopwatch",
                };
                if evt.phase_finished == FocusPhase::Focus
                    || evt.phase_finished == FocusPhase::Stopwatch
                {
                    if let Ok(mut db) = state.db.lock() {
                        if let Err(e) = db.record_focus_session_with_id(
                            evt.session_id.as_deref(),
                            evt.item_uid.as_deref(),
                            evt.duration_secs,
                            mode_str,
                        ) {
                            diag::log_err("runtime.record_focus_session", &e);
                        }
                    }
                    // Refresh snapshot after recording session so UI gets updated today_sessions/today_minutes.
                    mark_focus_totals_dirty();
                    if let (Ok(focus), Ok(db)) = (state.focus.lock(), state.db.lock()) {
                        if let Ok((tc, tm, dc, dm)) = db.get_focus_totals() {
                            cached_totals = Some((Local::now().date_naive(), (tc, tm, dc, dm)));
                            FOCUS_TOTALS_DIRTY.store(false, Ordering::SeqCst);
                            today_pomo = dc;
                            snap_opt = Some(focus.snapshot(tc, tm, dc, dm));
                        }
                    }
                }
                {
                    let rt_payload_opt = {
                        let focus_opt = state.focus.lock().ok();
                        let db_opt = state.db.lock().ok();
                        if let (Some(f), Some(db)) = (focus_opt, db_opt) {
                            if f.config.sync_across_devices {
                                let dev_id = db.device_id().to_string();
                                Some(f.export_runtime_sync_payload(
                                    chrono::Utc::now().timestamp_millis(),
                                    &dev_id,
                                    &crate::local_device_name(),
                                    "phase_complete",
                                ))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    };
                    if let Some(rt_payload) = rt_payload_opt {
                        if let Ok(mut db) = state.db.lock() {
                            let _ = db.emit_focus_runtime_sync_op(&rt_payload);
                        }
                        let _ = app_bg.emit("focus:sync_needed", ());
                    }
                }
                if evt.phase_finished == FocusPhase::Focus {
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    let summary = ticklite_core::PendingPomodoroSummaryDto {
                        id: format!("pomo_focus:{now_ms}"),
                        kind: "pomo_focus".into(),
                        item_uid: evt.item_uid.clone(),
                        item_title: state.focus.lock().ok().and_then(|f| f.linked_item_title.clone()),
                        duration_secs: evt.duration_secs,
                        completed_at_ms: now_ms,
                    };
                    if let Ok(mut ps) = state.pending_summary.lock() {
                        *ps = Some(summary);
                    }
                }
                dispatch_telegram_transitions(
                    Arc::clone(&state.db),
                    evt.transitions.clone(),
                    today_pomo,
                );
                let (sounds_on, pomo_sound, break_sound, notif_prefs, lang) = state
                    .db
                    .lock()
                    .ok()
                    .map(|db| {
                        let c = db.load_focus_config().unwrap_or_default();
                        let ap = db.get_app_prefs().unwrap_or_default();
                        (c.sounds_on, c.pomo_sound, c.break_sound, ap.notifications, ap.language)
                    })
                    .unwrap_or_else(|| {
                        (
                            true,
                            "chime".into(),
                            "bell".into(),
                            NotificationPrefsDto::default(),
                            "ru".into(),
                        )
                    });
                let is_en = lang == "en";
                let active_sound = if !sounds_on {
                    "mute".to_string()
                } else {
                    match evt.phase_finished {
                        FocusPhase::ShortBreak | FocusPhase::LongBreak => break_sound.clone(),
                        _ => pomo_sound.clone(),
                    }
                };
                let phase_str = match evt.phase_finished {
                    FocusPhase::Focus => "focus",
                    FocusPhase::ShortBreak => "short_break",
                    FocusPhase::LongBreak => "long_break",
                    FocusPhase::Stopwatch => "stopwatch",
                    FocusPhase::Idle => "idle",
                };
                let (msg, toast_kind) = match evt.phase_finished {
                    FocusPhase::Focus => (
                        if is_en {
                            "Focus session complete! Time for a break."
                        } else {
                            "Сессия фокуса завершена! Время перерыва."
                        },
                        "pomo_focus_done",
                    ),
                    FocusPhase::ShortBreak | FocusPhase::LongBreak => (
                        if is_en {
                            "Break is over! Ready to focus again."
                        } else {
                            "Перерыв завершён! Готовы продолжить фокус."
                        },
                        "pomo_break_done",
                    ),
                    _ => (
                        if is_en { "Session complete" } else { "Сессия завершена" },
                        "pomo",
                    ),
                };
                let pomo_title = if is_en { "TickLite Pomodoro" } else { "TickLite Помодоро" };
                let native_played = dispatch_platform_notification(
                    &app_bg,
                    &notif_prefs,
                    pomo_title,
                    msg,
                    evt.item_uid.clone(),
                    None,
                    toast_kind,
                    Some(active_sound.as_str()),
                    None,
                );
                let _ = app_bg.emit(
                    "pomo:completed",
                    serde_json::json!({
                        "phase_finished": phase_str,
                        "sounds_on": sounds_on,
                        "pomo_sound": active_sound,
                        "break_sound": break_sound,
                        "play_sound": sounds_on && active_sound != "mute" && !native_played,
                    }),
                );
            }

            if let Some(snap) = snap_opt {
                #[cfg(desktop)]
                if let Some(ref tid) = tray_id {
                    if let Some(t) = app_bg.tray_by_id(tid) {
                        let rem = snap.remaining_secs;
                        let tip = if snap.running {
                            format!("TickLite 🍅 {:02}:{:02}", rem / 60, rem % 60)
                        } else {
                            "TickLite — Local-First".to_string()
                        };
                        let _ = t.set_tooltip(Some(&tip));
                    }
                }
                #[cfg(not(desktop))]
                let _ = &tray_id;

                #[cfg(desktop)]
                let should_emit = app_bg.get_webview_window("main").is_some()
                    || app_bg
                        .webview_windows()
                        .keys()
                        .any(|k| k.starts_with("popout_"));
                #[cfg(not(desktop))]
                let should_emit = true;

                if should_emit {
                    let _ = app_bg.emit("pomo:tick", &snap);
                }
            }

            // Tick auxiliary Jedi timers (review_5m/15m, crowbar_90s, brake_15m, silence_2m/4m)
            // Runs inside Rust loop so timers survive unloaded/suspended WebView2 (~40 MB RAM).
            let (jedi_timer_snap, jedi_timer_done) = {
                let now_ms = chrono::Utc::now().timestamp_millis();
                if let Ok(mut jt) = state.jedi_timer.lock() {
                    if jt.running {
                        let done = jt.tick_one_sec(now_ms);
                        let snap = jt.snapshot();
                        (snap, done)
                    } else {
                        (None, None)
                    }
                } else {
                    (None, None)
                }
            };
            if let Some(jsnap) = jedi_timer_snap {
                #[cfg(desktop)]
                let should_emit = app_bg.get_webview_window("main").is_some()
                    || app_bg.webview_windows().keys().any(|k| k.starts_with("popout_"));
                #[cfg(not(desktop))]
                let should_emit = true;
                if should_emit {
                    let _ = app_bg.emit("jedi:timer_tick", &jsnap);
                }
            }
            if let Some(done_summary) = jedi_timer_done {
                if let Ok(mut ps) = state.pending_summary.lock() {
                    *ps = Some(done_summary.clone());
                }
                let (notif_prefs, is_en) = state
                    .db
                    .lock()
                    .ok()
                    .map(|db| {
                        let ap = db.get_app_prefs().unwrap_or_default();
                        (ap.notifications, ap.language == "en")
                    })
                    .unwrap_or_else(|| (NotificationPrefsDto::default(), false));
                let (t_title, t_body) = match done_summary.kind.as_str() {
                    "crowbar_90s" => (
                        if is_en { "Brain Dump (90s)" } else { "Выгрузка мыслей (90с)" },
                        if is_en { "90 seconds up — mental offload done." } else { "90 секунд вышло — выгрузка завершена." },
                    ),
                    "review_5m" | "review_15m" => (
                        if is_en { "Review Timer" } else { "Таймер обзора" },
                        if is_en { "Time is up! Unchecked items can go to This Week." } else { "Время вышло! Оставшиеся пункты можно перенести в «На этой неделе»." },
                    ),
                    "brake_15m" => (
                        if is_en { "15-min Pause" } else { "Пауза после 15 мин" },
                        if is_en { "15 minutes up — pause for 20 calm breaths." } else { "15 минут вышло — стоп и 20 спокойных вдохов." },
                    ),
                    "silence_2m" | "silence_4m" => (
                        if is_en { "Silence Complete" } else { "Тишина завершена" },
                        if is_en { "Calm pause finished." } else { "Спокойная пауза завершена." },
                    ),
                    _ => (
                        if is_en { "TickLite Timer" } else { "Таймер TickLite" },
                        if is_en { "Timer finished." } else { "Таймер завершён." },
                    ),
                };
                let _ = dispatch_platform_notification(
                    &app_bg,
                    &notif_prefs,
                    t_title,
                    t_body,
                    done_summary.item_uid.clone(),
                    None,
                    "pomo_break_done",
                    None,
                    None,
                );
                let _ = app_bg.emit("jedi:timer_done", &done_summary);
            }

            // Poll reminder queue every 15s (on Desktop only; on Android, Kotlin ReminderScheduler owns reminder_queue alarms so Rust must never mark them fired prematurely).
            #[cfg(desktop)]
            if tick_counter % 15 == 0 {
                let main_focused = app_bg
                    .get_webview_window("main")
                    .map(|w| {
                        w.is_visible().unwrap_or(false)
                            && !w.is_minimized().unwrap_or(false)
                            && w.is_focused().unwrap_or(false)
                    })
                    .unwrap_or(false);

                if let Ok(mut db) = state.db.lock() {
                    let app_prefs = db.get_app_prefs().unwrap_or_default();
                    let notif_prefs = app_prefs.notifications;
                    let is_en = app_prefs.language == "en";
                    let jedi_on = app_prefs.jedi_mode != "off";
                    let quiet_all_day = jedi_on && app_prefs.jedi_quiet_alarms;
                    let vacation_on = jedi_on && app_prefs.jedi_vacation_mode;
                    let tg_rem_on = db
                        .get_telegram_prefs()
                        .map(|p| p.enabled && p.events.task_reminder)
                        .unwrap_or(false);
                    let emit_in_app = match notif_prefs.mode.as_str() {
                        "in_app" => true,
                        "both" => true,
                        "auto" | "smart" => main_focused,
                        "system" => true,
                        _ => false,
                    };
                    let notify_native = notif_prefs.mode != "off";
                    if emit_in_app || notify_native || tg_rem_on {
                        match db.poll_due_reminders() {
                            Ok(due) => {
                                drop(db);
                                for d in due {
                                    if (quiet_all_day && d.all_day) || (vacation_on && d.is_work_scope) {
                                        diag::log_trace(
                                            "runtime",
                                            "reminder_suppressed_jedi",
                                            &d.title,
                                            serde_json::json!({
                                                "reminder_id": d.id,
                                                "item_uid": d.item_uid,
                                                "all_day": d.all_day,
                                                "is_work_scope": d.is_work_scope,
                                            }),
                                        );
                                        continue;
                                    }
                                    diag::log_trace(
                                        "runtime",
                                        "reminder_fired",
                                        &d.title,
                                        serde_json::json!({
                                            "reminder_id": d.id,
                                            "item_uid": d.item_uid,
                                            "trigger_at": d.trigger_at,
                                            "mode": notif_prefs.mode,
                                        }),
                                    );
                                    let mut native_played = false;
                                    if notify_native {
                                        let body = if notif_prefs.show_details == "hide" {
                                            if is_en {
                                                "Scheduled reminder".to_string()
                                            } else {
                                                "Запланированное напоминание".to_string()
                                            }
                                        } else {
                                            d.title.clone()
                                        };
                                        let rem_title = if is_en {
                                            "TickLite Reminder"
                                        } else {
                                            "Напоминание TickLite"
                                        };
                                        native_played = dispatch_platform_notification(
                                            &app_bg,
                                            &notif_prefs,
                                            rem_title,
                                            &body,
                                            Some(d.item_uid.clone()),
                                            Some(d.id),
                                            "reminder",
                                            Some(notif_prefs.ringtone.as_str()),
                                            Some(&d),
                                        );
                                    }
                                    if emit_in_app {
                                        let mut val = serde_json::to_value(&d).unwrap_or_else(|_| serde_json::json!({}));
                                        if let Some(obj) = val.as_object_mut() {
                                            obj.insert(
                                                "play_sound".into(),
                                                serde_json::Value::Bool(!native_played && notif_prefs.mode != "off"),
                                            );
                                        }
                                        let _ = app_bg.emit("reminder:due", val);
                                    }
                                    if tg_rem_on {
                                        dispatch_telegram_reminder(
                                            Arc::clone(&state.db),
                                            &d.item_uid,
                                            d.id,
                                            &d.title,
                                        );
                                    }
                                }
                            }
                            Err(e) => {
                                diag::log_err("runtime.poll_due_reminders", &e);
                            }
                        }
                    }
                }
            }

            // Bidirectional Obsidian Vault Sync poller (desktop only, every 6s when enabled; skipped in Demo Mode)
            #[cfg(desktop)]
            if tick_counter % 6 == 0
                && !state.demo_mode.load(std::sync::atomic::Ordering::SeqCst)
            {
                crate::desktop::poll_obsidian_sync_tick(&app_bg, &state);
            }

            // Jedi Telegram Morning Anchor / Evening Crowbar digests & gentle desktop ritual pings (desktop only, every 60s)
            #[cfg(desktop)]
            if tick_counter % 60 == 0
                && !state.demo_mode.load(std::sync::atomic::Ordering::SeqCst)
            {
                poll_jedi_telegram_digests(Arc::clone(&state.db));
                poll_jedi_ritual_pings(&app_bg, Arc::clone(&state.db));
            }

            // Jedi Telegram opt-in inbound getUpdates (`Спасибо:` / `Inbox`, desktop only, every 15s, 409 backoff)
            #[cfg(desktop)]
            if tick_counter % 15 == 5
                && !state.demo_mode.load(std::sync::atomic::Ordering::SeqCst)
            {
                poll_jedi_telegram_inbound(app_bg.clone(), Arc::clone(&state.db));
            }
        }
    });
}

#[cfg(desktop)]
static TG_INBOUND_BACKOFF_UNTIL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
#[cfg(desktop)]
static TG_INBOUND_BUSY: AtomicBool = AtomicBool::new(false);

#[cfg(desktop)]
fn hhmm_reached(now_hhmm: &str, target_hhmm: &str) -> bool {
    let parse = |s: &str| -> Option<u32> {
        let (h, m) = s.trim().split_once(':')?;
        let hh = h.parse::<u32>().ok()?;
        let mm = m.parse::<u32>().ok()?;
        if hh >= 24 || mm >= 60 {
            return None;
        }
        Some(hh * 60 + mm)
    };
    match (parse(now_hhmm), parse(target_hhmm)) {
        (Some(n), Some(t)) => n >= t,
        _ => false,
    }
}

#[cfg(desktop)]
fn poll_jedi_ritual_pings(app: &AppHandle, state_db: Arc<Mutex<Database>>) {
    use chrono::Datelike;
    let today_key = ticklite_core::jedi::local_today_key(None);
    let now_local = Local::now();
    let now_hhmm = now_local.format("%H:%M").to_string();
    let local_weekday_sun0 = now_local.weekday().num_days_from_sunday() as u8;
    let jobs: Vec<(&'static str, &'static str, NotificationPrefsDto, String, String)> = {
        let Ok(db) = state_db.lock() else { return };
        let ap = db.get_app_prefs().unwrap_or_default();
        if ap.jedi_mode == "off" {
            return;
        }
        let is_en = ap.language == "en";
        let mut out = Vec::new();
        if ap.jedi_ritual_morning_ping_enabled && hhmm_reached(&now_hhmm, &ap.jedi_ritual_morning_time) {
            let sent = db.get_setting("jedi_last_morning_ping_day").ok().flatten().unwrap_or_default();
            if sent != today_key {
                let title = if is_en { "Morning plan (2 min)" } else { "Утренний старт (2 мин)" };
                let body = if is_en {
                    "Open Daily Rhythm to check energy and pick 1–3 priorities."
                } else {
                    "Откройте «Ритм дня», отметьте силы и выберите 1–3 главных дела."
                };
                out.push(("jedi_last_morning_ping_day", "jedi_ritual_morning", ap.notifications.clone(), title.into(), body.into()));
            }
        }
        if ap.jedi_ritual_evening_ping_enabled && hhmm_reached(&now_hhmm, &ap.jedi_ritual_evening_time) {
            let sent = db.get_setting("jedi_last_evening_ping_day").ok().flatten().unwrap_or_default();
            if sent != today_key {
                let title = if is_en { "Evening wrap-up (3 min)" } else { "Вечернее закрытие (3 мин)" };
                let body = if is_en {
                    "Unload thoughts in 90s and close the day calmly in Daily Rhythm."
                } else {
                    "Выгрузите мысли за 90 сек и спокойно закройте день в «Ритме дня»."
                };
                out.push(("jedi_last_evening_ping_day", "jedi_ritual_evening", ap.notifications.clone(), title.into(), body.into()));
            }
        }
        if ap.jedi_ritual_weekly_ping_enabled
            && local_weekday_sun0 == (ap.jedi_ritual_weekly_day % 7)
            && hhmm_reached(&now_hhmm, &ap.jedi_ritual_weekly_time)
        {
            let sent = db.get_setting("jedi_last_weekly_ping_day").ok().flatten().unwrap_or_default();
            if sent != today_key {
                let title = if is_en { "Weekly review (15 min)" } else { "Обзор недели (15 мин)" };
                let body = if is_en {
                    "A calm weekly check-in: clear Inbox and pick next steps for active projects."
                } else {
                    "Спокойная ревизия недели: разберите Входящие и выберите шаги по проектам."
                };
                out.push(("jedi_last_weekly_ping_day", "jedi_ritual_weekly", ap.notifications.clone(), title.into(), body.into()));
            }
        }
        out
    };
    for (setting_key, kind, notif_prefs, title, body) in jobs {
        let _ = dispatch_platform_notification(
            app,
            &notif_prefs,
            &title,
            &body,
            None,
            None,
            kind,
            None,
            None,
        );
        if let Ok(db) = state_db.lock() {
            let _ = db.set_setting(setting_key, &today_key);
        }
    }
}

#[cfg(desktop)]
fn poll_jedi_telegram_digests(state_db: Arc<Mutex<Database>>) {
    let today_key = ticklite_core::jedi::local_today_key(None);
    let now_hhmm = Local::now().format("%H:%M").to_string();
    let jobs: Vec<(&'static str, ticklite_core::TelegramPrefsDto, String)> = {
        let Ok(db) = state_db.lock() else { return };
        let tg = db.get_telegram_prefs().unwrap_or_default();
        if !tg.enabled || tg.bot_token.trim().is_empty() || tg.chat_id.trim().is_empty() {
            return;
        }
        let ap = db.get_app_prefs().unwrap_or_default();
        if ap.jedi_mode == "off" {
            return;
        }
        let is_en = ap.language == "en";
        let mut out = Vec::new();
        if tg.jedi_morning_anchor_enabled && hhmm_reached(&now_hhmm, &tg.jedi_morning_time) {
            let sent = db.get_setting("jedi_tg_morning_sent_day").ok().flatten().unwrap_or_default();
            if sent != today_key {
                let lim = ap.jedi_must_today_limit.clamp(1, 10);
                if let Ok(anchor) = ticklite_core::jedi::get_jedi_today_anchor(&db, lim as usize, None) {
                    let msg = ticklite_core::telegram::render_jedi_morning_anchor(&anchor, lim, is_en);
                    out.push(("jedi_tg_morning_sent_day", tg.clone(), msg));
                }
            }
        }
        if tg.jedi_evening_crowbar_enabled && hhmm_reached(&now_hhmm, &tg.jedi_evening_time) {
            let sent = db.get_setting("jedi_tg_evening_sent_day").ok().flatten().unwrap_or_default();
            if sent != today_key {
                let msg = ticklite_core::telegram::render_jedi_evening_crowbar(is_en);
                out.push(("jedi_tg_evening_sent_day", tg.clone(), msg));
            }
        }
        out
    };
    if jobs.is_empty() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        for (setting_key, tg_prefs, text) in jobs {
            let res = send_telegram_message(&tg_prefs, &text).await;
            if res.ok {
                if let Ok(db) = state_db.lock() {
                    let _ = db.set_setting(setting_key, &today_key);
                }
                diag::log_trace("telegram", "jedi_digest_sent", setting_key, serde_json::json!({ "day": today_key }));
            } else if let Some(err) = res.error {
                diag::log_err("telegram.jedi_digest", &format!("{setting_key}: {err}"));
            }
        }
    });
}

#[cfg(desktop)]
fn poll_jedi_telegram_inbound(app: AppHandle, state_db: Arc<Mutex<Database>>) {
    if TG_INBOUND_BUSY.load(Ordering::SeqCst) {
        return;
    }
    let backoff_lock = TG_INBOUND_BACKOFF_UNTIL.get_or_init(|| Mutex::new(None));
    if let Ok(g) = backoff_lock.lock() {
        if let Some(until) = *g {
            if Instant::now() < until {
                return;
            }
        }
    }
    let (tg, is_en, last_update_id) = {
        let Ok(db) = state_db.lock() else { return };
        let tg = db.get_telegram_prefs().unwrap_or_default();
        if !tg.enabled
            || !tg.jedi_inbound_polling_enabled
            || tg.bot_token.trim().is_empty()
            || tg.chat_id.trim().is_empty()
        {
            return;
        }
        let ap = db.get_app_prefs().unwrap_or_default();
        if ap.jedi_mode == "off" {
            return;
        }
        let is_en = ap.language == "en";
        let last_id: i64 = db
            .get_setting("jedi_tg_last_update_id")
            .ok()
            .flatten()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        (tg, is_en, last_id)
    };

    TG_INBOUND_BUSY.store(true, Ordering::SeqCst);
    tauri::async_runtime::spawn(async move {
        let _guard = scopeguard_reset(&TG_INBOUND_BUSY);
        // On first activation (last_update_id == 0), skip old chat history using offset=-1&limit=1.
        let (req_offset, req_limit, is_bootstrap) = if last_update_id == 0 {
            (Some(-1), 1, true)
        } else {
            (Some(last_update_id), 20, false)
        };
        match ticklite_core::telegram::fetch_telegram_updates(&tg, req_offset, req_limit).await {
            ticklite_core::telegram::TelegramUpdatesResult::Conflict409(msg) => {
                diag::log_err("telegram.get_updates.409", &msg);
                if let Ok(mut g) = TG_INBOUND_BACKOFF_UNTIL.get_or_init(|| Mutex::new(None)).lock() {
                    *g = Some(Instant::now() + std::time::Duration::from_secs(600));
                }
            }
            ticklite_core::telegram::TelegramUpdatesResult::Err(err) => {
                diag::log_err("telegram.get_updates", &err);
            }
            ticklite_core::telegram::TelegramUpdatesResult::Ok(updates) => {
                if is_bootstrap {
                    let next_off = updates.iter().map(|u| u.update_id + 1).max().unwrap_or(1);
                    if let Ok(db) = state_db.lock() {
                        let _ = db.set_setting("jedi_tg_last_update_id", &next_off.to_string());
                    }
                    return;
                }
                let configured_chat = tg.chat_id.trim();
                let mut max_seen = last_update_id;
                let mut replies = Vec::new();
                let mut changed_any = false;
                for u in updates {
                    if u.update_id + 1 > max_seen {
                        max_seen = u.update_id + 1;
                    }
                    // Strict chat_id guard
                    if u.chat_id.trim() != configured_chat {
                        continue;
                    }
                    match ticklite_core::telegram::parse_telegram_inbound_text(&u.text) {
                        ticklite_core::telegram::TelegramInboundAction::IgnoreCommand
                        | ticklite_core::telegram::TelegramInboundAction::Empty => {}
                        ticklite_core::telegram::TelegramInboundAction::Gratitude(line) => {
                            if let Ok(mut db) = state_db.lock() {
                                let day_key = ticklite_core::jedi::local_today_key(None);
                                let mut refl = db.get_jedi_reflection(&day_key).unwrap_or_default();
                                refl.day_key = day_key;
                                refl.gratitude_yesterday =
                                    ticklite_core::telegram::append_gratitude_line(
                                        &refl.gratitude_yesterday,
                                        &line,
                                    );
                                if db.save_jedi_reflection(&refl).is_ok() {
                                    changed_any = true;
                                    replies.push(if is_en {
                                        "✓ Saved to \"Thanks to yesterday's self\"".to_string()
                                    } else {
                                        "✓ Записано в «Спасибо вчерашнему себе»".to_string()
                                    });
                                }
                            }
                        }
                        ticklite_core::telegram::TelegramInboundAction::InboxTask(title) => {
                            if let Ok(mut db) = state_db.lock() {
                                let inbox_uid = db.default_inbox_uid().unwrap_or_else(|_| "inbox".into());
                                let created = db.upsert_item(ticklite_core::db::UpsertItemInput {
                                    uid: None,
                                    kind: Some("task".into()),
                                    title,
                                    desc: None,
                                    content: None,
                                    list_uid: inbox_uid,
                                    section_uid: None,
                                    parent_uid: None,
                                    priority: None,
                                    pinned: Some(false),
                                    tags: vec![],
                                    start_at: None,
                                    due_at: None,
                                    all_day: Some(true),
                                    timezone: None,
                                    repeat_rrule: None,
                                    reminders: None,
                                });
                                if created.is_ok() {
                                    changed_any = true;
                                    replies.push(if is_en {
                                        "✓ Added to Inbox".to_string()
                                    } else {
                                        "✓ Добавлено во Входящие".to_string()
                                    });
                                }
                            }
                        }
                    }
                }
                if max_seen > last_update_id {
                    if let Ok(db) = state_db.lock() {
                        let _ = db.set_setting("jedi_tg_last_update_id", &max_seen.to_string());
                    }
                }
                if changed_any {
                    let _ = app.emit("items:changed", "telegram_jedi");
                }
                for reply in replies {
                    let _ = send_telegram_message(&tg, &reply).await;
                }
            }
        }
    });
}

#[cfg(desktop)]
struct AtomicReset<'a>(&'a AtomicBool);
#[cfg(desktop)]
impl Drop for AtomicReset<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
#[cfg(desktop)]
fn scopeguard_reset(flag: &AtomicBool) -> AtomicReset<'_> {
    AtomicReset(flag)
}

#[cfg(desktop)]
fn resolve_desktop_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Desktop PC".to_string())
}

#[cfg(desktop)]
fn spawn_remote_ai_worker(app: AppHandle) {
    let busy = Arc::new(AtomicBool::new(false));
    tauri::async_runtime::spawn(async move {
        let mut cached_cfg: Option<(String, String, String, std::path::PathBuf, ticklite_core::AiPrefsDto)> = None;
        let mut last_cfg_load: Option<Instant> = None;
        let mut cached_provider = String::new();
        let mut cached_models_json = "[]".to_string();
        let mut last_discovery: Option<Instant> = None;
        let mut last_heartbeat: Option<Instant> = None;
        let mut hb_error_logged = false;
        let mut idle_backoff_secs: u64 = 5;
        let device_name = resolve_desktop_device_name();

        loop {
            tokio::time::sleep(std::time::Duration::from_secs(idle_backoff_secs)).await;

            if app.state::<SharedState>().demo_mode.load(Ordering::SeqCst) {
                idle_backoff_secs = 15;
                continue;
            }

            let need_cfg_reload = REMOTE_AI_PREFS_DIRTY.swap(false, Ordering::SeqCst)
                || cached_cfg.is_none()
                || last_cfg_load
                    .map(|t| t.elapsed() >= std::time::Duration::from_secs(60))
                    .unwrap_or(true);
            if need_cfg_reload {
                let state = app.state::<SharedState>();
                cached_cfg = state.db.lock().ok().and_then(|db| {
                    let endpoint = db.get_setting("sync_endpoint").ok().flatten().unwrap_or_default();
                    let token = db.get_setting("sync_token").ok().flatten().unwrap_or_default();
                    let prefs = db.get_app_prefs().ok()?;
                    Some((
                        endpoint.trim().to_string(),
                        token.trim().to_string(),
                        db.device_id().to_string(),
                        db.db_path().to_path_buf(),
                        prefs.ai,
                    ))
                });
                last_cfg_load = Some(Instant::now());
            }

            let Some((ref endpoint, ref token, ref device_id, ref db_path, ref ai_prefs)) = cached_cfg else {
                idle_backoff_secs = 30;
                continue;
            };
            if endpoint.is_empty()
                || token.is_empty()
                || !ai_prefs.remote_relay_enabled
                || ai_prefs.provider_kind == "desktop_relay"
            {
                idle_backoff_secs = 30;
                continue;
            }

            let needs_discovery = cached_provider != ai_prefs.provider_kind
                || last_discovery
                    .map(|t| t.elapsed() >= std::time::Duration::from_secs(1800))
                    .unwrap_or(true);
            if needs_discovery {
                let api_base = if ai_prefs.api_base_url.trim().is_empty() {
                    None
                } else {
                    Some(ai_prefs.api_base_url.as_str())
                };
                let api_key = if ai_prefs.api_key.trim().is_empty() {
                    None
                } else {
                    Some(ai_prefs.api_key.as_str())
                };
                let mut disc =
                    crate::ai_runner::discover_models(&ai_prefs.provider_kind, api_base, api_key)
                        .await;
                crate::ai_runner::sort_ai_models(&mut disc.models);
                cached_provider = ai_prefs.provider_kind.clone();
                cached_models_json =
                    serde_json::to_string(&disc.models).unwrap_or_else(|_| "[]".into());
                last_discovery = Some(Instant::now());
            }

            // Server AI_WORKER_ONLINE_TTL_MS = 45s -> heartbeat every 20s + max sleep 15s keeps PC reliably online
            let needs_heartbeat = last_heartbeat
                .map(|t| t.elapsed() >= std::time::Duration::from_secs(20))
                .unwrap_or(true);
            if needs_heartbeat {
                let hb = AiWorkerHeartbeatReq {
                    device_id: device_id.clone(),
                    device_name: device_name.clone(),
                    provider_kind: ai_prefs.provider_kind.clone(),
                    model_id: ai_prefs.model_id.clone(),
                    models_json: cached_models_json.clone(),
                };
                match post_ai_worker_heartbeat(endpoint, token, &hb).await {
                    Ok(()) => {
                        hb_error_logged = false;
                        last_heartbeat = Some(Instant::now());
                    }
                    Err(e) => {
                        last_heartbeat = Some(Instant::now());
                        if !hb_error_logged {
                            diag::log_err("ai_relay.heartbeat", &e);
                            hb_error_logged = true;
                        }
                        idle_backoff_secs = 15;
                        continue;
                    }
                }
            }

            if busy.load(Ordering::SeqCst) {
                idle_backoff_secs = 5;
                continue;
            }

            match claim_remote_ai_job(endpoint, token, device_id).await {
                Ok(Some(job)) => {
                    idle_backoff_secs = 2;
                    if busy
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        let app_job = app.clone();
                        let ep_job = endpoint.clone();
                        let tok_job = token.clone();
                        let dev_job = device_id.clone();
                        let db_path_job = db_path.clone();
                        let prefs_job = ai_prefs.clone();
                        let busy_job = Arc::clone(&busy);
                        tauri::async_runtime::spawn(async move {
                            execute_remote_ai_job(
                                app_job,
                                ep_job,
                                tok_job,
                                dev_job,
                                db_path_job,
                                prefs_job,
                                job,
                            )
                            .await;
                            busy_job.store(false, Ordering::SeqCst);
                        });
                    }
                }
                Ok(None) => {
                    idle_backoff_secs = match idle_backoff_secs {
                        0..=4 => 5,
                        5..=9 => 10,
                        _ => 15,
                    };
                }
                Err(e) => {
                    idle_backoff_secs = 15;
                    if !hb_error_logged {
                        diag::log_err("ai_relay.claim", &e);
                        hb_error_logged = true;
                    }
                }
            }
        }
    });
}

#[cfg(desktop)]
async fn execute_remote_ai_job(
    app: AppHandle,
    endpoint: String,
    token: String,
    device_id: String,
    db_path: std::path::PathBuf,
    mut ai_prefs: ticklite_core::AiPrefsDto,
    job: RemoteAiJobDto,
) {
    let job_id = job.id.clone();
    let job_started = Instant::now();
    diag::log_trace(
        "ai_relay",
        "job_start",
        "Executing remote AI job",
        serde_json::json!({
            "job_id": job_id,
            "requester_device_id": job.requester_device_id,
            "scope": job.scope,
            "model_id": job.model_id,
            "effort": job.effort,
        }),
    );
    let _ = push_remote_ai_job_progress(
        &endpoint,
        &token,
        &job_id,
        "ПК принял задачу — синхронизация базы...",
    )
    .await;

    // Best-effort pull before reading context so desktop sees the newest mobile tasks.
    if let Ok(mut sync_db) = Database::open(&db_path, &device_id) {
        if let Ok(rep) = run_sync_cycle(&mut sync_db, &endpoint, &token).await {
            if rep.applied_ops > 0 {
                let _ = app.emit("items:changed", "sync_pull");
            }
        }
    }

    if let Some(m) = job.model_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        ai_prefs.model_id = m.to_string();
    }
    if let Some(ef) = job.effort.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        ai_prefs.effort = ef.to_string();
    }
    if ai_prefs.model_id.trim().is_empty() {
        ai_prefs.model_id = "gemini-4-neon-high".into();
    }

    let built = {
        let state = app.state::<SharedState>();
        let ctx_res = state.db.lock().ok().and_then(|db| {
            build_context_payload(
                &db,
                &job.scope,
                job.scope_id.as_deref(),
                job.exclude_protected,
                50,
            )
            .ok()
        });
        let ctx_val = ctx_res.or_else(|| {
            job.context_fallback_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
        });
        match ctx_val {
            Some(ctx) => {
                let sys = job
                    .custom_system_prompt
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .or(Some(ai_prefs.custom_system_prompt.as_str()));
                let full_prompt = build_agent_prompt(&job.prompt, &ctx, sys);
                let schema = build_changeset_json_schema();
                let est = estimate_tokens(&full_prompt) + estimate_tokens(&schema.to_string());
                Ok((full_prompt, schema, est))
            }
            None => Err("Не удалось построить контекст задачи на ПК.".to_string()),
        }
    };

    let (full_prompt, schema, est_input_tokens) = match built {
        Ok(v) => v,
        Err(err_msg) => {
            let _ = complete_remote_ai_job(
                &endpoint,
                &token,
                &job_id,
                &RemoteAiJobCompleteReq {
                    status: "failed".into(),
                    result_json: None,
                    error: Some(err_msg),
                },
            )
            .await;
            return;
        }
    };

    let prog_queue: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let prog_done = Arc::new(AtomicBool::new(false));
    let cancelled_flag = Arc::new(AtomicBool::new(false));

    let q_listener = Arc::clone(&prog_queue);
    let jid_listener = job_id.clone();
    let listener_id = app.listen("ai:progress", move |event| {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(event.payload()) {
            if val.get("run_id").and_then(|v| v.as_str()) == Some(jid_listener.as_str()) {
                if let Some(line) = val
                    .get("line")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Ok(mut q) = q_listener.lock() {
                        if q.len() < 40 {
                            q.push(line.chars().take(350).collect());
                        }
                    }
                }
            }
        }
    });

    let q_fwd = Arc::clone(&prog_queue);
    let done_fwd = Arc::clone(&prog_done);
    let cancel_fwd = Arc::clone(&cancelled_flag);
    let ep_fwd = endpoint.clone();
    let tok_fwd = token.clone();
    let jid_fwd = job_id.clone();
    let fwd_handle = tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
        let mut idle_ticks: u32 = 0;
        loop {
            tick.tick().await;
            let batch: Vec<String> = q_fwd
                .lock()
                .ok()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            if batch.is_empty() {
                idle_ticks = idle_ticks.saturating_add(1);
                // Only send empty cancel-check every ~2s (4th tick) to avoid VPS spam.
                if idle_ticks % 4 != 0 && !done_fwd.load(Ordering::SeqCst) {
                    continue;
                }
            } else {
                idle_ticks = 0;
            }
            let msg = if !batch.is_empty() {
                batch.join(" ")
            } else {
                String::new()
            };
            if let Ok(cancelled) = push_remote_ai_job_progress(&ep_fwd, &tok_fwd, &jid_fwd, &msg).await
            {
                if cancelled {
                    cancel_fwd.store(true, Ordering::SeqCst);
                    let _ = crate::ai_runner::cancel_ai_run(&jid_fwd);
                    break;
                }
            }
            if done_fwd.load(Ordering::SeqCst) {
                break;
            }
        }
    });

    let res = crate::ai_runner::run_ai_proposal(
        &app,
        &ai_prefs,
        &job_id,
        &full_prompt,
        &schema,
        None,
    )
    .await;

    app.unlisten(listener_id);
    prog_done.store(true, Ordering::SeqCst);
    fwd_handle.abort();

    if cancelled_flag.load(Ordering::SeqCst) {
        return;
    }

    match res {
        Ok((raw_output, next_sid, changeset)) => {
            let diff_res = {
                let state = app.state::<SharedState>();
                state
                    .db
                    .lock()
                    .map_err(|e| e.to_string())
                    .and_then(|mut db| {
                        let d = preview_changeset(&db, &changeset).map_err(|e| e.to_string())?;
                        let _ = record_proposed_agent_run(
                            &mut db,
                            &job_id,
                            &ai_prefs.provider_kind,
                            &ai_prefs.model_id,
                            next_sid.as_deref(),
                            &job.scope,
                            job.scope_id.as_deref(),
                            &job.prompt,
                            &changeset,
                            &d,
                            est_input_tokens,
                            Some(&job.requester_device_id),
                        );
                        Ok(d)
                    })
            };
            match diff_res {
                Ok(diff) => {
                    let _ = app.emit(
                        "ai:proposal_ready",
                        serde_json::json!({
                            "run_id": job_id,
                            "summary": changeset.summary,
                            "ops_count": changeset.ops.len(),
                            "scope": job.scope,
                            "source_device": job.requester_device_id,
                        }),
                    );
                    diag::log_trace(
                        "ai_relay",
                        "job_done",
                        "Remote AI job completed",
                        serde_json::json!({
                            "job_id": job_id,
                            "status": "completed",
                            "model_id": ai_prefs.model_id,
                            "duration_ms": job_started.elapsed().as_millis() as u64,
                            "ops_count": changeset.ops.len(),
                        }),
                    );
                    let resp = AiProposalResponseDto {
                        run_id: job_id.clone(),
                        provider: ai_prefs.provider_kind,
                        model_id: ai_prefs.model_id,
                        session_id: next_sid,
                        changeset,
                        diff,
                        raw_output,
                        est_input_tokens,
                    };
                    let result_json = serde_json::to_string(&resp).ok();
                    let _ = complete_remote_ai_job(
                        &endpoint,
                        &token,
                        &job_id,
                        &RemoteAiJobCompleteReq {
                            status: "completed".into(),
                            result_json,
                            error: None,
                        },
                    )
                    .await;
                }
                Err(err_msg) => {
                    diag::log_trace(
                        "ai_relay",
                        "job_done",
                        "Remote AI job preview failed",
                        serde_json::json!({
                            "job_id": job_id,
                            "status": "failed",
                            "duration_ms": job_started.elapsed().as_millis() as u64,
                            "error": err_msg,
                        }),
                    );
                    let _ = complete_remote_ai_job(
                        &endpoint,
                        &token,
                        &job_id,
                        &RemoteAiJobCompleteReq {
                            status: "failed".into(),
                            result_json: None,
                            error: Some(err_msg),
                        },
                    )
                    .await;
                }
            }
        }
        Err(err_msg) => {
            diag::log_err("ai_relay.execute", &err_msg);
            diag::log_trace(
                "ai_relay",
                "job_done",
                "Remote AI job failed",
                serde_json::json!({
                    "job_id": job_id,
                    "status": "failed",
                    "model_id": ai_prefs.model_id,
                    "duration_ms": job_started.elapsed().as_millis() as u64,
                    "error": err_msg,
                }),
            );
            {
                let state = app.state::<SharedState>();
                if let Ok(mut db) = state.db.lock() {
                    let _ = record_failed_agent_run(
                        &mut db,
                        &job_id,
                        &ai_prefs.provider_kind,
                        &ai_prefs.model_id,
                        &job.prompt,
                        &err_msg,
                        Some(&job.requester_device_id),
                    );
                };
            }
            let _ = complete_remote_ai_job(
                &endpoint,
                &token,
                &job_id,
                &RemoteAiJobCompleteReq {
                    status: "failed".into(),
                    result_json: None,
                    error: Some(err_msg),
                },
            )
            .await;
        }
    }
}
