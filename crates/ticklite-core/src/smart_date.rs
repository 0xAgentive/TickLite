use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike, Utc, Weekday};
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

fn is_url_like(s: &str) -> bool {
    let lc = s.to_lowercase();
    lc.contains("://") || lc.starts_with("www.") || lc.starts_with("http:") || lc.starts_with("https:")
}

fn is_year_marker(s: &str) -> bool {
    matches!(
        s.trim_end_matches(|c: char| matches!(c, ',' | ';' | '?' | ')' | '"' | '.'))
            .to_lowercase()
            .as_str(),
        "г" | "года" | "году" | "year"
    )
}

fn parse_en_ordinal_word(tokens: &[&str]) -> Option<(u32, usize)> {
    if tokens.is_empty() {
        return None;
    }
    let t0 = strip_punct(tokens[0]).to_lowercase();
    let unit = |s: &str| match s {
        "first" => Some(1),
        "second" => Some(2),
        "third" => Some(3),
        "fourth" => Some(4),
        "fifth" => Some(5),
        "sixth" => Some(6),
        "seventh" => Some(7),
        "eighth" => Some(8),
        "ninth" => Some(9),
        _ => None,
    };
    if t0 == "twenty" && tokens.len() >= 2 {
        let t1 = strip_punct(tokens[1]).to_lowercase();
        if let Some(u) = unit(&t1) {
            return Some((20 + u, 2));
        }
    }
    if t0 == "thirty" && tokens.len() >= 2 && strip_punct(tokens[1]).to_lowercase() == "first" {
        return Some((31, 2));
    }
    if let Some((tens, rest)) = t0.split_once('-') {
        if tens == "twenty" {
            if let Some(u) = unit(rest) {
                return Some((20 + u, 1));
            }
        } else if tens == "thirty" && rest == "first" {
            return Some((31, 1));
        }
    }
    let single = match t0.as_str() {
        "first" => Some(1),
        "second" => Some(2),
        "third" => Some(3),
        "fourth" => Some(4),
        "fifth" => Some(5),
        "sixth" => Some(6),
        "seventh" => Some(7),
        "eighth" => Some(8),
        "ninth" => Some(9),
        "tenth" => Some(10),
        "eleventh" => Some(11),
        "twelfth" => Some(12),
        "thirteenth" => Some(13),
        "fourteenth" => Some(14),
        "fifteenth" => Some(15),
        "sixteenth" => Some(16),
        "seventeenth" => Some(17),
        "eighteenth" => Some(18),
        "nineteenth" => Some(19),
        "twentieth" => Some(20),
        "thirtieth" => Some(30),
        _ => None,
    };
    single.map(|v| (v, 1))
}

fn parse_day_from_tokens(tokens: &[&str]) -> Option<(u32, usize)> {
    if tokens.is_empty() {
        return None;
    }
    let t0 = strip_punct(tokens[0]).to_lowercase();
    if let Some(d) = parse_day_number_or_ordinal(&t0) {
        return Some((d, 1));
    }
    if let Some((d, used)) = parse_ru_ordinal_word(tokens) {
        return Some((d, used));
    }
    if let Some((d, used)) = parse_en_ordinal_word(tokens) {
        return Some((d, used));
    }
    None
}

fn consume_optional_year_and_marker(tokens: &[&str]) -> (Option<i32>, usize) {
    if tokens.is_empty() {
        return (None, 0);
    }
    let t0 = strip_punct(tokens[0]);
    if let Ok(y) = t0.parse::<i32>() {
        if (2020..=2100).contains(&y) {
            let mut extra = 1;
            if tokens.len() >= 2 && is_year_marker(tokens[1]) {
                extra = 2;
            }
            return (Some(y), extra);
        }
    }
    (None, 0)
}

fn parse_hhmm_or_dot_time(s: &str) -> Option<NaiveTime> {
    if let Some(t) = parse_hhmm(s) {
        return Some(t);
    }
    // Accept HH.MM strictly when preceded by "в"/"at" (caller responsibility)
    let cleaned = strip_punct(s);
    if let Some((h_s, m_s)) = cleaned.split_once('.') {
        if m_s.len() == 2 && !h_s.is_empty() && h_s.len() <= 2 {
            let h: u32 = h_s.parse().ok()?;
            let m: u32 = m_s.parse().ok()?;
            return NaiveTime::from_hms_opt(h, m, 0);
        }
    }
    None
}

fn is_leading_date_prep(s: &str) -> bool {
    matches!(strip_punct(s).to_lowercase().as_str(), "на" | "к" | "до" | "on")
}

