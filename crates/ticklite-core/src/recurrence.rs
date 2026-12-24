use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecurrenceEvalRequest {
    pub rule: String,
    pub current_rfc3339: String,
    pub all_day: bool,
    pub timezone: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecurrenceEvalResult {
    pub next_rfc3339: Option<String>,
    pub civil_date: Option<String>,
}

/// Parses an IANA timezone or falls back to UTC.
pub fn parse_tz(tz_name: Option<&str>) -> Tz {
    tz_name
        .and_then(|s| Tz::from_str(s.trim()).ok())
        .unwrap_or(chrono_tz::UTC)
}

/// Extracts the civil date in `tz` for a stored timestamp.
/// Crucially handles TickTick's `all_day: true` UTC midnight shift (e.g. `2022-09-23T21:00:00Z` in `Europe/Moscow` -> `2022-09-24`).
pub fn to_civil_date(dt_utc: DateTime<Utc>, tz: Tz) -> NaiveDate {
    dt_utc.with_timezone(&tz).date_naive()
}

/// Re-encodes a civil date (plus local time for non-all-day, or local 00:00 for all-day) back into UTC RFC3339.
pub fn from_civil_in_tz(date: NaiveDate, time: NaiveTime, tz: Tz) -> DateTime<Utc> {
    let naive_dt = NaiveDateTime::new(date, time);
    match tz.from_local_datetime(&naive_dt).earliest() {
        Some(local_dt) => local_dt.with_timezone(&Utc),
        None => DateTime::<Utc>::from_naive_utc_and_offset(naive_dt, Utc),
    }
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1).unwrap()
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap()
    };
    next.pred_opt().unwrap().day()
}

/// Clamps day-of-month to valid days in `(year, month)` (e.g. 29/30/31 -> Feb 28/29).
pub fn clamp_ymd(year: i32, month: u32, day: u32) -> NaiveDate {
    let max_d = days_in_month(year, month);
    NaiveDate::from_ymd_opt(year, month, day.min(max_d)).unwrap()
}

fn parse_yyyymmdd(s: &str) -> Option<NaiveDate> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() < 8 {
        return None;
    }
    let y: i32 = digits[0..4].parse().ok()?;
    let m: u32 = digits[4..6].parse().ok()?;
    let d: u32 = digits[6..8].parse().ok()?;
    NaiveDate::from_ymd_opt(y, m, d)
}

fn parse_weekday(code: &str) -> Option<(Option<i32>, Weekday)> {
    let raw = code.trim().to_ascii_uppercase();
    if raw.len() < 2 {
        return None;
    }
    let (ord_str, wd_str) = raw.split_at(raw.len() - 2);
    let wd = match wd_str {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    };
    let ord = if ord_str.is_empty() {
        None
    } else {
        ord_str.parse::<i32>().ok().filter(|n| *n != 0 && (-5..=5).contains(n))
    };
    Some((ord, wd))
}

fn nth_weekday_of_month(year: i32, month: u32, weekday: Weekday, ordinal: i32) -> Option<NaiveDate> {
    let max_d = days_in_month(year, month);
    if ordinal > 0 {
        let mut count = 0i32;
        for d in 1..=max_d {
            let date = NaiveDate::from_ymd_opt(year, month, d)?;
            if date.weekday() == weekday {
                count += 1;
                if count == ordinal {
                    return Some(date);
                }
            }
        }
        None
    } else {
        let mut count = 0i32;
        for d in (1..=max_d).rev() {
            let date = NaiveDate::from_ymd_opt(year, month, d)?;
            if date.weekday() == weekday {
                count -= 1;
                if count == ordinal {
                    return Some(date);
                }
            }
        }
        None
    }
}

fn resolve_monthdays(year: i32, month: u32, specs: &[i32]) -> Vec<u32> {
    let max_d = days_in_month(year, month) as i32;
    let mut days: Vec<u32> = specs
        .iter()
        .filter_map(|&d| {
            if d > 0 && d <= 31 {
                Some(d.min(max_d) as u32)
            } else if d < 0 && d >= -31 {
                Some((max_d + 1 + d).max(1) as u32)
            } else {
                None
            }
        })
        .collect();
    days.sort_unstable();
    days.dedup();
    days
}

