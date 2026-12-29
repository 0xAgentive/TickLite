use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::models::{JediTodayAnchorDto, TelegramPrefsDto, TelegramSendResultDto};

const PROXY_PREFER_TTL: Duration = Duration::from_secs(600);
static PREFER_PROXY_UNTIL: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelegramTransport {
    Direct,
    ExplicitProxy(String),
    SystemDefault,
}

pub fn build_telegram_transport_plan(
    proxy_fallback_url: &str,
    prefer_proxy: bool,
) -> Vec<TelegramTransport> {
    let proxy = proxy_fallback_url.trim();
    if proxy.is_empty() {
        vec![TelegramTransport::Direct, TelegramTransport::SystemDefault]
    } else if prefer_proxy {
        vec![
            TelegramTransport::ExplicitProxy(proxy.to_string()),
            TelegramTransport::Direct,
        ]
    } else {
        vec![
            TelegramTransport::Direct,
            TelegramTransport::ExplicitProxy(proxy.to_string()),
        ]
    }
}

fn should_prefer_proxy(now: Instant) -> bool {
    let lock = PREFER_PROXY_UNTIL.get_or_init(|| Mutex::new(None));
    if let Ok(g) = lock.lock() {
        if let Some(until) = *g {
            return now < until;
        }
    }
    false
}

fn set_prefer_proxy(enabled: bool, now: Instant) {
    let lock = PREFER_PROXY_UNTIL.get_or_init(|| Mutex::new(None));
    if let Ok(mut g) = lock.lock() {
        *g = if enabled {
            Some(now + PROXY_PREFER_TTL)
        } else {
            None
        };
    }
}

#[derive(Debug, Clone)]
pub struct TelegramEventContext {
    pub event_key: String, // "pomo_start" | "pomo_end" | "break_start" | "break_end" | "pomo_stop" | "stopwatch_end" | "task_reminder"
    pub emoji: String,
    pub event_label: String,
    pub task: String,
    pub duration: String,
    pub time: String,
    pub list: String,
    pub due: String,
    pub cycle: u32,
    pub today_pomo: i64,
}

impl TelegramEventContext {
    pub fn is_event_enabled(&self, prefs: &TelegramPrefsDto) -> bool {
        match self.event_key.as_str() {
            "pomo_start" => prefs.events.pomo_start,
            "pomo_end" => prefs.events.pomo_end,
            "break_start" => prefs.events.break_start,
            "break_end" => prefs.events.break_end,
            "pomo_stop" => prefs.events.pomo_stop,
            "stopwatch_end" => prefs.events.stopwatch_end,
            "task_reminder" => prefs.events.task_reminder,
            _ => true,
        }
    }
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn preset_template(preset: &str) -> &'static str {
    match preset {
        "detailed" => "{emoji} <b>{event}</b> · {time}\n📌 {task}\n📂 {list} · ⏱ {duration} · 🍅 #{cycle}",
        "minimal" => "{emoji} {event} — {task} ({duration})",
        _ => "{emoji} TickLite: {event} ({duration})\n📌 {task}",
    }
}

pub fn render_telegram_message(prefs: &TelegramPrefsDto, ctx: &TelegramEventContext) -> String {
    let raw_tpl = if prefs.per_event_templates {
        prefs
            .event_templates
            .get(&ctx.event_key)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if prefs.template.trim().is_empty() {
                    preset_template(&prefs.format_preset)
                } else {
                    prefs.template.as_str()
                }
            })
    } else if prefs.template.trim().is_empty() {
        preset_template(&prefs.format_preset)
    } else {
        prefs.template.as_str()
    };

    let task_esc = html_escape(ctx.task.trim());
    let list_esc = html_escape(ctx.list.trim());
    let due_esc = html_escape(ctx.due.trim());

    let mut out_lines: Vec<String> = Vec::new();
    for line in raw_tpl.lines() {
        let had_task = line.contains("{task}");
        let had_list = line.contains("{list}");
        let had_due = line.contains("{due}");

        // Skip lines whose sole dynamic payload ({task} or {due}) is empty
        if had_task && task_esc.is_empty() && !line.contains("{event}") && !line.contains("{duration}") {
            continue;
        }
        if had_due && due_esc.is_empty() && !line.contains("{event}") && !line.contains("{task}") {
            continue;
        }

        let mut rendered = line
            .replace("{emoji}", &html_escape(&ctx.emoji))
            .replace("{event}", &html_escape(&ctx.event_label))
            .replace("{task}", &task_esc)
            .replace("{duration}", &html_escape(&ctx.duration))
            .replace("{time}", &html_escape(&ctx.time))
            .replace("{list}", &list_esc)
            .replace("{due}", &due_esc)
            .replace("{cycle}", &ctx.cycle.to_string())
            .replace("{today_pomo}", &ctx.today_pomo.to_string());

        // Clean common dangling separators if task/list/due was empty inside a multi-token line
        if had_task && task_esc.is_empty() {
            rendered = rendered.replace(" —  ", " ").replace(" — ", " ");
        }
        if had_list && list_esc.is_empty() {
            rendered = rendered.replace("📂  · ", "").replace("📂 · ", "");
        }
        if had_due && due_esc.is_empty() {
            rendered = rendered.replace("🗓  · ", "");
        }

        let trimmed_end = rendered.trim_end().to_string();
        if !trimmed_end.is_empty() {
            out_lines.push(trimmed_end);
        }
    }

    if out_lines.is_empty() {
        format!("{} TickLite: {}", html_escape(&ctx.emoji), html_escape(&ctx.event_label))
    } else {
        out_lines.join("\n")
    }
}