/// Deterministic RU/EN quick-add NLP parser replacing TickTick's opaque `SmartDateDLL.dll`.
/// Extracts `#tags`, `!priority`, `~list`, RU/EN date & time expressions, relative offsets, and repeat phrases.
pub fn parse_quick_add(input: &str, now_utc: DateTime<Utc>, timezone: Option<&str>) -> ParsedQuickAdd {
    let eff_tz = timezone.map(str::trim).filter(|s| !s.is_empty());
    let today = match eff_tz {
        Some(t) => now_utc.with_timezone(&parse_tz(Some(t))).date_naive(),
        None => now_utc.with_timezone(&Local).date_naive(),
    };

    let mut tags: Vec<String> = Vec::new();
    let mut list_hint: Option<String> = None;
    let mut priority = "none".to_string();
    let mut date: Option<NaiveDate> = None;
    let mut time: Option<NaiveTime> = None;
    let mut repeat_rrule: Option<String> = None;
    let mut pending_freq: Option<&'static str> = None;
    let mut pending_interval: u32 = 1;
    let mut pending_byday: Vec<(&'static str, Weekday)> = Vec::new();
    let mut pending_bymonthday: Option<i32> = None;
    let mut rel_offset_mins: Option<i64> = None;
    let mut matched_parts: Vec<String> = Vec::new();

    let raw_tokens: Vec<&str> = input.split_whitespace().collect();
    let mut keep_tokens: Vec<String> = Vec::with_capacity(raw_tokens.len());

    let mut i = 0;
    while i < raw_tokens.len() {
        let tok = raw_tokens[i];
        let trimmed_tok = strip_punct(tok);
        let lower = trimmed_tok.to_lowercase();

        // Guard URLs against false-positive date/time parsing
        if is_url_like(tok) {
            keep_tokens.push(tok.to_string());
            i += 1;
            continue;
        }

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

        // Repeat phrases: "ежедневно" / "daily"
        if matches!(lower.as_str(), "ежедневно" | "daily") {
            pending_freq = Some("DAILY");
            pending_interval = 1;
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        // "еженедельно" / "weekly"
        if matches!(lower.as_str(), "еженедельно" | "weekly") {
            pending_freq = Some("WEEKLY");
            pending_interval = 1;
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        // "ежемесячно" / "monthly"
        if matches!(lower.as_str(), "ежемесячно" | "monthly") {
            pending_freq = Some("MONTHLY");
            pending_interval = 1;
            matched_parts.push(tok.to_string());
            i += 1;
            if let Some((day_val, consumed)) = parse_monthly_day_clause(&raw_tokens[i..], false) {
                pending_bymonthday = Some(day_val);
                matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                i += consumed;
            }
            continue;
        }
        // "ежегодно" / "yearly" / "annually"
        if matches!(lower.as_str(), "ежегодно" | "yearly" | "annually") {
            pending_freq = Some("YEARLY");
            pending_interval = 1;
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        // "weekdays" / "weekends"
        if matches!(lower.as_str(), "weekdays") {
            pending_freq = Some("WEEKLY");
            pending_interval = 1;
            pending_byday = vec![
                ("MO", Weekday::Mon),
                ("TU", Weekday::Tue),
                ("WE", Weekday::Wed),
                ("TH", Weekday::Thu),
                ("FR", Weekday::Fri),
            ];
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "weekends") {
            pending_freq = Some("WEEKLY");
            pending_interval = 1;
            pending_byday = vec![("SA", Weekday::Sat), ("SU", Weekday::Sun)];
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        // "по будням" / "по выходным" / "по пн и ср" / "по пн, ср, пт"
        if lower == "по" && i + 1 < raw_tokens.len() {
            let next_l = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if matches!(next_l.as_str(), "будням" | "будним") {
                pending_freq = Some("WEEKLY");
                pending_interval = 1;
                pending_byday = vec![
                    ("MO", Weekday::Mon),
                    ("TU", Weekday::Tue),
                    ("WE", Weekday::Wed),
                    ("TH", Weekday::Thu),
                    ("FR", Weekday::Fri),
                ];
                let mut consumed = 2;
                if i + 2 < raw_tokens.len() && strip_punct(raw_tokens[i + 2]).to_lowercase() == "дням" {
                    consumed = 3;
                }
                matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                i += consumed;
                continue;
            }
            if matches!(next_l.as_str(), "выходным") {
                pending_freq = Some("WEEKLY");
                pending_interval = 1;
                pending_byday = vec![("SA", Weekday::Sat), ("SU", Weekday::Sun)];
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if let Some(first_wd) = parse_ru_en_weekday(&next_l) {
                let mut wds = vec![first_wd];
                let mut j = i + 2;
                while j < raw_tokens.len() {
                    let t = strip_punct(raw_tokens[j]).to_lowercase();
                    if matches!(t.as_str(), "и" | "and") && j + 1 < raw_tokens.len() {
                        let nw = strip_punct(raw_tokens[j + 1]).to_lowercase();
                        if let Some(wd) = parse_ru_en_weekday(&nw) {
                            if !wds.iter().any(|x| x.0 == wd.0) {
                                wds.push(wd);
                            }
                            j += 2;
                            continue;
                        }
                        break;
                    }
                    if let Some(wd) = parse_ru_en_weekday(&t) {
                        if !wds.iter().any(|x| x.0 == wd.0) {
                            wds.push(wd);
                        }
                        j += 1;
                        continue;
                    }
                    break;
                }
                pending_freq = Some("WEEKLY");
                pending_interval = 1;
                pending_byday = wds;
                matched_parts.push(raw_tokens[i..j].join(" "));
                i = j;
                continue;
            }
        }

        // "раз в N дня/недели/месяца/года"
        if lower == "раз" && i + 2 < raw_tokens.len() && strip_punct(raw_tokens[i + 1]).to_lowercase() == "в" {
            let mut n_val = 1u32;
            let mut unit_idx = i + 2;
            if let Ok(parsed_n) = strip_punct(raw_tokens[i + 2]).parse::<u32>() {
                if parsed_n >= 1 && i + 3 < raw_tokens.len() {
                    n_val = parsed_n.min(99);
                    unit_idx = i + 3;
                }
            }
            let unit = strip_punct(raw_tokens[unit_idx]).to_lowercase();
            if let Some(freq) = parse_repeat_unit(&unit) {
                pending_freq = Some(freq);
                pending_interval = n_val;
                matched_parts.push(raw_tokens[i..=unit_idx].join(" "));
                i = unit_idx + 1;
                if freq == "MONTHLY" {
                    if let Some((day_val, consumed)) = parse_monthly_day_clause(&raw_tokens[i..], false) {
                        pending_bymonthday = Some(day_val);
                        matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                        i += consumed;
                    }
                }
                continue;
            }
        }

        // "каждый/каждую/каждое/каждого/каждые/every ..."
        if matches!(lower.as_str(), "каждый" | "каждую" | "каждое" | "каждого" | "каждые" | "every") && i + 1 < raw_tokens.len() {
            let next_l = strip_punct(raw_tokens[i + 1]).to_lowercase();

            // "every weekday" / "every weekend"
            if matches!(next_l.as_str(), "weekday" | "weekdays") {
                pending_freq = Some("WEEKLY");
                pending_interval = 1;
                pending_byday = vec![
                    ("MO", Weekday::Mon),
                    ("TU", Weekday::Tue),
                    ("WE", Weekday::Wed),
                    ("TH", Weekday::Thu),
                    ("FR", Weekday::Fri),
                ];
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }
            if matches!(next_l.as_str(), "weekend" | "weekends") {
                pending_freq = Some("WEEKLY");
                pending_interval = 1;
                pending_byday = vec![("SA", Weekday::Sat), ("SU", Weekday::Sun)];
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                continue;
            }

            // "каждые N дней/недель/месяцев/лет" / "every N days/weeks/months/years"
            if i + 2 < raw_tokens.len() {
                if let Ok(n) = next_l.parse::<u32>() {
                    let unit = strip_punct(raw_tokens[i + 2]).to_lowercase();
                    if n >= 1 {
                        if let Some(freq) = parse_repeat_unit(&unit) {
                            pending_freq = Some(freq);
                            pending_interval = n.min(99);
                            matched_parts.push(raw_tokens[i..i + 3].join(" "));
                            i += 3;
                            if freq == "MONTHLY" {
                                if let Some((day_val, consumed)) = parse_monthly_day_clause(&raw_tokens[i..], false) {
                                    pending_bymonthday = Some(day_val);
                                    matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                                    i += consumed;
                                }
                            }
                            continue;
                        }
                    }
                }
            }

            // "каждый день/неделю/месяц/год" / "every day/week/month/year"
            if let Some(freq) = parse_repeat_unit(&next_l) {
                pending_freq = Some(freq);
                pending_interval = 1;
                matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                i += 2;
                if freq == "MONTHLY" {
                    if let Some((day_val, consumed)) = parse_monthly_day_clause(&raw_tokens[i..], false) {
                        pending_bymonthday = Some(day_val);
                        matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                        i += consumed;
                    }
                }
                continue;
            }

            // "каждую пятницу" / "every mon and wed"
            if let Some(first_wd) = parse_ru_en_weekday(&next_l) {
                let mut wds = vec![first_wd];
                let mut j = i + 2;
                while j < raw_tokens.len() {
                    let t = strip_punct(raw_tokens[j]).to_lowercase();
                    if matches!(t.as_str(), "и" | "and") && j + 1 < raw_tokens.len() {
                        let nw = strip_punct(raw_tokens[j + 1]).to_lowercase();
                        if let Some(wd) = parse_ru_en_weekday(&nw) {
                            if !wds.iter().any(|x| x.0 == wd.0) {
                                wds.push(wd);
                            }
                            j += 2;
                            continue;
                        }
                        break;
                    }
                    if let Some(wd) = parse_ru_en_weekday(&t) {
                        if !wds.iter().any(|x| x.0 == wd.0) {
                            wds.push(wd);
                        }
                        j += 1;
                        continue;
                    }
                    break;
                }
                pending_freq = Some("WEEKLY");
                pending_interval = 1;
                pending_byday = wds;
                matched_parts.push(raw_tokens[i..j].join(" "));
                i = j;
                continue;
            }

            // "каждое 29 число" / "каждого 29-го числа" / "каждого двадцать девятого числа" / "every 29th"
            if let Some((day_val, consumed)) = parse_monthly_day_clause(&raw_tokens[i + 1..], false) {
                pending_freq = Some("MONTHLY");
                pending_interval = 1;
                pending_bymonthday = Some(day_val);
                matched_parts.push(raw_tokens[i..i + 1 + consumed].join(" "));
                i += 1 + consumed;
                continue;
            }
        }

        // If MONTHLY repeat is already pending, allow a following day clause like "ежемесячно ... 29-го числа"
        if pending_freq == Some("MONTHLY") && pending_bymonthday.is_none() {
            if let Some((day_val, consumed)) = parse_monthly_day_clause(&raw_tokens[i..], false) {
                pending_bymonthday = Some(day_val);
                matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                i += consumed;
                continue;
            }
        }

        // "в последний день месяца" / "last day of [the] month"
        if lower == "last" && i + 3 < raw_tokens.len() {
            let n1 = strip_punct(raw_tokens[i + 1]).to_lowercase();
            let n2 = strip_punct(raw_tokens[i + 2]).to_lowercase();
            if n1 == "day" && n2 == "of" {
                let mut m_idx = i + 3;
                if strip_punct(raw_tokens[m_idx]).to_lowercase() == "the" && m_idx + 1 < raw_tokens.len() {
                    m_idx += 1;
                }
                if strip_punct(raw_tokens[m_idx]).to_lowercase().starts_with("month") {
                    pending_freq = Some("MONTHLY");
                    pending_interval = 1;
                    pending_bymonthday = Some(-1);
                    let consumed = m_idx + 1 - i;
                    matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                    i += consumed;
                    continue;
                }
            }
        }
        if lower == "в" && i + 2 < raw_tokens.len() {
            let n1 = strip_punct(raw_tokens[i + 1]).to_lowercase();
            let n2 = strip_punct(raw_tokens[i + 2]).to_lowercase();
            if n1 == "последний" && n2 == "день" {
                let mut consumed = 3;
                if i + 3 < raw_tokens.len() && strip_punct(raw_tokens[i + 3]).to_lowercase().starts_with("месяц") {
                    consumed = 4;
                    pending_freq = Some("MONTHLY");
                    pending_interval = 1;
                }
                if pending_freq == Some("MONTHLY") {
                    pending_bymonthday = Some(-1);
                    matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                    i += consumed;
                    continue;
                }
            }
        }

        // "через полчаса" / "через час" / "через неделю" / "через месяц" / "через пару дней/недель"
        if matches!(lower.as_str(), "через" | "in") && i + 1 < raw_tokens.len() {
            let n1 = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if n1 == "пару" && i + 2 < raw_tokens.len() {
                let n2 = strip_punct(raw_tokens[i + 2]).to_lowercase();
                if n2.starts_with("дн") || n2.starts_with("ден") {
                    date = Some(today + Duration::days(2));
                    matched_parts.push(raw_tokens[i..i + 3].join(" "));
                    i += 3;
                    continue;
                }
                if n2.starts_with("нед") {
                    date = Some(today + Duration::weeks(2));
                    matched_parts.push(raw_tokens[i..i + 3].join(" "));
                    i += 3;
                    continue;
                }
                if n2.starts_with("час") {
                    rel_offset_mins = Some(120);
                    matched_parts.push(raw_tokens[i..i + 3].join(" "));
                    i += 3;
                    continue;
                }
            }
            if n1 == "a" && i + 2 < raw_tokens.len() {
                let n2 = strip_punct(raw_tokens[i + 2]).to_lowercase();
                if n2 == "couple" && i + 3 < raw_tokens.len() {
                    let mut u_idx = i + 3;
                    if strip_punct(raw_tokens[u_idx]).to_lowercase() == "of" && u_idx + 1 < raw_tokens.len() {
                        u_idx += 1;
                    }
                    let u = strip_punct(raw_tokens[u_idx]).to_lowercase();
                    if u.starts_with("day") {
                        date = Some(today + Duration::days(2));
                        matched_parts.push(raw_tokens[i..=u_idx].join(" "));
                        i = u_idx + 1;
                        continue;
                    }
                    if u.starts_with("week") {
                        date = Some(today + Duration::weeks(2));
                        matched_parts.push(raw_tokens[i..=u_idx].join(" "));
                        i = u_idx + 1;
                        continue;
                    }
                    if u.starts_with("hour") {
                        rel_offset_mins = Some(120);
                        matched_parts.push(raw_tokens[i..=u_idx].join(" "));
                        i = u_idx + 1;
                        continue;
                    }
                }
            }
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

        // "day after tomorrow"
        if lower == "day" && i + 2 < raw_tokens.len()
            && strip_punct(raw_tokens[i + 1]).to_lowercase() == "after"
            && strip_punct(raw_tokens[i + 2]).to_lowercase() == "tomorrow"
        {
            date = Some(today + Duration::days(2));
            matched_parts.push(raw_tokens[i..i + 3].join(" "));
            i += 3;
            continue;
        }

        // "в конце недели/месяца" / "end of [the] week/month"
        if lower == "end" && i + 2 < raw_tokens.len()
            && strip_punct(raw_tokens[i + 1]).to_lowercase() == "of"
        {
            let mut u_idx = i + 2;
            if strip_punct(raw_tokens[u_idx]).to_lowercase() == "the" && u_idx + 1 < raw_tokens.len() {
                u_idx += 1;
            }
            let u = strip_punct(raw_tokens[u_idx]).to_lowercase();
            if u == "week" {
                date = Some(next_weekday(today, Weekday::Sun, true));
                matched_parts.push(raw_tokens[i..=u_idx].join(" "));
                i = u_idx + 1;
                continue;
            }
            if u == "month" {
                date = Some(next_month_day(today, -1));
                matched_parts.push(raw_tokens[i..=u_idx].join(" "));
                i = u_idx + 1;
                continue;
            }
        }
        if lower == "в" && i + 2 < raw_tokens.len()
            && strip_punct(raw_tokens[i + 1]).to_lowercase() == "конце"
        {
            let u = strip_punct(raw_tokens[i + 2]).to_lowercase();
            if u.starts_with("недел") {
                date = Some(next_weekday(today, Weekday::Sun, true));
                matched_parts.push(raw_tokens[i..i + 3].join(" "));
                i += 3;
                continue;
            }
            if u.starts_with("месяц") {
                date = Some(next_month_day(today, -1));
                matched_parts.push(raw_tokens[i..i + 3].join(" "));
                i += 3;
                continue;
            }
        }

        // "след./следующей/эту/next/this <weekday>" (standalone without leading "в"/"on")
        if matches!(
            lower.as_str(),
            "след" | "следующий" | "следующую" | "следующей" | "следующего" | "next"
        ) && i + 1 < raw_tokens.len()
        {
            let wd_tok = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if let Some((_, wd)) = parse_ru_en_weekday(&wd_tok) {
                date = Some(next_weekday(today + Duration::days(6), wd, true));
                matched_parts.push(raw_tokens[i..i + 2].join(" "));
                i += 2;
                continue;
            }
        }
        if matches!(lower.as_str(), "эту" | "этот" | "этой" | "this") && i + 1 < raw_tokens.len() {
            let wd_tok = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if let Some((_, wd)) = parse_ru_en_weekday(&wd_tok) {
                date = Some(next_weekday(today, wd, true));
                matched_parts.push(raw_tokens[i..i + 2].join(" "));
                i += 2;
                continue;
            }
        }

        // Russian/EN day (+ optional "of") + month name (+ optional year + optional "г."/"года"/"году"/"year"):
        // "4 января 2027 г." / "четвёртого января" / "4th of January 2027 year"
        if let Some((day_num, day_used)) = parse_day_from_tokens(&raw_tokens[i..]) {
            if (1..=31).contains(&day_num) && i + day_used < raw_tokens.len() {
                let mut m_idx = i + day_used;
                if strip_punct(raw_tokens[m_idx]).to_lowercase() == "of" && m_idx + 1 < raw_tokens.len() {
                    m_idx += 1;
                }
                let mon_str = strip_punct(raw_tokens[m_idx]).to_lowercase();
                if let Some(month_num) = parse_ru_month(&mon_str) {
                    let (explicit_year, y_consumed) = consume_optional_year_and_marker(&raw_tokens[m_idx + 1..]);
                    let consumed = (m_idx + 1 + y_consumed) - i;
                    let resolved = if let Some(y) = explicit_year {
                        NaiveDate::from_ymd_opt(y, month_num, day_num)
                    } else {
                        next_month_day_occurrence(today, month_num, day_num)
                    };
                    if let Some(d) = resolved {
                        if let Some(prev) = keep_tokens.last() {
                            if is_leading_date_prep(prev) {
                                keep_tokens.pop();
                            }
                        }
                        date = Some(d);
                        matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                        i += consumed;
                        continue;
                    }
                }
            }
        }

        // EN month + day (+ optional year + marker): "Jan 30" / "January 30th" / "Jan 30 2027 year"
        if let Some(month_num) = parse_ru_month(&lower) {
            if i + 1 < raw_tokens.len() {
                if let Some((day_num, day_used)) = parse_day_from_tokens(&raw_tokens[i + 1..]) {
                    if (1..=31).contains(&day_num) {
                        let after_day = i + 1 + day_used;
                        let (explicit_year, y_consumed) = consume_optional_year_and_marker(&raw_tokens[after_day..]);
                        let consumed = (after_day + y_consumed) - i;
                        let resolved = if let Some(y) = explicit_year {
                            NaiveDate::from_ymd_opt(y, month_num, day_num)
                        } else {
                            next_month_day_occurrence(today, month_num, day_num)
                        };
                        if let Some(d) = resolved {
                            if let Some(prev) = keep_tokens.last() {
                                if is_leading_date_prep(prev) {
                                    keep_tokens.pop();
                                }
                            }
                            date = Some(d);
                            matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                            i += consumed;
                            continue;
                        }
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
        if matches!(lower.as_str(), "полдень" | "noon") && time.is_none() {
            time = NaiveTime::from_hms_opt(12, 0, 0);
            if let Some(prev) = keep_tokens.last() {
                if matches!(strip_punct(prev).to_lowercase().as_str(), "в" | "at" | "к" | "до") {
                    keep_tokens.pop();
                }
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "полночь" | "midnight") && time.is_none() {
            time = NaiveTime::from_hms_opt(0, 0, 0);
            if let Some(prev) = keep_tokens.last() {
                if matches!(strip_punct(prev).to_lowercase().as_str(), "в" | "at" | "к" | "до") {
                    keep_tokens.pop();
                }
            }
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "утром" | "morning") && time.is_none() {
            time = NaiveTime::from_hms_opt(9, 0, 0);
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "днём" | "днем") && time.is_none() {
            time = NaiveTime::from_hms_opt(13, 0, 0);
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }
        if matches!(lower.as_str(), "вечером" | "tonight" | "evening") && time.is_none() {
            time = NaiveTime::from_hms_opt(19, 0, 0);
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        // "в/во/on/at/к/до" + weekday | HH:MM | HH.MM | N [утра/вечера/дня/ночи/am/pm]
        if (lower == "в" || lower == "во" || lower == "on" || lower == "at" || lower == "к" || lower == "до")
            && i + 1 < raw_tokens.len()
        {
            let next_l = strip_punct(raw_tokens[i + 1]).to_lowercase();
            if lower != "к" && lower != "до" {
                if let Some((_, wd)) = parse_ru_en_weekday(&next_l) {
                    date = Some(next_weekday(today, wd, false));
                    matched_parts.push(format!("{tok} {}", raw_tokens[i + 1]));
                    i += 2;
                    continue;
                }
                if matches!(
                    next_l.as_str(),
                    "след" | "следующую" | "следующий" | "следующей" | "следующего" | "next"
                ) && i + 2 < raw_tokens.len()
                {
                    let wd_tok = strip_punct(raw_tokens[i + 2]).to_lowercase();
                    if let Some((_, wd)) = parse_ru_en_weekday(&wd_tok) {
                        date = Some(next_weekday(today + Duration::days(6), wd, true));
                        matched_parts.push(raw_tokens[i..i + 3].join(" "));
                        i += 3;
                        continue;
                    }
                }
                if matches!(next_l.as_str(), "эту" | "этот" | "этой" | "this") && i + 2 < raw_tokens.len() {
                    let wd_tok = strip_punct(raw_tokens[i + 2]).to_lowercase();
                    if let Some((_, wd)) = parse_ru_en_weekday(&wd_tok) {
                        date = Some(next_weekday(today, wd, true));
                        matched_parts.push(raw_tokens[i..i + 3].join(" "));
                        i += 3;
                        continue;
                    }
                }
            }
            if let Some(t) = parse_hhmm_or_dot_time(&next_l) {
                let mut consumed = 2;
                let mut final_t = t;
                if i + 2 < raw_tokens.len() {
                    let mer = strip_punct(raw_tokens[i + 2]).to_lowercase();
                    if (mer == "pm" || mer == "вечера") && t.hour() >= 1 && t.hour() < 12 {
                        final_t = NaiveTime::from_hms_opt(t.hour() + 12, t.minute(), 0).unwrap_or(t);
                        consumed = 3;
                    } else if mer == "am" || mer == "утра" {
                        if mer == "am" && t.hour() == 12 {
                            final_t = NaiveTime::from_hms_opt(0, t.minute(), 0).unwrap_or(t);
                        }
                        consumed = 3;
                    }
                }
                time = Some(final_t);
                matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                i += consumed;
                continue;
            }
            if let Ok(hour) = next_l.parse::<u32>() {
                if hour <= 23 {
                    let mut final_h = hour;
                    let mut consumed = 2;
                    let mut matched_mer = false;
                    if i + 2 < raw_tokens.len() {
                        let mer = strip_punct(raw_tokens[i + 2]).to_lowercase();
                        if matches!(mer.as_str(), "вечера" | "pm") {
                            if hour >= 1 && hour < 12 {
                                final_h = hour + 12;
                            }
                            consumed = 3;
                            matched_mer = true;
                        } else if matches!(mer.as_str(), "утра" | "am") {
                            if mer == "am" && hour == 12 {
                                final_h = 0;
                            }
                            consumed = 3;
                            matched_mer = true;
                        } else if matches!(mer.as_str(), "дня" | "ночи") {
                            if mer == "дня" && hour < 12 {
                                final_h = hour + 12;
                            }
                            consumed = 3;
                            matched_mer = true;
                        }
                    }
                    // For "к"/"до", require explicit meridiem or keep bare numbers safe unless followed by am/pm/вечера/утра
                    if (lower != "к" && lower != "до") || matched_mer {
                        if let Some(t) = NaiveTime::from_hms_opt(final_h, 0, 0) {
                            time = Some(t);
                            matched_parts.push(raw_tokens[i..i + consumed].join(" "));
                            i += consumed;
                            continue;
                        }
                    }
                }
            }
        }

        // Standalone DD.MM or DD.MM.YYYY
        if let Some(d) = parse_dot_date(&lower, today) {
            if let Some(prev) = keep_tokens.last() {
                if is_leading_date_prep(prev) {
                    keep_tokens.pop();
                }
            }
            date = Some(d);
            matched_parts.push(tok.to_string());
            i += 1;
            continue;
        }

        // Standalone HH:MM or 9am/14:00 or "9:30 pm"
        if let Some(t) = parse_hhmm(&lower) {
            let mut final_t = t;
            let mut consumed = 1;
            if i + 1 < raw_tokens.len() {
                let mer = strip_punct(raw_tokens[i + 1]).to_lowercase();
                if mer == "pm" && t.hour() >= 1 && t.hour() < 12 {
                    final_t = NaiveTime::from_hms_opt(t.hour() + 12, t.minute(), 0).unwrap_or(t);
                    consumed = 2;
                } else if mer == "am" {
                    if t.hour() == 12 {
                        final_t = NaiveTime::from_hms_opt(0, t.minute(), 0).unwrap_or(t);
                    }
                    consumed = 2;
                }
            }
            time = Some(final_t);
            matched_parts.push(raw_tokens[i..i + consumed].join(" "));
            i += consumed;
            continue;
        }

        keep_tokens.push(tok.to_string());
        i += 1;
    }

    // Build final RRULE and resolve next matching occurrence date if not explicitly set
    if let Some(freq) = pending_freq {
        let mut rrule_parts = vec![format!("FREQ={freq}"), format!("INTERVAL={pending_interval}")];
        if freq == "WEEKLY" && !pending_byday.is_empty() {
            rrule_parts.insert(1, "WKST=MO".to_string());
            let codes: Vec<&str> = pending_byday.iter().map(|(c, _)| *c).collect();
            rrule_parts.push(format!("BYDAY={}", codes.join(",")));
            if date.is_none() {
                date = pending_byday
                    .iter()
                    .map(|(_, wd)| next_weekday(today, *wd, true))
                    .min();
            }
        } else if freq == "MONTHLY" {
            if let Some(md) = pending_bymonthday {
                rrule_parts.push(format!("BYMONTHDAY={md}"));
                if date.is_none() {
                    date = Some(next_month_day(today, md));
                }
            }
        }
        repeat_rrule = Some(format!("RRULE:{}", rrule_parts.join(";")));
        if date.is_none() {
            date = Some(today);
        }
    }

    let clean_title = if keep_tokens.is_empty() {
        let only_tags = !tags.is_empty() && matched_parts.is_empty();
        if only_tags {
            String::new()
        } else {
            input.trim().to_string()
        }
    } else {
        keep_tokens.join(" ")
    };

    let (due_at, all_day) = if let Some(mins) = rel_offset_mins {
        let target_dt = now_utc + Duration::minutes(mins);
        (Some(target_dt.to_rfc3339()), false)
    } else {
        match (date, time) {
            (Some(d), Some(t)) => {
                let dt = crate::jedi::civil_to_utc_rfc3339(d, t, eff_tz);
                (Some(dt), false)
            }
            (Some(d), None) => {
                let dt = crate::jedi::civil_to_utc_rfc3339(d, NaiveTime::from_hms_opt(0, 0, 0).unwrap(), eff_tz);
                (Some(dt), true)
            }
            (None, Some(t)) => {
                let dt = crate::jedi::civil_to_utc_rfc3339(today, t, eff_tz);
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
        "янв" | "январь" | "января" | "январе" | "январю" | "jan" | "january" => Some(1),
        "фев" | "февр" | "февраль" | "февраля" | "феврале" | "февралю" | "feb" | "february" => Some(2),
        "мар" | "март" | "марта" | "марте" | "марту" | "mar" | "march" => Some(3),
        "апр" | "апрель" | "апреля" | "апреле" | "апрелю" | "apr" | "april" => Some(4),
        "май" | "мая" | "мае" | "маю" | "may" => Some(5),
        "июн" | "июнь" | "июня" | "июне" | "июню" | "jun" | "june" => Some(6),
        "июл" | "июль" | "июля" | "июле" | "июлю" | "jul" | "july" => Some(7),
        "авг" | "август" | "августа" | "августе" | "августу" | "aug" | "august" => Some(8),
        "сен" | "сент" | "сентябрь" | "сентября" | "сентябре" | "сентябрю" | "sep" | "sept" | "september" => Some(9),
        "окт" | "октябрь" | "октября" | "октябре" | "октябрю" | "oct" | "october" => Some(10),
        "ноя" | "нояб" | "ноябрь" | "ноября" | "ноябре" | "ноябрю" | "nov" | "november" => Some(11),
        "дек" | "декабрь" | "декабря" | "декабре" | "декабрю" | "dec" | "december" => Some(12),
        _ => None,
    }
}

fn parse_ru_en_weekday(s: &str) -> Option<(&'static str, Weekday)> {
    let c = s.trim_matches(|ch: char| !ch.is_alphanumeric());
    match c {
        "пн" | "пнд" | "понедельник" | "понедельника" | "понедельнике" | "mon" | "monday" => Some(("MO", Weekday::Mon)),
        "вт" | "втр" | "вторник" | "вторника" | "вторнике" | "tue" | "tues" | "tuesday" => Some(("TU", Weekday::Tue)),
        "ср" | "срд" | "среда" | "среду" | "среды" | "среде" | "wed" | "wednesday" => Some(("WE", Weekday::Wed)),
        "чт" | "чтв" | "четверг" | "четверга" | "четверге" | "thu" | "thur" | "thurs" | "thursday" => Some(("TH", Weekday::Thu)),
        "пт" | "птн" | "пятница" | "пятницу" | "пятницы" | "пятнице" | "fri" | "friday" => Some(("FR", Weekday::Fri)),
        "сб" | "сбт" | "суббота" | "субботу" | "субботы" | "субботе" | "sat" | "saturday" => Some(("SA", Weekday::Sat)),
        "вс" | "вск" | "воскресенье" | "воскресение" | "воскресенья" | "воскресенью" | "sun" | "sunday" => Some(("SU", Weekday::Sun)),
        _ => None,
    }
}

fn parse_hhmm(s: &str) -> Option<NaiveTime> {
    let cleaned = strip_punct(s);
    if let Some(am_str) = cleaned.strip_suffix("am") {
        if let Some((h_s, m_s)) = am_str.split_once(':') {
            let h: u32 = h_s.parse().ok()?;
            let m: u32 = m_s.parse().ok()?;
            if (1..=12).contains(&h) && m <= 59 {
                return NaiveTime::from_hms_opt(if h == 12 { 0 } else { h }, m, 0);
            }
            return None;
        }
        let h: u32 = am_str.parse().ok()?;
        if (1..=12).contains(&h) {
            return NaiveTime::from_hms_opt(if h == 12 { 0 } else { h }, 0, 0);
        }
    }
    if let Some(pm_str) = cleaned.strip_suffix("pm") {
        if let Some((h_s, m_s)) = pm_str.split_once(':') {
            let h: u32 = h_s.parse().ok()?;
            let m: u32 = m_s.parse().ok()?;
            if (1..=12).contains(&h) && m <= 59 {
                return NaiveTime::from_hms_opt(if h == 12 { 12 } else { h + 12 }, m, 0);
            }
            return None;
        }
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

fn next_month_day_occurrence(today: NaiveDate, month_num: u32, day_num: u32) -> Option<NaiveDate> {
    for year_off in 0..=8 {
        if let Some(cand) = NaiveDate::from_ymd_opt(today.year() + year_off, month_num, day_num) {
            if cand >= today {
                return Some(cand);
            }
        }
    }
    None
}

fn next_month_day(from: NaiveDate, month_day: i32) -> NaiveDate {
    if month_day == -1 {
        // Last day of current month (always >= from)
        let next_m = from.year() * 12 + (from.month0() as i32) + 1;
        let first_next = NaiveDate::from_ymd_opt(next_m.div_euclid(12), (next_m.rem_euclid(12) + 1) as u32, 1)
            .unwrap_or(from);
        return first_next - Duration::days(1);
    }
    let d = month_day.clamp(1, 31) as u32;
    let cand = clamp_ymd(from.year(), from.month(), d);
    if cand >= from {
        cand
    } else {
        let next_m = from.year() * 12 + (from.month0() as i32) + 1;
        clamp_ymd(next_m.div_euclid(12), (next_m.rem_euclid(12) + 1) as u32, d)
    }
}

fn parse_repeat_unit(s: &str) -> Option<&'static str> {
    let c = strip_punct(s);
    match c {
        "день" | "дня" | "дней" | "дн" | "сутки" | "day" | "days" => Some("DAILY"),
        "неделя" | "неделю" | "недели" | "недель" | "нед" | "week" | "weeks" => Some("WEEKLY"),
        "месяц" | "месяца" | "месяцев" | "мес" | "month" | "months" => Some("MONTHLY"),
        "год" | "года" | "лет" | "year" | "years" => Some("YEARLY"),
        _ => None,
    }
}

fn parse_day_number_or_ordinal(s: &str) -> Option<u32> {
    let c = strip_punct(s).to_lowercase();
    if let Ok(n) = c.parse::<u32>() {
        if (1..=31).contains(&n) {
            return Some(n);
        }
    }
    for suffix in ["-го", "-ого", "-е", "го", "ого", "st", "nd", "rd", "th"] {
        if let Some(prefix) = c.strip_suffix(suffix) {
            if let Ok(n) = prefix.parse::<u32>() {
                if (1..=31).contains(&n) {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn parse_ru_ordinal_unit(s: &str) -> Option<u32> {
    match strip_punct(s) {
        "первого" | "первое" | "первый" => Some(1),
        "второго" | "второе" | "второй" => Some(2),
        "третьего" | "третье" | "третий" => Some(3),
        "четвертого" | "четвёртого" | "четвертое" | "четвёртое" => Some(4),
        "пятого" | "пятое" => Some(5),
        "шестого" | "шестое" => Some(6),
        "седьмого" | "седьмое" => Some(7),
        "восьмого" | "восьмое" => Some(8),
        "девятого" | "девятое" => Some(9),
        _ => None,
    }
}

fn parse_ru_ordinal_word(tokens: &[&str]) -> Option<(u32, usize)> {
    if tokens.is_empty() {
        return None;
    }
    let t0 = strip_punct(tokens[0]).to_lowercase();
    if matches!(t0.as_str(), "двадцать" | "двадцати") && tokens.len() >= 2 {
        let t1 = strip_punct(tokens[1]).to_lowercase();
        if let Some(u) = parse_ru_ordinal_unit(&t1) {
            return Some((20 + u, 2));
        }
    }
    if matches!(t0.as_str(), "тридцать" | "тридцати") && tokens.len() >= 2 {
        let t1 = strip_punct(tokens[1]).to_lowercase();
        if t1 == "первого" || t1 == "первое" || t1 == "первый" {
            return Some((31, 2));
        }
    }
    let single = match t0.as_str() {
        "первого" | "первое" => Some(1),
        "второго" | "второе" => Some(2),
        "третьего" | "третье" => Some(3),
        "четвертого" | "четвёртого" | "четвертое" | "четвёртое" => Some(4),
        "пятого" | "пятое" => Some(5),
        "шестого" | "шестое" => Some(6),
        "седьмого" | "седьмое" => Some(7),
        "восьмого" | "восьмое" => Some(8),
        "девятого" | "девятое" => Some(9),
        "десятого" | "десятое" => Some(10),
        "одиннадцатого" | "одиннадцатое" => Some(11),
        "двенадцатого" | "двенадцатое" => Some(12),
        "тринадцатого" | "тринадцатое" => Some(13),
        "четырнадцатого" | "четырнадцатое" => Some(14),
        "пятнадцатого" | "пятнадцатое" => Some(15),
        "шестнадцатого" | "шестнадцатое" => Some(16),
        "семнадцатого" | "семнадцатое" => Some(17),
        "восемнадцатого" | "восемнадцатое" => Some(18),
        "девятнадцатого" | "девятнадцатое" => Some(19),
        "двадцатого" | "двадцатое" => Some(20),
        "тридцатого" | "тридцатое" => Some(30),
        _ => None,
    };
    single.map(|v| (v, 1))
}

/// Parses clauses like "29-го числа", "двадцать девятого числа", "on the 29th", "29th", "29", "последнего числа", "last day of month".
fn parse_monthly_day_clause(tokens: &[&str], allow_bare_number: bool) -> Option<(i32, usize)> {
    if tokens.is_empty() {
        return None;
    }
    let mut idx = 0usize;
    let t0 = strip_punct(tokens[0]).to_lowercase();
    if t0 == "on" && tokens.len() >= 2 {
        idx = 1;
        if strip_punct(tokens[1]).to_lowercase() == "the" && tokens.len() >= 3 {
            idx = 2;
        }
    } else if t0 == "the" && tokens.len() >= 2 {
        idx = 1;
    } else if matches!(t0.as_str(), "по" | "каждого" | "каждое" | "в") && tokens.len() >= 2 {
        idx = 1;
    }

    let rem = &tokens[idx..];
    if rem.is_empty() {
        return None;
    }
    let r0 = strip_punct(rem[0]).to_lowercase();

    // "last day [of month]" / "последний день [месяца]" / "последнего числа"
    if r0 == "last" && rem.len() >= 2 && strip_punct(rem[1]).to_lowercase() == "day" {
        let mut consumed = idx + 2;
        if rem.len() >= 4
            && strip_punct(rem[2]).to_lowercase() == "of"
            && strip_punct(rem[3]).to_lowercase().starts_with("month")
        {
            consumed = idx + 4;
        }
        return Some((-1, consumed));
    }
    if matches!(r0.as_str(), "последнего" | "последнее" | "последний") && rem.len() >= 2 {
        let r1 = strip_punct(rem[1]).to_lowercase();
        if matches!(r1.as_str(), "числа" | "число" | "день" | "дня") {
            let mut consumed = idx + 2;
            if rem.len() >= 3 && strip_punct(rem[2]).to_lowercase().starts_with("месяц") {
                consumed = idx + 3;
            }
            return Some((-1, consumed));
        }
    }

    // Russian word ordinal ("двадцать девятого числа")
    if let Some((day_val, used_words)) = parse_ru_ordinal_word(rem) {
        let mut consumed = idx + used_words;
        if rem.len() > used_words {
            let next_w = strip_punct(rem[used_words]).to_lowercase();
            if matches!(next_w.as_str(), "числа" | "число" | "дня") {
                consumed += 1;
            }
        }
        return Some((day_val as i32, consumed));
    }

    // Numeric or ordinal token ("29", "29-го", "29th")
    let has_ord_suffix = r0.ends_with("-го")
        || r0.ends_with("-ого")
        || r0.ends_with("-е")
        || r0.ends_with("го")
        || r0.ends_with("ого")
        || r0.ends_with("st")
        || r0.ends_with("nd")
        || r0.ends_with("rd")
        || r0.ends_with("th");
    if let Some(day_val) = parse_day_number_or_ordinal(&r0) {
        let has_chislo = rem.len() >= 2
            && matches!(
                strip_punct(rem[1]).to_lowercase().as_str(),
                "числа" | "число" | "дня"
            );
        let has_of_month = rem.len() >= 3
            && strip_punct(rem[1]).to_lowercase() == "of"
            && (strip_punct(rem[2]).to_lowercase().starts_with("month")
                || (rem.len() >= 4
                    && strip_punct(rem[2]).to_lowercase() == "the"
                    && strip_punct(rem[3]).to_lowercase().starts_with("month")));
        if has_ord_suffix || has_chislo || has_of_month || allow_bare_number {
            let mut consumed = idx + 1;
            if has_chislo {
                consumed += 1;
            } else if has_of_month {
                consumed += if strip_punct(rem[2]).to_lowercase() == "the" { 3 } else { 2 };
            }
            return Some((day_val as i32, consumed));
        }
    }
    None
}

fn parse_dot_date(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    if is_url_like(s) {
        return None;
    }
    let parts: Vec<&str> = strip_punct(s).split('.').collect();
    if parts.len() == 2 && parts[0].len() == 2 && parts[1].len() == 2 {
        let d: u32 = parts[0].parse().ok()?;
        let m: u32 = parts[1].parse().ok()?;
        return next_month_day_occurrence(today, m, d);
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

    #[test]
    fn parses_bl171_ru_en_recurrence_and_year_rollover() {
        // 2026-12-28 12:00 MSK (09:00 UTC), Monday
        let now = DateTime::parse_from_rfc3339("2026-12-28T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let p_sber = parse_quick_add(
            "Погашать карту Сбера ежемесячно двадцать девятого числа.",
            now,
            Some("Europe/Moscow"),
        );
        assert_eq!(p_sber.clean_title, "Погашать карту Сбера");
        assert_eq!(
            p_sber.repeat_rrule.as_deref(),
            Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=29")
        );
        assert!(p_sber.all_day);
        // 2026-12-29 00:00 MSK = 2026-12-28T21:00:00+00:00
        assert_eq!(p_sber.due_at.as_deref(), Some("2026-12-28T21:00:00+00:00"));

        let p_past_day = parse_quick_add("Оплата аренды ежемесячно 15-го числа", now, Some("Europe/Moscow"));
        assert_eq!(p_past_day.clean_title, "Оплата аренды");
        assert_eq!(
            p_past_day.repeat_rrule.as_deref(),
            Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=15")
        );
        // Day 15 < Dec 28 -> rolls to Jan 15, 2027 00:00 MSK = 2027-01-14T21:00:00+00:00
        assert_eq!(p_past_day.due_at.as_deref(), Some("2027-01-14T21:00:00+00:00"));

        let p_phil = parse_quick_add("Идём в филармонию 30 января в 18:00.", now, Some("Europe/Moscow"));
        assert_eq!(p_phil.clean_title, "Идём в филармонию");
        assert!(!p_phil.all_day);
        // 2027-01-30 18:00 MSK = 2027-01-30T15:00:00+00:00
        assert_eq!(p_phil.due_at.as_deref(), Some("2027-01-30T15:00:00+00:00"));

        let p_k29 = parse_quick_add("Счета каждое 29 число", now, Some("Europe/Moscow"));
        assert_eq!(p_k29.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=29"));
        assert_eq!(p_k29.due_at.as_deref(), Some("2026-12-28T21:00:00+00:00"));

        let p_en_m = parse_quick_add("Pay rent monthly on the 29th", now, Some("Europe/Moscow"));
        assert_eq!(p_en_m.clean_title, "Pay rent");
        assert_eq!(p_en_m.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=29"));
        assert_eq!(p_en_m.due_at.as_deref(), Some("2026-12-28T21:00:00+00:00"));

        let p_en_e = parse_quick_add("Statement every 5th", now, Some("Europe/Moscow"));
        assert_eq!(p_en_e.clean_title, "Statement");
        assert_eq!(p_en_e.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=5"));
        assert_eq!(p_en_e.due_at.as_deref(), Some("2027-01-04T21:00:00+00:00"));

        let p_wk = parse_quick_add("Стендап по будням в 10:00", now, Some("Europe/Moscow"));
        assert_eq!(p_wk.clean_title, "Стендап");
        assert_eq!(p_wk.repeat_rrule.as_deref(), Some("RRULE:FREQ=WEEKLY;WKST=MO;INTERVAL=1;BYDAY=MO,TU,WE,TH,FR"));

        let p_we = parse_quick_add("Уборка по выходным", now, Some("Europe/Moscow"));
        assert_eq!(p_we.repeat_rrule.as_deref(), Some("RRULE:FREQ=WEEKLY;WKST=MO;INTERVAL=1;BYDAY=SA,SU"));
        // Dec 28 is Monday -> Sat is Jan 2, 2027
        assert_eq!(p_we.due_at.as_deref(), Some("2027-01-01T21:00:00+00:00"));

        let p_multi_wd = parse_quick_add("Зал по пн и ср", now, Some("Europe/Moscow"));
        assert_eq!(p_multi_wd.repeat_rrule.as_deref(), Some("RRULE:FREQ=WEEKLY;WKST=MO;INTERVAL=1;BYDAY=MO,WE"));
        assert_eq!(p_multi_wd.due_at.as_deref(), Some("2026-12-27T21:00:00+00:00"));

        let p_2w = parse_quick_add("Ретро каждые 2 недели", now, Some("Europe/Moscow"));
        assert_eq!(p_2w.repeat_rrule.as_deref(), Some("RRULE:FREQ=WEEKLY;INTERVAL=2"));

        let p_raz = parse_quick_add("Заменить фильтр раз в 3 дня", now, Some("Europe/Moscow"));
        assert_eq!(p_raz.repeat_rrule.as_deref(), Some("RRULE:FREQ=DAILY;INTERVAL=3"));

        let p_yearly = parse_quick_add("Продлить домен ежегодно 30 января", now, Some("Europe/Moscow"));
        assert_eq!(p_yearly.clean_title, "Продлить домен");
        assert_eq!(p_yearly.repeat_rrule.as_deref(), Some("RRULE:FREQ=YEARLY;INTERVAL=1"));
        assert_eq!(p_yearly.due_at.as_deref(), Some("2027-01-29T21:00:00+00:00"));

        let p_last = parse_quick_add("Отчёт ежемесячно в последний день месяца", now, Some("Europe/Moscow"));
        assert_eq!(p_last.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=-1"));
        // Dec 31, 2026 00:00 MSK = 2026-12-30T21:00:00+00:00
        assert_eq!(p_last.due_at.as_deref(), Some("2026-12-30T21:00:00+00:00"));

        let p_en_multi = parse_quick_add("Sync every mon and wed at 9am", now, Some("Europe/Moscow"));
        assert_eq!(p_en_multi.clean_title, "Sync");
        assert_eq!(p_en_multi.repeat_rrule.as_deref(), Some("RRULE:FREQ=WEEKLY;WKST=MO;INTERVAL=1;BYDAY=MO,WE"));

        // Negative false-positive checks
        let p_fp1 = parse_quick_add("Прочитать 5 глав книги", now, Some("Europe/Moscow"));
        assert!(p_fp1.due_at.is_none() && p_fp1.repeat_rrule.is_none());

        let p_fp2 = parse_quick_add("Купить 20 яиц", now, Some("Europe/Moscow"));
        assert!(p_fp2.due_at.is_none() && p_fp2.repeat_rrule.is_none());

        let p_fp3 = parse_quick_add("Откликнуться по 5 первым", now, Some("Europe/Moscow"));
        assert!(p_fp3.due_at.is_none() && p_fp3.repeat_rrule.is_none());

        // BL-171 reviewer regression checks: no greedy bare-number eating after monthly
        let p_m_time = parse_quick_add("Созвон ежемесячно в 9 вечера", now, Some("Europe/Moscow"));
        assert_eq!(p_m_time.clean_title, "Созвон");
        assert!(!p_m_time.all_day);
        assert_eq!(p_m_time.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1"));

        let p_m_date = parse_quick_add("Собрание ежемесячно 18 декабря", now, Some("Europe/Moscow"));
        assert_eq!(p_m_date.clean_title, "Собрание");
        assert_eq!(p_m_date.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1"));

        let p_m_eggs = parse_quick_add("Ежемесячно покупать 20 яиц", now, Some("Europe/Moscow"));
        assert_eq!(p_m_eggs.clean_title, "покупать 20 яиц");
        assert_eq!(p_m_eggs.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1"));

        let p_m_proj = parse_quick_add("Отправлять отчёт ежемесячно по 5 проектам", now, Some("Europe/Moscow"));
        assert_eq!(p_m_proj.clean_title, "Отправлять отчёт по 5 проектам");
        assert_eq!(p_m_proj.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1"));

        let p_en_last = parse_quick_add("Report last day of month", now, Some("Europe/Moscow"));
        assert_eq!(p_en_last.clean_title, "Report");
        assert_eq!(p_en_last.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=-1"));

        let p_en_ofm = parse_quick_add("Invoice monthly 15 of month", now, Some("Europe/Moscow"));
        assert_eq!(p_en_ofm.clean_title, "Invoice");
        assert_eq!(p_en_ofm.repeat_rrule.as_deref(), Some("RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=15"));

        // Leap-year rollover: Feb 29 from non-leap 2026 -> 2028-02-29
        let p_leap = parse_quick_add("Проверка 29 февраля", now, Some("Europe/Moscow"));
        assert_eq!(p_leap.due_at.as_deref(), Some("2028-02-28T21:00:00+00:00"));
        let p_leap_dot = parse_quick_add("Проверка 29.02", now, Some("Europe/Moscow"));
        assert_eq!(p_leap_dot.due_at.as_deref(), Some("2028-02-28T21:00:00+00:00"));
    }

    #[test]
    fn parses_bl212_year_markers_endings_and_negative_guards() {
        // 2027-01-01 12:00 MSK (09:00 UTC), Friday
        let now = DateTime::parse_from_rfc3339("2027-01-01T09:00:00Z")
            .unwrap()
            .with_timezone(&Utc);

        let jazz = parse_quick_add(
            "4 января 2027 г. в 21:00 Джаз-клуб ЭССЕ",
            now,
            Some("Europe/Moscow"),
        );
        assert_eq!(jazz.clean_title, "Джаз-клуб ЭССЕ");
        assert!(!jazz.all_day);
        assert_eq!(jazz.due_at.as_deref(), Some("2027-01-04T18:00:00+00:00"));

        let g2 = parse_quick_add("Встреча 4 января 2027 года в 21.00", now, Some("Europe/Moscow"));
        assert_eq!(g2.clean_title, "Встреча");
        assert_eq!(g2.due_at.as_deref(), Some("2027-01-04T18:00:00+00:00"));

        let g3 = parse_quick_add("Конференция на 5 янв 2027 г в 14:30", now, Some("Europe/Moscow"));
        assert_eq!(g3.clean_title, "Конференция");
        assert_eq!(g3.due_at.as_deref(), Some("2027-01-05T11:30:00+00:00"));

        let en_y = parse_quick_add("Dinner on January 4th 2027 year at 9:30 pm", now, Some("Europe/Moscow"));
        assert_eq!(en_y.clean_title, "Dinner");
        assert_eq!(en_y.due_at.as_deref(), Some("2027-01-04T18:30:00+00:00"));

        let en_ord = parse_quick_add("Call on fourth of January 9:30am", now, Some("Europe/Moscow"));
        assert_eq!(en_ord.clean_title, "Call");
        assert_eq!(en_ord.due_at.as_deref(), Some("2027-01-04T06:30:00+00:00"));

        let ru_ord = parse_quick_add("Визит четвёртого января в 10:00", now, Some("Europe/Moscow"));
        assert_eq!(ru_ord.clean_title, "Визит");
        assert_eq!(ru_ord.due_at.as_deref(), Some("2027-01-04T07:00:00+00:00"));

        let couple_ru = parse_quick_add("Проверить почту через пару дней", now, Some("Europe/Moscow"));
        assert_eq!(couple_ru.clean_title, "Проверить почту");
        assert_eq!(couple_ru.due_at.as_deref(), Some("2027-01-02T21:00:00+00:00"));

        let couple_en = parse_quick_add("Review PR in a couple of days", now, Some("Europe/Moscow"));
        assert_eq!(couple_en.clean_title, "Review PR");
        assert_eq!(couple_en.due_at.as_deref(), Some("2027-01-02T21:00:00+00:00"));

        let dat = parse_quick_add("Deploy day after tomorrow", now, Some("Europe/Moscow"));
        assert_eq!(dat.clean_title, "Deploy");
        assert_eq!(dat.due_at.as_deref(), Some("2027-01-02T21:00:00+00:00"));

        let eow_ru = parse_quick_add("Сдать отчёт в конце недели", now, Some("Europe/Moscow"));
        assert_eq!(eow_ru.clean_title, "Сдать отчёт");
        // Fri Jan 1 -> Sun Jan 3 00:00 MSK = Jan 2 21:00 UTC
        assert_eq!(eow_ru.due_at.as_deref(), Some("2027-01-02T21:00:00+00:00"));

        let eom_en = parse_quick_add("Close books end of month", now, Some("Europe/Moscow"));
        assert_eq!(eom_en.clean_title, "Close books");
        assert_eq!(eom_en.due_at.as_deref(), Some("2027-01-30T21:00:00+00:00"));

        let next_ru = parse_quick_add("Демо в след. пятницу", now, Some("Europe/Moscow"));
        assert_eq!(next_ru.clean_title, "Демо");
        assert_eq!(next_ru.due_at.as_deref(), Some("2027-01-07T21:00:00+00:00"));

        let this_en = parse_quick_add("Standup next Tue at noon", now, Some("Europe/Moscow"));
        assert_eq!(this_en.clean_title, "Standup");
        assert_eq!(this_en.due_at.as_deref(), Some("2027-01-12T09:00:00+00:00"));

        let mid = parse_quick_add("Backup at midnight", now, Some("Europe/Moscow"));
        assert_eq!(mid.clean_title, "Backup");
        assert_eq!(mid.due_at.as_deref(), Some("2026-12-31T21:00:00+00:00"));

        let noon_ru = parse_quick_add("Обед в полдень", now, Some("Europe/Moscow"));
        assert_eq!(noon_ru.clean_title, "Обед");
        assert_eq!(noon_ru.due_at.as_deref(), Some("2027-01-01T09:00:00+00:00"));

        // Negative guards: ordinary numbers, prices, decimal versions, URLs
        for title in [
            "Откликнуться на 5 предложений",
            "Купить 5 яблок за 200 рублей",
            "Обновить версию 2.10 приложения",
            "Открыть https://example.com/14:30/2027-01-04",
        ] {
            let p = parse_quick_add(title, now, Some("Europe/Moscow"));
            assert!(p.due_at.is_none(), "false positive due_at for: {title} -> {:?}", p);
            assert_eq!(p.clean_title, title, "title corrupted for: {title}");
        }
    }
}