/// Computes the next occurrence strictly after `current_rfc3339` for both standard `RRULE:`
/// and TickTick proprietary `ERULE:NAME=CUSTOM;BYDATE=YYYYMMDD,...`.
pub fn next_occurrence(
    rule: &str,
    current_rfc3339: &str,
    all_day: bool,
    timezone: Option<&str>,
) -> Result<RecurrenceEvalResult, String> {
    let tz = parse_tz(timezone);
    let current_utc = DateTime::parse_from_rfc3339(current_rfc3339)
        .map_err(|e| format!("invalid timestamp '{current_rfc3339}': {e}"))?
        .with_timezone(&Utc);
    let current_local = current_utc.with_timezone(&tz);
    let cur_date = current_local.date_naive();
    let cur_time = if all_day {
        NaiveTime::from_hms_opt(0, 0, 0).unwrap()
    } else {
        current_local.time()
    };

    let trimmed = rule.trim();
    if trimmed.is_empty() {
        return Ok(RecurrenceEvalResult {
            next_rfc3339: None,
            civil_date: None,
        });
    }

    // Proprietary TickTick ERULE:NAME=CUSTOM;BYDATE=20240629,20240702,...
    if let Some(rest) = trimmed.strip_prefix("ERULE:") {
        let mut by_dates: Vec<NaiveDate> = Vec::new();
        for part in rest.split(';') {
            if let Some(val) = part.strip_prefix("BYDATE=") {
                for tok in val.split(',') {
                    if let Some(d) = parse_yyyymmdd(tok.trim()) {
                        by_dates.push(d);
                    }
                }
            }
        }
        by_dates.sort();
        by_dates.dedup();
        if let Some(next_d) = by_dates.into_iter().find(|&d| d > cur_date) {
            let next_utc = from_civil_in_tz(next_d, cur_time, tz);
            return Ok(RecurrenceEvalResult {
                next_rfc3339: Some(next_utc.to_rfc3339()),
                civil_date: Some(next_d.format("%Y-%m-%d").to_string()),
            });
        }
        return Ok(RecurrenceEvalResult {
            next_rfc3339: None,
            civil_date: None,
        });
    }

    let body = trimmed.strip_prefix("RRULE:").unwrap_or(trimmed);
    let mut freq: Option<&str> = None;
    let mut interval: i64 = 1;
    let mut until_date: Option<NaiveDate> = None;
    let mut count: Option<u32> = None;
    let mut by_days: Vec<(Option<i32>, Weekday)> = Vec::new();
    let mut by_month: Option<u32> = None;
    let mut by_monthdays: Vec<i32> = Vec::new();

    for part in body.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => freq = Some(v.trim()),
                "INTERVAL" => {
                    if let Ok(n) = v.trim().parse::<i64>() {
                        interval = n.max(1);
                    }
                }
                "UNTIL" => {
                    let vt = v.trim();
                    until_date = DateTime::parse_from_rfc3339(vt)
                        .ok()
                        .map(|dt| dt.with_timezone(&tz).date_naive())
                        .or_else(|| parse_yyyymmdd(vt));
                }
                "COUNT" => {
                    count = v.trim().parse::<u32>().ok();
                }
                "BYDAY" => {
                    for code in v.split(',') {
                        if let Some(w) = parse_weekday(code) {
                            by_days.push(w);
                        }
                    }
                }
                "BYMONTH" => {
                    by_month = v.trim().parse::<u32>().ok();
                }
                "BYMONTHDAY" => {
                    for tok in v.split(',') {
                        if let Ok(d) = tok.trim().parse::<i32>() {
                            if d != 0 && (-31..=31).contains(&d) {
                                by_monthdays.push(d);
                            }
                        }
                    }
                    by_monthdays.sort_unstable();
                    by_monthdays.dedup();
                }
                _ => {}
            }
        }
    }

    if count == Some(1) {
        return Ok(RecurrenceEvalResult {
            next_rfc3339: None,
            civil_date: None,
        });
    }

    let next_date: Option<NaiveDate> = match freq.map(|s| s.to_ascii_uppercase()).as_deref() {
        Some("DAILY") => Some(cur_date + Duration::days(interval)),
        Some("WEEKLY") => {
            let plain_days: Vec<Weekday> = by_days.iter().map(|(_, wd)| *wd).collect();
            if plain_days.is_empty() {
                Some(cur_date + Duration::weeks(interval))
            } else {
                // Step day by day in local week; when wrapping past Sunday, jump (interval - 1) weeks.
                let mut probe = cur_date + Duration::days(1);
                let mut found = None;
                for _ in 0..(7 * (interval + 2)) {
                    if probe.weekday() == Weekday::Mon && probe != cur_date + Duration::days(1) && interval > 1 {
                        // Advance extra (interval - 1) weeks on week boundary
                        probe += Duration::weeks(interval - 1);
                    }
                    if plain_days.contains(&probe.weekday()) {
                        found = Some(probe);
                        break;
                    }
                    probe += Duration::days(1);
                }
                found
            }
        }
        Some("MONTHLY") => {
            if !by_monthdays.is_empty() {
                // Check remaining matching days in the current month first (e.g. 18 -> 19 -> 20 -> 21)
                let cur_month_days = resolve_monthdays(cur_date.year(), cur_date.month(), &by_monthdays);
                if let Some(&same_month_day) = cur_month_days.iter().find(|&&d| d > cur_date.day()) {
                    NaiveDate::from_ymd_opt(cur_date.year(), cur_date.month(), same_month_day)
                } else {
                    let total_months = cur_date.year() * 12 + (cur_date.month0() as i32) + (interval as i32);
                    let target_year = total_months.div_euclid(12);
                    let target_month = (total_months.rem_euclid(12) + 1) as u32;
                    let target_days = resolve_monthdays(target_year, target_month, &by_monthdays);
                    target_days
                        .first()
                        .and_then(|&d| NaiveDate::from_ymd_opt(target_year, target_month, d))
                }
            } else if !by_days.is_empty() && by_days.iter().any(|(ord, _)| ord.is_some()) {
                // Ordinal BYDAY such as 1MO, -1FR
                let mut cands: Vec<NaiveDate> = by_days
                    .iter()
                    .filter_map(|&(ord, wd)| nth_weekday_of_month(cur_date.year(), cur_date.month(), wd, ord.unwrap_or(1)))
                    .filter(|&d| d > cur_date)
                    .collect();
                cands.sort();
                if let Some(d) = cands.first().copied() {
                    Some(d)
                } else {
                    let total_months = cur_date.year() * 12 + (cur_date.month0() as i32) + (interval as i32);
                    let target_year = total_months.div_euclid(12);
                    let target_month = (total_months.rem_euclid(12) + 1) as u32;
                    let mut next_cands: Vec<NaiveDate> = by_days
                        .iter()
                        .filter_map(|&(ord, wd)| nth_weekday_of_month(target_year, target_month, wd, ord.unwrap_or(1)))
                        .collect();
                    next_cands.sort();
                    next_cands.first().copied()
                }
            } else {
                let total_months = cur_date.year() * 12 + (cur_date.month0() as i32) + (interval as i32);
                let target_year = total_months.div_euclid(12);
                let target_month = (total_months.rem_euclid(12) + 1) as u32;
                Some(clamp_ymd(target_year, target_month, cur_date.day()))
            }
        }
        Some("YEARLY") => {
            let target_year = cur_date.year() + (interval as i32);
            let target_month = by_month.unwrap_or_else(|| cur_date.month());
            let target_day = by_monthdays
                .first()
                .map(|&d| {
                    let max_d = days_in_month(target_year, target_month) as i32;
                    if d > 0 { d.min(max_d) as u32 } else { (max_d + 1 + d).max(1) as u32 }
                })
                .unwrap_or_else(|| cur_date.day());
            Some(clamp_ymd(target_year, target_month, target_day))
        }
        _ => None,
    };

    if let Some(d) = next_date {
        if let Some(u) = until_date {
            if d > u {
                return Ok(RecurrenceEvalResult {
                    next_rfc3339: None,
                    civil_date: None,
                });
            }
        }
        let next_utc = from_civil_in_tz(d, cur_time, tz);
        Ok(RecurrenceEvalResult {
            next_rfc3339: Some(next_utc.to_rfc3339()),
            civil_date: Some(d.format("%Y-%m-%d").to_string()),
        })
    } else {
        Ok(RecurrenceEvalResult {
            next_rfc3339: None,
            civil_date: None,
        })
    }
}

