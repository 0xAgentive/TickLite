use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;

use crate::models::{TelegramPrefsDto, TelegramSendResultDto};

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
/// Tries direct HTTPS first, falling back to an optional user-configured HTTP proxy.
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

    // Attempt 1: direct
    let direct_err = match reqwest::Client::builder()
        .timeout(Duration::from_secs(7))
        .no_proxy()
        .build()
    {
        Ok(client) => match client.post(&url).json(&payload).send().await {
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if status.is_success() {
                    return TelegramSendResultDto {
                        ok: true,
                        route: "direct".into(),
                        error: None,
                    };
                }
                let ok_flag = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("description").and_then(|d| d.as_str()).map(String::from));
                return TelegramSendResultDto {
                    ok: false,
                    route: "direct".into(),
                    error: Some(format!(
                        "Telegram API {status}: {}",
                        ok_flag.unwrap_or_else(|| "ошибка запроса".into())
                    )),
                };
            }
            Err(e) => e.without_url().to_string(),
        },
        Err(e) => e.to_string(),
    };

    // Attempt 2: proxy fallback
    let proxy_url = prefs.proxy_fallback_url.trim();
    if !proxy_url.is_empty() {
        if let Ok(proxy) = reqwest::Proxy::all(proxy_url) {
            if let Ok(client) = reqwest::Client::builder()
                .timeout(Duration::from_secs(10))
                .proxy(proxy)
                .build()
            {
                match client.post(&url).json(&payload).send().await {
                    Ok(resp) => {
                        let status = resp.status();
                        let body = resp.text().await.unwrap_or_default();
                        if status.is_success() {
                            return TelegramSendResultDto {
                                ok: true,
                                route: format!("proxy ({proxy_url})"),
                                error: None,
                            };
                        }
                        let desc = serde_json::from_str::<serde_json::Value>(&body)
                            .ok()
                            .and_then(|v| v.get("description").and_then(|d| d.as_str()).map(String::from));
                        return TelegramSendResultDto {
                            ok: false,
                            route: format!("proxy ({proxy_url})"),
                            error: Some(format!(
                                "Telegram API {status}: {}",
                                desc.unwrap_or_else(|| "ошибка запроса".into())
                            )),
                        };
                    }
                    Err(pe) => {
                        return TelegramSendResultDto {
                            ok: false,
                            route: "failed".into(),
                            error: Some(format!(
                                "Direct: {direct_err}; Proxy ({proxy_url}): {}",
                                pe.without_url()
                            )),
                        };
                    }
                }
            }
        }
    }

    TelegramSendResultDto {
        ok: false,
        route: "failed".into(),
        error: Some(format!("Direct: {direct_err}")),
    }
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
}