fn parse_hhmm_mins(s: &str) -> Option<u32> {
    let (h_s, m_s) = s.trim().split_once(':')?;
    let h: u32 = h_s.parse().ok()?;
    let m: u32 = m_s.parse().ok()?;
    if h < 24 && m < 60 {
        Some(h * 60 + m)
    } else {
        None
    }
}

pub fn is_in_quiet_hours(prefs: &TelegramPrefsDto, now_hhmm: &str) -> bool {
    if !prefs.quiet_hours_enabled {
        return false;
    }
    let (Some(now_m), Some(start_m), Some(end_m)) = (
        parse_hhmm_mins(now_hhmm),
        parse_hhmm_mins(&prefs.quiet_start),
        parse_hhmm_mins(&prefs.quiet_end),
    ) else {
        return false;
    };
    if start_m == end_m {
        return false;
    }
    if start_m < end_m {
        now_m >= start_m && now_m < end_m
    } else {
        now_m >= start_m || now_m < end_m
    }
}

/// Strictly outbound `sendMessage` transport (never calls `getUpdates`).
/// Uses a short 4s direct timeout and remembers working proxy fallback for 10 min
/// so notifications remain timely when direct egress is blocked.
pub async fn send_telegram_message(prefs: &TelegramPrefsDto, html_text: &str) -> TelegramSendResultDto {
    let token = prefs.bot_token.trim();
    let chat_id = prefs.chat_id.trim();
    if token.is_empty() || chat_id.is_empty() {
        return TelegramSendResultDto {
            ok: false,
            route: "unconfigured".into(),
            error: Some("Укажите Bot Token и Chat ID Telegram-бота".into()),
        };
    }

    let url = format!("https://api.telegram.org/bot{token}/sendMessage");
    let now_hhmm = chrono::Local::now().format("%H:%M").to_string();
    let quiet = is_in_quiet_hours(prefs, &now_hhmm);
    let payload = json!({
        "chat_id": chat_id,
        "text": html_text,
        "parse_mode": "HTML",
        "disable_web_page_preview": true,
        "disable_notification": quiet,
    });

    let now_inst = Instant::now();
    let plan = build_telegram_transport_plan(&prefs.proxy_fallback_url, should_prefer_proxy(now_inst));
    let mut errs: Vec<String> = Vec::new();

    for step in plan {
        let (route_label, builder, is_explicit_proxy) = match &step {
            TelegramTransport::Direct => (
                "direct".to_string(),
                reqwest::Client::builder()
                    .timeout(Duration::from_secs(4))
                    .no_proxy(),
                false,
            ),
            TelegramTransport::ExplicitProxy(proxy_url) => match reqwest::Proxy::all(proxy_url) {
                Ok(proxy) => (
                    format!("proxy ({proxy_url})"),
                    reqwest::Client::builder()
                        .timeout(Duration::from_secs(8))
                        .proxy(proxy),
                    true,
                ),
                Err(pe) => {
                    errs.push(format!("Proxy ({proxy_url}): {}", pe.without_url()));
                    continue;
                }
            },
            TelegramTransport::SystemDefault => (
                "system_proxy".to_string(),
                reqwest::Client::builder().timeout(Duration::from_secs(7)),
                false,
            ),
        };

        let client = match builder.build() {
            Ok(c) => c,
            Err(e) => {
                errs.push(format!("{route_label}: {e}"));
                continue;
            }
        };

        match client.post(&url).json(&payload).send().await {
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if status.is_success() {
                    set_prefer_proxy(is_explicit_proxy, Instant::now());
                    return TelegramSendResultDto {
                        ok: true,
                        route: route_label,
                        error: None,
                    };
                }
                let desc = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("description").and_then(|d| d.as_str()).map(String::from));
                return TelegramSendResultDto {
                    ok: false,
                    route: route_label,
                    error: Some(format!(
                        "Telegram API {status}: {}",
                        desc.unwrap_or_else(|| "ошибка запроса".into())
                    )),
                };
            }
            Err(e) => {
                errs.push(format!("{route_label}: {}", e.without_url()));
            }
        }
    }

    TelegramSendResultDto {
        ok: false,
        route: "failed".into(),
        error: Some(errs.join("; ")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelegramInboundAction {
    IgnoreCommand,
    Empty,
    Gratitude(String),
    InboxTask(String),
}

#[derive(Debug, Clone)]
pub struct TelegramUpdateMsg {
    pub update_id: i64,
    pub chat_id: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub enum TelegramUpdatesResult {
    Ok(Vec<TelegramUpdateMsg>),
    Conflict409(String),
    Err(String),
}

pub fn render_jedi_morning_anchor(anchor: &JediTodayAnchorDto, limit: u32, is_en: bool) -> String {
    if anchor.is_no_list_day {
        return if is_en {
            "🌿 <b>No-List Day is active</b>\nRest calmly — urgent items can wait in Inbox if anything pops up.".into()
        } else {
            "🌿 <b>Сегодня «День без списка задач»</b>\nМожно спокойно отдохнуть — если что-то всплывёт, просто ответь сюда, оно упадёт во Входящие.".into()
        };
    }
    let list_lines = if anchor.tasks.is_empty() {
        if is_en {
            "— (empty — pick 1 task from This Week or enjoy the quiet)".to_string()
        } else {
            "— (пусто — можно отдохнуть или добрать 1 задачу из «На этой неделе»)".to_string()
        }
    } else {
        anchor
            .tasks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                format!(
                    "{}. {} {}",
                    i + 1,
                    crate::jedi::kano_emoji(t.is_green, &t.priority),
                    html_escape(&t.title)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    if is_en {
        format!(
            "🌱 Good morning!\nIf energy allows, start with 15–30 min on one 🟢 Toward Goal task before mail and chats.\n\nFocus Today ({} · rec. up to {}, pace ~{:.1}/day):\n{}\n\nIf something \"urgent\" pops up — reply here and it goes straight to TickLite Inbox.",
            anchor.must_today_count, limit, anchor.historical_median, list_lines
        )
    } else {
        format!(
            "🌱 Доброе утро!\nЕсли силы позволяют — начнём день с 15–30 мин по одной задаче «🟢 К цели» до почты и чатов.\n\nГлавные на сегодня ({} · рек. до {}, ваш темп ~{:.1}/день):\n{}\n\nЕсли прилетит «срочное» — просто ответь сюда, оно сразу упадёт во Входящие TickLite.",
            anchor.must_today_count, limit, anchor.historical_median, list_lines
        )
    }
}

pub fn render_jedi_evening_crowbar(is_en: bool) -> String {
    if is_en {
        "🧠 Evening brain dump (90 sec)\nRewind your day backwards: what did you nearly forget so it won't pop up at 3 AM?\n— Reply with anything that surfaces (goes to Inbox).\n\n🙏 And 1 line: what are you grateful to yesterday's self for?\n(Start with \"Thanks: …\" to save to your Diary).".into()
    } else {
        "🧠 Вечерняя выгрузка мыслей (90 сек)\nПромотай день задом наперёд: что ты чуть не забыл, чтобы оно не всплыло в 3 часа ночи?\n— Напиши ответом всё, что всплыло (упадёт во Входящие).\n\n🙏 И 1 строка: за что ты сегодня благодарен себе вчерашнему?\n(Начни сообщение с «Спасибо: …» — запишется в Дневник).".into()
    }
}

pub fn parse_telegram_inbound_text(text: &str) -> TelegramInboundAction {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return TelegramInboundAction::Empty;
    }
    if trimmed.starts_with('/') {
        return TelegramInboundAction::IgnoreCommand;
    }
    let lc = trimmed.to_lowercase();
    for pfx in ["спасибо:", "благодарен:", "благодарна:", "thanks:", "thank you:"] {
        if lc.starts_with(pfx) {
            let rest = trimmed[pfx.len()..].trim().to_string();
            return if rest.is_empty() {
                TelegramInboundAction::Empty
            } else {
                TelegramInboundAction::Gratitude(rest)
            };
        }
    }
    TelegramInboundAction::InboxTask(trimmed.to_string())
}

pub fn append_gratitude_line(existing: &str, new_line: &str) -> String {
    let clean_new = new_line.trim();
    if clean_new.is_empty() {
        return existing.to_string();
    }
    let clean_old = existing.trim();
    if clean_old.is_empty() {
        clean_new.to_string()
    } else {
        format!("{clean_old}\n{clean_new}")
    }
}

pub fn apply_jedi_morning_anchor_format(
    prefs: &TelegramPrefsDto,
    anchor: &JediTodayAnchorDto,
    limit: u32,
    is_en: bool,
) -> (String, bool) {
    let _ = prefs;
    (render_jedi_morning_anchor(anchor, limit, is_en), !anchor.is_no_list_day)
}

/// Fetches Telegram updates for explicit opt-in Jedi inbound capture (`Спасибо:` / `Inbox`).
/// Reuses direct/proxy transport plan and explicitly surfaces HTTP `409 Conflict` for backoff.
pub async fn fetch_telegram_updates(
    prefs: &TelegramPrefsDto,
    offset: Option<i64>,
    limit: u32,
) -> TelegramUpdatesResult {
    let token = prefs.bot_token.trim();
    if token.is_empty() {
        return TelegramUpdatesResult::Err("Bot token empty".into());
    }
    let mut url = format!(
        "https://api.telegram.org/bot{token}/getUpdates?limit={}&allowed_updates=%5B%22message%22%5D",
        limit.clamp(1, 50)
    );
    if let Some(off) = offset {
        url.push_str(&format!("&offset={off}"));
    }
    let plan = build_telegram_transport_plan(&prefs.proxy_fallback_url, should_prefer_proxy(Instant::now()));
    let mut errs = Vec::new();
    for step in plan {
        let (label, builder, is_explicit_proxy) = match &step {
            TelegramTransport::Direct => (
                "direct".to_string(),
                reqwest::Client::builder().timeout(Duration::from_secs(5)).no_proxy(),
                false,
            ),
            TelegramTransport::ExplicitProxy(proxy_url) => match reqwest::Proxy::all(proxy_url) {
                Ok(proxy) => (
                    format!("proxy ({proxy_url})"),
                    reqwest::Client::builder().timeout(Duration::from_secs(8)).proxy(proxy),
                    true,
                ),
                Err(pe) => {
                    errs.push(format!("Proxy: {}", pe.without_url()));
                    continue;
                }
            },
            TelegramTransport::SystemDefault => (
                "system_proxy".to_string(),
                reqwest::Client::builder().timeout(Duration::from_secs(8)),
                false,
            ),
        };
        let Ok(client) = builder.build() else {
            continue;
        };
        match client.get(&url).send().await {
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if status.as_u16() == 409 {
                    return TelegramUpdatesResult::Conflict409(format!(
                        "Telegram 409 Conflict ({label}): another poller/webhook is active on this bot token"
                    ));
                }
                if !status.is_success() {
                    return TelegramUpdatesResult::Err(format!("Telegram getUpdates HTTP {status}"));
                }
                set_prefer_proxy(is_explicit_proxy, Instant::now());
                let parsed: serde_json::Value = match serde_json::from_str(&body) {
                    Ok(v) => v,
                    Err(e) => return TelegramUpdatesResult::Err(format!("Invalid JSON: {e}")),
                };
                let mut out = Vec::new();
                if let Some(arr) = parsed.get("result").and_then(|v| v.as_array()) {
                    for u in arr {
                        let Some(uid) = u.get("update_id").and_then(|v| v.as_i64()) else { continue };
                        let Some(msg) = u.get("message") else { continue };
                        let chat_id = msg
                            .get("chat")
                            .and_then(|c| c.get("id"))
                            .map(|id| id.to_string().trim_matches('"').to_string())
                            .unwrap_or_default();
                        let text = msg
                            .get("text")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        out.push(TelegramUpdateMsg {
                            update_id: uid,
                            chat_id,
                            text,
                        });
                    }
                }
                return TelegramUpdatesResult::Ok(out);
            }
            Err(e) => errs.push(format!("{label}: {}", e.without_url())),
        }
    }
    TelegramUpdatesResult::Err(errs.join("; "))
}

/// Optional one-click local detection from Antigravity bridge config if present on this PC.
pub fn detect_local_bridge_telegram_creds() -> Option<(String, String)> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let cfg_path = PathBuf::from(home)
        .join(".gemini")
        .join("antigravity")
        .join("companion_bridge_config.json");
    let raw = std::fs::read_to_string(cfg_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let tg = val.get("telegram")?;
    let token = tg.get("botToken").and_then(|v| v.as_str())?.trim().to_string();
    let chat_id = tg.get("chatId")?.to_string().trim_matches('"').trim().to_string();
    if token.is_empty() || chat_id.is_empty() {
        None
    } else {
        Some((token, chat_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ctx(task: &str) -> TelegramEventContext {
        TelegramEventContext {
            event_key: "pomo_start".into(),
            emoji: "🍅".into(),
            event_label: "Фокус запущен".into(),
            task: task.into(),
            duration: "25 мин".into(),
            time: "14:50".into(),
            list: "tools".into(),
            due: "".into(),
            cycle: 3,
            today_pomo: 4,
        }
    }

    #[test]
    fn renders_html_escaped_and_prunes_empty_task_line() {
        let prefs = TelegramPrefsDto::default();
        let msg1 = render_telegram_message(&prefs, &sample_ctx("Fix <script> & bug"));
        assert_eq!(
            msg1,
            "🍅 TickLite: Фокус запущен (25 мин)\n📌 Fix &lt;script&gt; &amp; bug"
        );

        let msg2 = render_telegram_message(&prefs, &sample_ctx(""));
        assert_eq!(msg2, "🍅 TickLite: Фокус запущен (25 мин)");
    }

    #[test]
    fn supports_per_event_override_and_quiet_hours_wraparound() {
        let mut prefs = TelegramPrefsDto::default();
        prefs.per_event_templates = true;
        prefs.event_templates.insert("pomo_start".into(), "🚀 START {task}".into());
        let msg = render_telegram_message(&prefs, &sample_ctx("Deep Work"));
        assert_eq!(msg, "🚀 START Deep Work");

        prefs.quiet_hours_enabled = true;
        prefs.quiet_start = "23:00".into();
        prefs.quiet_end = "08:00".into();
        assert!(is_in_quiet_hours(&prefs, "23:30"));
        assert!(is_in_quiet_hours(&prefs, "02:15"));
        assert!(!is_in_quiet_hours(&prefs, "14:00"));
    }

    #[test]
    fn transport_plan_prefers_proxy_when_cached() {
        let p_empty = build_telegram_transport_plan("", false);
        assert_eq!(p_empty, vec![TelegramTransport::Direct, TelegramTransport::SystemDefault]);

        let p_default = build_telegram_transport_plan("http://127.0.0.1:8080", false);
        assert_eq!(
            p_default,
            vec![
                TelegramTransport::Direct,
                TelegramTransport::ExplicitProxy("http://127.0.0.1:8080".into())
            ]
        );

        let p_cached = build_telegram_transport_plan("http://127.0.0.1:8080", true);
        assert_eq!(
            p_cached,
            vec![
                TelegramTransport::ExplicitProxy("http://127.0.0.1:8080".into()),
                TelegramTransport::Direct
            ]
        );
    }

    #[test]
    fn jedi_telegram_parser_and_gratitude_append() {
        assert_eq!(parse_telegram_inbound_text("/start"), TelegramInboundAction::IgnoreCommand);
        assert_eq!(parse_telegram_inbound_text("  /help arg"), TelegramInboundAction::IgnoreCommand);
        assert_eq!(parse_telegram_inbound_text("   "), TelegramInboundAction::Empty);
        assert_eq!(
            parse_telegram_inbound_text("Спасибо: лёг спать до 23:30"),
            TelegramInboundAction::Gratitude("лёг спать до 23:30".into())
        );
        assert_eq!(
            parse_telegram_inbound_text("благодарен: вынес мусор"),
            TelegramInboundAction::Gratitude("вынес мусор".into())
        );
        assert_eq!(
            parse_telegram_inbound_text("Купить молоко"),
            TelegramInboundAction::InboxTask("Купить молоко".into())
        );
        assert_eq!(append_gratitude_line("", "первая строка"), "первая строка");
        assert_eq!(
            append_gratitude_line("первая строка", "вторая строка"),
            "первая строка\nвторая строка"
        );
    }
}