/// Parses TickTick `TRIGGER:` reminder format into exact UTC fire timestamp.
/// Supports `TRIGGER:PT0S`, `TRIGGER:-PT5M`, `TRIGGER:-PT1H`, `TRIGGER:P0DT9H0M0S`, etc.
pub fn compute_reminder_fire_time(
    trigger: &str,
    due_at_utc: DateTime<Utc>,
    all_day: bool,
    tz: Tz,
) -> Option<DateTime<Utc>> {
    let raw = trigger.trim().strip_prefix("TRIGGER:").unwrap_or(trigger.trim());
    let (negative, dur_str) = if let Some(s) = raw.strip_prefix('-') {
        (true, s)
    } else {
        (false, raw)
    };
    let rest = dur_str.strip_prefix('P')?;
    let (date_part, time_part) = match rest.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (rest, None),
    };

    let mut total_secs: i64 = 0;
    if !date_part.is_empty() {
        let mut num_buf = String::new();
        for ch in date_part.chars() {
            if ch.is_ascii_digit() {
                num_buf.push(ch);
            } else {
                let val: i64 = num_buf.parse().ok()?;
                num_buf.clear();
                match ch {
                    'D' => total_secs += val * 86400,
                    'W' => total_secs += val * 7 * 86400,
                    _ => return None,
                }
            }
        }
    }
    if let Some(tp) = time_part {
        let mut num_buf = String::new();
        for ch in tp.chars() {
            if ch.is_ascii_digit() {
                num_buf.push(ch);
            } else {
                let val: i64 = num_buf.parse().ok()?;
                num_buf.clear();
                match ch {
                    'H' => total_secs += val * 3600,
                    'M' => total_secs += val * 60,
                    'S' => total_secs += val,
                    _ => return None,
                }
            }
        }
    }

    let delta = if negative {
        Duration::seconds(-total_secs)
    } else {
        Duration::seconds(total_secs)
    };

    if all_day {
        // For all_day tasks:
        // - Positive offsets (e.g. P0DT9H0M0S) offset from local midnight (00:00 + 9h = 09:00).
        // - Negative offsets (e.g. -PT15M, -PT1H) and zero offset (PT0S) anchor at local 09:00 morning
        //   instead of 00:00 midnight so reminders never fire at midnight or shift to previous night.
        let civil = to_civil_date(due_at_utc, tz);
        let anchor_time = if negative || total_secs == 0 {
            NaiveTime::from_hms_opt(9, 0, 0).unwrap()
        } else {
            NaiveTime::from_hms_opt(0, 0, 0).unwrap()
        };
        let anchor = from_civil_in_tz(civil, anchor_time, tz);
        Some(anchor + delta)
    } else {
        Some(due_at_utc + delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_daily_and_until_date_only() {
        let res = next_occurrence(
            "RRULE:FREQ=DAILY;UNTIL=20261218;INTERVAL=1",
            "2026-12-17T09:00:00Z",
            false,
            Some("Europe/Moscow"),
        )
        .unwrap();
        assert_eq!(res.civil_date.as_deref(), Some("2026-12-18"));

        let past_until = next_occurrence(
            "RRULE:FREQ=DAILY;UNTIL=20261218;INTERVAL=1",
            "2026-12-18T09:00:00Z",
            false,
            Some("Europe/Moscow"),
        )
        .unwrap();
        assert_eq!(past_until.next_rfc3339, None);
    }

    #[test]
    fn test_weekly_byday_moscow_all_day() {
        // 2022-09-23T21:00:00Z == 2022-09-24 (Saturday) in Europe/Moscow
        let res = next_occurrence(
            "RRULE:FREQ=WEEKLY;WKST=MO;INTERVAL=1;BYDAY=TU,TH,SA",
            "2022-09-23T21:00:00Z",
            true,
            Some("Europe/Moscow"),
        )
        .unwrap();
        assert_eq!(res.civil_date.as_deref(), Some("2022-09-27"));
        assert_eq!(res.next_rfc3339.as_deref(), Some("2022-09-26T21:00:00+00:00"));
    }

    #[test]
    fn test_monthly_bymonthday_29_clamps_february() {
        let res = next_occurrence(
            "RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=29",
            "2025-01-29T10:00:00Z",
            false,
            Some("UTC"),
        )
        .unwrap();
        assert_eq!(res.civil_date.as_deref(), Some("2025-02-28"));
    }

    #[test]
    fn test_monthly_bymonthday_multi_day_list() {
        let rule = "RRULE:FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=18,19,20,21";
        let r1 = next_occurrence(rule, "2026-12-18T05:00:00Z", false, Some("Europe/Moscow")).unwrap();
        assert_eq!(r1.civil_date.as_deref(), Some("2026-12-19"));
        let r2 = next_occurrence(rule, r1.next_rfc3339.as_deref().unwrap(), false, Some("Europe/Moscow")).unwrap();
        assert_eq!(r2.civil_date.as_deref(), Some("2026-12-20"));
        let r3 = next_occurrence(rule, r2.next_rfc3339.as_deref().unwrap(), false, Some("Europe/Moscow")).unwrap();
        assert_eq!(r3.civil_date.as_deref(), Some("2026-12-21"));
        let r4 = next_occurrence(rule, r3.next_rfc3339.as_deref().unwrap(), false, Some("Europe/Moscow")).unwrap();
        assert_eq!(r4.civil_date.as_deref(), Some("2027-01-18"));
    }

    #[test]
    fn test_monthly_bymonthday_negative_last_day_and_31_clamp() {
        let non_leap = next_occurrence("RRULE:FREQ=MONTHLY;BYMONTHDAY=-1", "2025-01-31T09:00:00Z", false, Some("UTC")).unwrap();
        assert_eq!(non_leap.civil_date.as_deref(), Some("2025-02-28"));
        let leap = next_occurrence("RRULE:FREQ=MONTHLY;BYMONTHDAY=-1", "2024-01-31T09:00:00Z", false, Some("UTC")).unwrap();
        assert_eq!(leap.civil_date.as_deref(), Some("2024-02-29"));
        let clamp30 = next_occurrence("RRULE:FREQ=MONTHLY;BYMONTHDAY=31", "2026-03-31T09:00:00Z", false, Some("UTC")).unwrap();
        assert_eq!(clamp30.civil_date.as_deref(), Some("2026-04-30"));
    }

    #[test]
    fn test_erule_custom_bydate() {
        let res = next_occurrence(
            "ERULE:NAME=CUSTOM;BYDATE=20240629,20240702,20240705",
            "2024-06-29T00:00:00Z",
            true,
            Some("UTC"),
        )
        .unwrap();
        assert_eq!(res.civil_date.as_deref(), Some("2024-07-02"));
    }

    #[test]
    fn test_reminder_triggers() {
        let tz = parse_tz(Some("Europe/Moscow"));
        let due_all_day = DateTime::parse_from_rfc3339("2022-09-23T21:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let fire = compute_reminder_fire_time("TRIGGER:P0DT9H0M0S", due_all_day, true, tz).unwrap();
        // 2022-09-24 09:00 MSK = 2022-09-24 06:00 UTC
        assert_eq!(fire.to_rfc3339(), "2022-09-24T06:00:00+00:00");

        let due_timed = DateTime::parse_from_rfc3339("2026-12-17T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let fire2 = compute_reminder_fire_time("TRIGGER:-PT30M", due_timed, false, tz).unwrap();
        assert_eq!(fire2.to_rfc3339(), "2026-12-17T11:30:00+00:00");

        // All-day negative offsets and PT0S anchor at 09:00 local (MSK = UTC+3) instead of 00:00
        let fire_pt0 = compute_reminder_fire_time("TRIGGER:PT0S", due_all_day, true, tz).unwrap();
        assert_eq!(fire_pt0.to_rfc3339(), "2022-09-24T06:00:00+00:00");
        let fire_m15 = compute_reminder_fire_time("TRIGGER:-PT15M", due_all_day, true, tz).unwrap();
        assert_eq!(fire_m15.to_rfc3339(), "2022-09-24T05:45:00+00:00");
        let fire_m1h = compute_reminder_fire_time("TRIGGER:-PT1H", due_all_day, true, tz).unwrap();
        assert_eq!(fire_m1h.to_rfc3339(), "2022-09-24T05:00:00+00:00");
    }
}
