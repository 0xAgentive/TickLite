use chrono::{DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::recurrence::{clamp_ymd, parse_tz};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedQuickAdd {
    pub clean_title: String,
    pub due_at: Option<String>,
    pub all_day: bool,
    pub priority: String,
    pub tags: Vec<String>,
    pub list_hint: Option<String>,
    pub repeat_rrule: Option<String>,
    #[serde(default)]
    pub matched_text: Option<String>,
}

fn strip_punct(s: &str) -> &str {
    s.trim_start_matches(|c: char| matches!(c, '(' | '"'))
        .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | '?' | ')' | '"'))
}

/// Deterministic RU/EN quick-add NLP parser replacing TickTick's opaque `SmartDateDLL.dll`.
/// Extracts `#tags`, `!priority`, `~list`, RU/EN date & time expressions, relative offsets, and repeat phrases.
pub fn parse_quick_add(input: &str, now_utc: DateTime<Utc>, timezone: Option<&str>) -> ParsedQuickAdd {
    let tz = parse_tz(timezone);
    let local_now = now_utc.with_timezone(&tz);
    let today = local_now.date_naive();

    let mut tags: Vec<String> = Vec::new();
    let mut list_hint: Option<String> = None;
    let mut priority = "none".to_string();
    let mut date: Option<NaiveDate> = None;
    let mut time: Option<NaiveTime> = None;
    let mut repeat_rrule: Option<String> = None;
    let mut rel_offset_mins: Option<i64> = None;
    let mut matched_parts: Vec<String> = Vec::new();

    let raw_tokens: Vec<&str> = input.split_whitespace().collect();
    let mut keep_tokens: Vec<String> = Vec::with_capacity(raw_tokens.len());

    let mut i = 0;
    while i < raw_tokens.len() {
        let tok = raw_tokens[i];
        let trimmed_tok = strip_punct(tok);
        let lower = trimmed_tok.to_lowercase();

        // #tag (supports Cyrillic, Latin, underscore, dot, emoji)
        if let Some(tag_raw) = tok.strip_prefix('#') {
            let clean = strip_punct(tag_raw);
            if !clean.is_empty() {
                tags.push(clean.to_string());
                i += 1;
                continue;
            }
        }

        // ~list
        if let Some(list_raw) = tok.strip_prefix('~') {
            let clean = strip_punct(list_raw);
            if !clean.is_empty() {
                list_hint = Some(clean.to_string());
                i += 1;
                continue;
            }
        }

        // !priority
        let prio_tok = tok.trim_end_matches(|c: char| matches!(c, '.' | ',' | ';')).to_lowercase();
        if matches!(prio_tok.as_str(), "!3" | "!high" | "!высокий" | "!!!") {
            priority = "high".to_string();
            i += 1;
            continue;
        } else if matches!(prio_tok.as_str(), "!2" | "!med" | "!medium" | "!средний" | "!!") {
            priority = "medium".to_string();
            i += 1;
            continue;
        } else if matches!(prio_tok.as_str(), "!1" | "!low" | "!низкий") {
            priority = "low".to_string();
            i += 1;
            continue;
        }

        // Repeat phrases
        if matches!(lower.as_str(), "ежедневно" | "daily") {
            repeat_rrule = Some("RRULE:FREQ=DAILY;INTERVAL=1".to_string());
            if date.is_none() {
                date = Some(today);
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "еженедельно" | "weekly") {
            repeat_rrule = Some("RRULE:FREQ=WEEKLY;INTERVAL=1".to_string());
            if date.is_none() {
                date = Some(today);
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "ежемесячно" | "monthly") {
            repeat_rrule = Some("RRULE:FREQ=MONTHLY;INTERVAL=1".to_string());
            if date.is_none() {
                date = Some(today);
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        // "каждый день" / "every day" / "каждую пятницу"
        if matches!(lower.as_str(), "каждый" | "каждую" | "каждое" | "every") && i + 1 < raw_tokens.len() {
            let next_l = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if matches!(next_l.as_str(), "день" | "day") {
                repeat_rrule = Some("RRULE:FREQ=DAILY;INTERVAL=1".to_string());
                if date.is_none() {
                    date = Some(today);
                }
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if let Some((code, wd)) = parse_ru_en_weekday(&next_l) {
                repeat_rrule = Some(format!("RRULE:FREQ=WEEKLY;WKST=MO;INTERVAL=1;BYDAY={code}"));
                if date.is_none() {
                    date = Some(next_weekday(today, wd, true));
                }
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
        }

        // "через полчаса" / "через час" / "через неделю" / "через месяц"
        if matches!(lower.as_str(), "через" | "in") && i + 1 < raw_tokens.len() {
            let n1 = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if matches!(n1.as_str(), "полчаса" | "пол-часа") {
                rel_offset_mins = Some(30);
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if matches!(n1.as_str(), "час" | "hour") {
                rel_offset_mins = Some(60);
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if matches!(n1.as_str(), "неделю" | "недельку" | "week") {
                date = Some(today + Duration::weeks(1));
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if matches!(n1.as_str(), "месяц" | "month") {
                let total_m = today.year() * 12 + (today.month0() as i32) + 1;
                date = Some(clamp_ymd(total_m.div_euclid(12), (total_m.rem_euclid(12) + 1) as u32, today.day()));
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
        }

        // "через N минут/часов/дней/недель/месяцев"
        if matches!(lower.as_str(), "через" | "in") && i + 2 < raw_tokens.len() {
            if let Ok(n) = strip_punct(raw_tokens[i + 1]).parse::<i64>() {
                let unit = strip_punct(raw_tokens[i + 2]).to_lowercase();
                if unit.starts_with("мин") || unit == "м" || unit.starts_with("min") {
                    rel_offset_mins = Some(n.max(1));
                    matched_parts.push(format!("{tok} {} {}", raw_tokens[i + 1], raw_tokens[i + 2]));
                    i += 3;
                    continue;
                }
                if unit.starts_with("час") || unit == "ч" || unit.starts_with("hour") || unit == "h" {
                    rel_offset_mins = Some(n.max(1) * 60);
                    matched_parts.push(format!("{tok} {} {}", raw_tokens[i + 1], raw_tokens[i + 2]));
                    i += 3;
                    continue;
                }
                if unit.starts_with("дн") || unit.starts_with("ден") || unit == "д" || unit.starts_with("day") {
                    date = Some(today + Duration::days(n));
                    matched_parts.push(format!("{tok} {} {}", raw_tokens[i + 1], raw_tokens[i + 2]));
                    i += 3;
                    continue;
                }
                if unit.starts_with("нед") || unit.starts_with("week") {
                    date = Some(today + Duration::weeks(n));
                    matched_parts.push(format!("{tok} {} {}", raw_tokens[i + 1], raw_tokens[i + 2]));
                    i += 3;
                    continue;
                }
                if unit.starts_with("мес") || unit.starts_with("month") {
                    let total_m = today.year() * 12 + (today.month0() as i32) + (n as i32);
                    date = Some(clamp_ymd(total_m.div_euclid(12), (total_m.rem_euclid(12) + 1) as u32, today.day()));
                    matched_parts.push(format!("{tok} {} {}", raw_tokens[i + 1], raw_tokens[i + 2]));
                    i += 3;
                    continue;
                }
            }
        }

        // Russian day + month name: "18 декабря" / "18 дек" / "5 января 2027"
        if let Ok(day_num) = lower.parse::<u32>() {
            if (1..=31).contains(&day_num) && i + 1 < raw_tokens.len() {
                let mon_str = strip_punct(raw_tokens[i + 1]).to_lowercase();
                if let Some(month_num) = parse_ru_month(&mon_str) {
                    let mut consumed = 2;
                    let mut explicit_year: Option<i32> = None;
                    if i + 2 < raw_tokens.len() {
                        if let Ok(y) = strip_punct(raw_tokens[i + 2]).parse::<i32>() {
                            if (2020..=2100).contains(&y) {
                                explicit_year = Some(y);
                                consumed = 3;
                            }
                        }
                    }
                    let resolved = if let Some(y) = explicit_year {
                        NaiveDate::from_ymd_opt(y, month_num, day_num)
                    } else {
                        NaiveDate::from_ymd_opt(today.year(), month_num, day_num).map(|cand| {
                            if cand < today {
                                NaiveDate::from_ymd_opt(today.year() + 1, month_num, day_num).unwrap_or(cand)
                            } else {
                                cand
                            }
                        })
                    };
                    if let Some(d) = resolved {
                        date = Some(d);
                        matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                        i += consumed;
                        continue;
                    }
                }
            }
        }

        // "на выходных"
        if lower == "на" && i + 1 < raw_tokens.len() {
            let next_l = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if matches!(next_l.as_str(), "выходных" | "выходные") {
                date = Some(next_weekday(today, Weekday::Sat, true));
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
        }

        // Simple date keywords (punctuation-tolerant!)
        if matches!(lower.as_str(), "сегодня" | "today") {
            date = Some(today);
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "завтра" | "tomorrow") {
            date = Some(today + Duration::days(1));
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "послезавтра") {
            date = Some(today + Duration::days(2));
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        // Time-of-day hints
        if matches!(lower.as_str(), "утром" | "morning") && time.is_none() {
            time = NaiveTime::from_hms_opt(9, 0, 0);
            if date.is_none() {
                date = Some(today);
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "днём" | "днем" | "noon") && time.is_none() {
            time = NaiveTime::from_hms_opt(13, 0, 0);
            if date.is_none() {
                date = Some(today);
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "вечером" | "tonight" | "evening") && time.is_none() {
            time = NaiveTime::from_hms_opt(19, 0, 0);
            if date.is_none() {
                date = Some(today);
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        // "в/во/on" + weekday | HH:MM | N [утра/вечера/дня]
        if (lower == "в" || lower == "во" || lower == "on" || lower == "at") && i + 1 < raw_tokens.len() {
            let next_l = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if let Some((_, wd)) = parse_ru_en_weekday(&next_l) {
                date = Some(next_weekday(today, wd, false));
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if next_l == "следующую" || next_l == "следующий" || next_l == "next" {
                if i + 2 < raw_tokens.len() {
                    let wd_tok = strip_punct(raw_tokens[i + 2]).to_lowercase();
                    if let Some((_, wd)) = parse_ru_en_weekday(&wd_tok) {
                        date = Some(next_weekday(today + Duration::days(6), wd, true));
                        matched_parts.push(format!("{tok} {} {}", raw_tokens[i + 1], raw_tokens[i + 2]));
                        i += 3;
                        continue;
                    }
                }
            }
            if let Some(t) = parse_hhmm(&next_l) {
                time = Some(t);
                if date.is_none() {
                    date = Some(today);
                }
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if let Ok(hour) = next_l.parse::<u32>() {
                if hour <= 23 {
                    let mut final_h = hour;
                    let mut consumed = 2;
                    if i + 2 < raw_tokens.len() {
                        let mer = strip_punct(raw_tokens[i + 2]).to_lowercase();
                        if mer == "вечера" && hour < 12 {
                            final_h = hour + 12;
                            consumed = 3;
                        } else if mer == "утра" {
                            consumed = 3;
                        } else if matches!(mer.as_str(), "дня" | "ночи") {
                            if mer == "дня" && hour < 12 {
                                final_h = hour + 12;
                            }
                            consumed = 3;
                        }
                    }
                    if let Some(t) = NaiveTime::from_hms_opt(final_h, 0, 0) {
                        time = Some(t);
                        if date.is_none() {
                            date = Some(today);
                        }
                        matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                        i += consumed;
                        continue;
                    }
                }
            }
        }

        // Standalone DD.MM or DD.MM.YYYY
        if let Some(d) = parse_dot_date(&lower, today) {
            date = Some(d);
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        // Standalone HH:MM or 9am/14:00
        if let Some(t) = parse_hhmm(&lower) {
            time = Some(t);
            if date.is_none() {
                date = Some(today);
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        keep_tokens.push(tok.to_string());
        i += 1;
    }

    let clean_title = if keep_tokens.is_empty() {
        input.trim().to_string()
    } else {
        keep_tokens.join(" ")
    };

    let (due_at, all_day) = if let Some(mins) = rel_offset_mins {
        let target_dt = now_utc + Duration::minutes(mins);
        (Some(target_dt.to_rfc3339()), false)
    } else {
        match (date, time) {
            (Some(d), Some(t)) => {
                let dt = local_to_utc_rfc3339(d, t, tz);
                (Some(dt), false)
            }
            (Some(d), None) => {
                let dt = local_to_utc_rfc3339(d, NaiveTime::from_hms_opt(0, 0, 0).unwrap(), tz);
                (Some(dt), true)
            }
            (None, Some(t)) => {
                let dt = local_to_utc_rfc3339(today, t, tz);
                (Some(dt), false)
            }
            (None, None) => (None, false),
        }
    };

    let matched_text = if matched_parts.is_empty() {
        None
    } else {
        Some(matched_parts.join(" "))
    };

    ParsedQuickAdd {
        clean_title,
        due_at,
        all_day,
        priority,
        tags,
        list_hint,
        repeat_rrule,
        matched_text,
    }
}

fn local_to_utc_rfc3339(d: NaiveDate, t: NaiveTime, tz: Tz) -> String {
    let ndt = NaiveDateTime::new(d, t);
    match tz.from_local_datetime(&ndt) {
        LocalResult::Single(dt) | LocalResult::Ambiguous(dt, _) => dt.with_timezone(&Utc).to_rfc3339(),
        LocalResult::None => DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc).to_rfc3339(),
    }
}

fn next_weekday(from: NaiveDate, target: Weekday, allow_today: bool) -> NaiveDate {
    let start_offset = if allow_today { 0 } else { 1 };
    for offset in start_offset..=7 {
        let cand = from + Duration::days(offset);
        if cand.weekday() == target {
            return cand;
        }
    }
    from + Duration::days(7)
}

fn parse_ru_month(s: &str) -> Option<u32> {
    match strip_punct(s) {
        "янв" | "январь" | "января" | "jan" | "january" => Some(1),
        "фев" | "февраль" | "февраля" | "feb" | "february" => Some(2),
        "мар" | "март" | "марта" | "mar" | "march" => Some(3),
        "апр" | "апрель" | "апреля" | "apr" | "april" => Some(4),
        "май" | "мая" | "may" => Some(5),
        "июн" | "июнь" | "июня" | "jun" | "june" => Some(6),
        "июл" | "июль" | "июля" | "jul" | "july" => Some(7),
        "авг" | "август" | "августа" | "aug" | "august" => Some(8),
        "сен" | "сент" | "сентябрь" | "сентября" | "sep" | "sept" | "september" => Some(9),
        "окт" | "октябрь" | "октября" | "oct" | "october" => Some(10),
        "ноя" | "нояб" | "ноябрь" | "ноября" | "nov" | "november" => Some(11),
        "дек" | "декабрь" | "декабря" | "dec" | "december" => Some(12),
        _ => None,
    }
}

fn parse_ru_en_weekday(s: &str) -> Option<(&'static str, Weekday)> {
    let c = s.trim_matches(|ch: char| !ch.is_alphanumeric());
    match c {
        "пн" | "понедельник" | "mon" | "monday" => Some(("MO", Weekday::Mon)),
        "вт" | "вторник" | "вторника" | "tue" | "tuesday" => Some(("TU", Weekday::Tue)),
        "ср" | "среда" | "среду" | "wed" | "wednesday" => Some(("WE", Weekday::Wed)),
        "чт" | "четверг" | "thu" | "thursday" => Some(("TH", Weekday::Thu)),
        "пт" | "пятница" | "пятницу" | "fri" | "friday" => Some(("FR", Weekday::Fri)),
        "сб" | "суббота" | "субботу" | "sat" | "saturday" => Some(("SA", Weekday::Sat)),
        "вс" | "воскресенье" | "воскресение" | "sun" | "sunday" => Some(("SU", Weekday::Sun)),
        _ => None,
    }
}

fn parse_hhmm(s: &str) -> Option<NaiveTime> {
    let cleaned = strip_punct(s);
    if let Some(am_str) = cleaned.strip_suffix("am") {
        let h: u32 = am_str.parse().ok()?;
        if (1..=12).contains(&h) {
            return NaiveTime::from_hms_opt(if h == 12 { 0 } else { h }, 0, 0);
        }
    }
    if let Some(pm_str) = cleaned.strip_suffix("pm") {
        let h: u32 = pm_str.parse().ok()?;
        if (1..=12).contains(&h) {
            return NaiveTime::from_hms_opt(if h == 12 { 12 } else { h + 12 }, 0, 0);
        }
    }
    let (h_s, m_s) = cleaned.split_once(':')?;
    let h: u32 = h_s.parse().ok()?;
    let m: u32 = m_s.parse().ok()?;
    NaiveTime::from_hms_opt(h, m, 0)
}

fn parse_dot_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    let parts: Vec<&str> = strip_punct(s).split('.').collect();
    if parts.len() == 2 {
        let d: u32 = parts[0].parse().ok()?;
        let m: u32 = parts[1].parse().ok()?;
        let mut cand = NaiveDate::from_ymd_opt(today.year(), m, d)?;
        if cand < today {
            cand = NaiveDate::from_ymd_opt(today.year() + 1, m, d)?;
        }
        return Some(cand);
    }
    if parts.len() == 3 && parts[2].len() == 4 {
        let d: u32 = parts[0].parse().ok()?;
        let m: u32 = parts[1].parse().ok()?;
        let y: i32 = parts[2].parse().ok()?;
        return NaiveDate::from_ymd_opt(y, m, d);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_russian_quick_add() {
        let now = DateTime::parse_from_rfc3339("2026-12-17T07:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let parsed = parse_quick_add(
            "Сдать липидный профиль завтра в 09:30 #анализы !high ~🧘‍♂️Быть",
            now,
            Some("Europe/Moscow"),
        );
        assert_eq!(parsed.clean_title, "Сдать липидный профиль");
        assert_eq!(parsed.priority, "high");
        assert_eq!(parsed.tags, vec!["анализы"]);
        assert_eq!(parsed.list_hint.as_deref(), Some("🧘‍♂️Быть"));
        assert!(!parsed.all_day);
        assert_eq!(parsed.due_at.as_deref(), Some("2026-12-18T06:30:00+00:00"));
    }

    #[test]
    fn parses_trailing_period_and_ru_month_datetime() {
        let now = DateTime::parse_from_rfc3339("2026-12-17T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let p1 = parse_quick_add("Сделай задачу сегодня.", now, Some("Europe/Moscow"));
        assert_eq!(p1.clean_title, "Сделай задачу");
        assert!(p1.all_day);
        assert_eq!(p1.due_at.as_deref(), Some("2026-12-16T21:00:00+00:00"));
        assert_eq!(p1.matched_text.as_deref(), Some("сегодня."));

        let p2 = parse_quick_add("Позвонить 18 декабря В 20:00.", now, Some("Europe/Moscow"));
        assert_eq!(p2.clean_title, "Позвонить");
        assert!(!p2.all_day);
        // 18 Dec 20:00 MSK (UTC+3) = 17:00 UTC
        assert_eq!(p2.due_at.as_deref(), Some("2026-12-18T17:00:00+00:00"));

        let p3 = parse_quick_add("Напомнить через 30 минут", now, Some("Europe/Moscow"));
        assert_eq!(p3.clean_title, "Напомнить");
        assert!(!p3.all_day);
        assert_eq!(p3.due_at.as_deref(), Some("2026-12-17T09:30:00+00:00"));

        let p4 = parse_quick_add("Созвон через 2 часа", now, Some("Europe/Moscow"));
        assert_eq!(p4.clean_title, "Созвон");
        assert_eq!(p4.due_at.as_deref(), Some("2026-12-17T11:00:00+00:00"));
    }
}
