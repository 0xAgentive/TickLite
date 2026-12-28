use anyhow::Result;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Timelike, Utc, Weekday};
use std::collections::{BTreeMap, HashMap};

use crate::db::Database;
use crate::models::*;
use crate::recurrence::{from_civil_in_tz, parse_tz};

fn parse_utc(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn weekday_ru(w: Weekday) -> &'static str {
    match w {
        Weekday::Mon => "Пн",
        Weekday::Tue => "Вт",
        Weekday::Wed => "Ср",
        Weekday::Thu => "Чт",
        Weekday::Fri => "Пт",
        Weekday::Sat => "Сб",
        Weekday::Sun => "Вс",
    }
}

fn heatmap_level(minutes: i64, tasks_done: i64) -> u8 {
    if minutes > 0 {
        if minutes >= 300 {
            4
        } else if minutes >= 180 {
            3
        } else if minutes >= 60 {
            2
        } else {
            1
        }
    } else if tasks_done > 0 {
        if tasks_done >= 12 {
            4
        } else if tasks_done >= 6 {
            3
        } else if tasks_done >= 3 {
            2
        } else {
            1
        }
    } else {
        0
    }
}

/// Computes comprehensive Statistics across Overview, Tasks, Focus & Habits for any period.
pub fn compute_statistics_bundle(
    db: &Database,
    period: &str,
    custom_from: Option<&str>,
    custom_to: Option<&str>,
    tz_name: Option<&str>,
    exclude_anomalies: bool,
) -> Result<StatisticsBundleDto> {
    const ANOMALY_DURATION_SEC: i64 = 4 * 3600;
    let eff_tz = tz_name.map(str::trim).filter(|s| !s.is_empty());
    let tz_opt = eff_tz.map(|t| parse_tz(Some(t)));
    let now_utc = Utc::now();
    let local_today = crate::jedi::resolve_today_date(eff_tz);
    let to_local_date = |dt: DateTime<Utc>| -> NaiveDate {
        match tz_opt {
            Some(tz) => dt.with_timezone(&tz).date_naive(),
            None => dt.with_timezone(&chrono::Local).date_naive(),
        }
    };
    let to_local_dt = |dt: DateTime<Utc>| -> (NaiveDate, u32, u32) {
        match tz_opt {
            Some(tz) => {
                let l = dt.with_timezone(&tz);
                (l.date_naive(), l.hour(), l.weekday().num_days_from_monday())
            }
            None => {
                let l = dt.with_timezone(&chrono::Local);
                (l.date_naive(), l.hour(), l.weekday().num_days_from_monday())
            }
        }
    };

    let earliest_item_str: Option<String> = db
        .conn
        .query_row("SELECT MIN(COALESCE(created_at, completed_at)) FROM items", [], |r| r.get(0))
        .unwrap_or(None);
    let earliest_focus_str: Option<String> = db
        .conn
        .query_row(
            "SELECT MIN(started_at) FROM focus_sessions_log WHERE completed = 1",
            [],
            |r| r.get(0),
        )
        .unwrap_or(None);
    let earliest_date = [earliest_item_str, earliest_focus_str]
        .into_iter()
        .flatten()
        .filter_map(|s| parse_utc(&s))
        .map(to_local_date)
        .min()
        .unwrap_or(local_today - Duration::days(30));

    let norm_period = match period.trim() {
        "day" | "today" => "day",
        "week" => "week",
        "month" => "month",
        "year" => "year",
        "all" => "all",
        "custom" => "custom",
        _ => "month",
    };

    let (from_date, to_date) = match norm_period {
        "day" => (local_today, local_today),
        "week" => (local_today - Duration::days(6), local_today),
        "month" => (local_today - Duration::days(29), local_today),
        "year" => (local_today - Duration::days(364), local_today),
        "all" => (earliest_date.min(local_today), local_today),
        "custom" => {
            let f = custom_from
                .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
                .unwrap_or(local_today - Duration::days(29));
            let t = custom_to
                .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok())
                .unwrap_or(local_today);
            if f <= t {
                (f, t)
            } else {
                (t, f)
            }
        }
        _ => (local_today - Duration::days(29), local_today),
    };

    let span_days = ((to_date - from_date).num_days() + 1).max(1);
    let prev_to = from_date - Duration::days(1);
    let prev_from = prev_to - Duration::days(span_days - 1);

    let to_local_hm = |dt: DateTime<Utc>| -> String {
        match tz_opt {
            Some(tz) => dt.with_timezone(&tz).format("%H:%M").to_string(),
            None => dt.with_timezone(&chrono::Local).format("%H:%M").to_string(),
        }
    };
    let to_utc_ms = |d: NaiveDate| -> i64 {
        let mid = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
        match tz_opt {
            Some(tz) => from_civil_in_tz(d, mid, tz).timestamp_millis(),
            None => crate::jedi::local_civil_to_utc(d, mid).timestamp_millis(),
        }
    };
    let cur_start_ms = to_utc_ms(from_date);
    let cur_end_ms = to_utc_ms(to_date + Duration::days(1));
    let prev_start_ms = to_utc_ms(prev_from);
    let prev_end_ms = cur_start_ms;
    let today_start_ms = to_utc_ms(local_today);
    let today_end_ms = to_utc_ms(local_today + Duration::days(1));
    let yest_start_ms = to_utc_ms(local_today - Duration::days(1));
    let heat_start = local_today - Duration::days(364);
    let heat_start_ms = to_utc_ms(heat_start);

    // Overall inventory
    let total_items_all_time: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM items WHERE status != 'trashed'", [], |r| r.get(0))
        .unwrap_or(0);
    let total_completed_all_time: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM items WHERE status = 'completed'", [], |r| r.get(0))
        .unwrap_or(0);
    let lists_count: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM lists WHERE archived = 0", [], |r| r.get(0))
        .unwrap_or(0);
    let open_total: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open' AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let current_overdue_open: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open' AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
               AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?1",
            [today_start_ms],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let days_active = ((local_today - earliest_date).num_days() + 1).max(1);
    let (total_pomo_all_time, total_focus_minutes_all_time, today_pomo, today_focus_minutes) =
        db.get_focus_totals().unwrap_or((0, 0, 0, 0));

    // List metadata map
    let mut list_meta: HashMap<String, (String, Option<String>)> = HashMap::new();
    {
        let mut s = db.conn.prepare("SELECT uid, name, color FROM lists")?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for r in rows {
            let (u, n, c) = r?;
            list_meta.insert(u, (n, c));
        }
    }
    let mut tag_colors: HashMap<String, (String, Option<String>)> = HashMap::new();
    {
        let mut s = db.conn.prepare("SELECT uid, label, color FROM tags")?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for r in rows {
            let (u, l, c) = r?;
            tag_colors.insert(u, (l, c));
        }
    }

    // Read completed & cancelled items once for fast in-memory aggregation (even for 30k+ rows ~15ms)
    let mut cur_completed = 0i64;
    let mut prev_completed = 0i64;
    let mut today_completed = 0i64;
    let mut yesterday_completed = 0i64;
    let mut cur_cancelled = 0i64;
    let mut cur_created = 0i64;
    let mut prev_created = 0i64;
    let mut on_time = 0i64;
    let mut overdue_completed = 0i64;
    let mut undated_completed = 0i64;
    let mut lead_hours: Vec<f64> = Vec::new();

    let mut list_counts: HashMap<String, i64> = HashMap::new();
    let mut tag_counts: HashMap<String, i64> = HashMap::new();
    let mut prio_counts: HashMap<&'static str, i64> = HashMap::new();
    let mut weekday_counts: HashMap<u32, i64> = HashMap::new();

    let mut daily_tasks_done: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let mut daily_tasks_created: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let mut hourly_tasks_done = [0i64; 24];

    {
        let mut stmt = db.conn.prepare(
            "SELECT i.status, i.list_uid, i.priority, i.tags_json, i.due_epoch_ms, i.created_at, i.completed_at, i.updated_at
             FROM items i
             WHERE i.status != 'trashed'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i32>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?;
        for row_res in rows {
            let (status, list_uid, prio_i, tags_raw, due_ms, cr_at, comp_at, upd_at) = row_res?;
            if let Some(cr_dt) = cr_at.as_deref().and_then(parse_utc) {
                let ms = cr_dt.timestamp_millis();
                let d = to_local_date(cr_dt);
                if ms >= cur_start_ms && ms < cur_end_ms {
                    cur_created += 1;
                } else if ms >= prev_start_ms && ms < prev_end_ms {
                    prev_created += 1;
                }
                if d >= from_date && d <= to_date {
                    *daily_tasks_created.entry(d).or_default() += 1;
                }
            }

            if status == "cancelled" {
                let ts_ms = upd_at
                    .as_deref()
                    .and_then(parse_utc)
                    .map(|dt| dt.timestamp_millis())
                    .unwrap_or(0);
                if ts_ms >= cur_start_ms && ts_ms < cur_end_ms {
                    cur_cancelled += 1;
                }
                continue;
            }
            if status != "completed" {
                continue;
            }
            let Some(comp_dt) = comp_at.as_deref().or(upd_at.as_deref()).and_then(parse_utc) else {
                continue;
            };
            let ms = comp_dt.timestamp_millis();
            let (comp_date, comp_hour, comp_wd) = to_local_dt(comp_dt);

            if ms >= today_start_ms && ms < today_end_ms {
                today_completed += 1;
            } else if ms >= yest_start_ms && ms < today_start_ms {
                yesterday_completed += 1;
            }

            if ms >= heat_start_ms && ms < today_end_ms {
                *daily_tasks_done.entry(comp_date).or_default() += 1;
            }

            if norm_period != "all" && ms >= prev_start_ms && ms < prev_end_ms {
                prev_completed += 1;
            }

            if ms >= cur_start_ms && ms < cur_end_ms {
                cur_completed += 1;
                let hr = comp_hour as usize;
                if hr < 24 {
                    hourly_tasks_done[hr] += 1;
                }
                *weekday_counts
                    .entry(comp_wd)
                    .or_default() += 1;
                *list_counts.entry(list_uid).or_default() += 1;
                let p_key = match prio_i {
                    3 => "Высокий",
                    2 => "Средний",
                    1 => "Низкий",
                    _ => "Без приоритета",
                };
                *prio_counts.entry(p_key).or_default() += 1;

                let tags: Vec<String> = serde_json::from_str(&tags_raw).unwrap_or_default();
                for tg in tags {
                    let clean = tg.trim().trim_start_matches('#').to_lowercase();
                    if !clean.is_empty() {
                        *tag_counts.entry(clean).or_default() += 1;
                    }
                }

                match due_ms {
                    None => undated_completed += 1,
                    Some(dm) => {
                        // Add +24h tolerance for all-day tasks anchored at midnight
                        if ms <= dm + 86_400_000 {
                            on_time += 1;
                        } else {
                            overdue_completed += 1;
                        }
                    }
                }

                if let Some(cr_dt) = cr_at.as_deref().and_then(parse_utc) {
                    let diff_h = (comp_dt - cr_dt).num_minutes() as f64 / 60.0;
                    if diff_h >= 0.0 && diff_h <= 8760.0 {
                        lead_hours.push(diff_h);
                    }
                }
            }
        }
    }

    lead_hours.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_lead_hours = if lead_hours.is_empty() {
        0.0
    } else {
        ((lead_hours[lead_hours.len() / 2]) * 10.0).round() / 10.0
    };

    let denom_cur = cur_completed + cur_cancelled + cur_created.max(0);
    let completion_rate_pct = if denom_cur > 0 {
        (((cur_completed as f64 / denom_cur as f64) * 1000.0).round() / 10.0).min(100.0)
    } else {
        0.0
    };
    let denom_prev = prev_completed + prev_created.max(0);
    let prev_completion_rate_pct = if denom_prev > 0 {
        (((prev_completed as f64 / denom_prev as f64) * 1000.0).round() / 10.0).min(100.0)
    } else {
        0.0
    };

    // Longest overdue open tasks
    let mut longest_overdue = Vec::new();
    {
        let mut s = db.conn.prepare(
            "SELECT i.uid, i.title, COALESCE(i.list_name, l.name), i.due_at, i.due_epoch_ms, i.priority
             FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open' AND i.kind != 'note' AND COALESCE(l.kind, 'task') != 'note'
               AND i.due_epoch_ms IS NOT NULL AND i.due_epoch_ms < ?1
             ORDER BY i.due_epoch_ms ASC
             LIMIT 10",
        )?;
        let rows = s.query_map([today_start_ms], |r| {
            let dm: i64 = r.get(4)?;
            let days_od = ((today_start_ms - dm) / 86_400_000).max(1);
            let prio_i: i32 = r.get(5)?;
            Ok(StatsOverdueTaskRow {
                uid: r.get(0)?,
                title: r.get(1)?,
                list_name: r.get(2)?,
                due_at: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                days_overdue: days_od,
                priority: int_to_priority(prio_i).to_string(),
            })
        })?;
        for r in rows {
            longest_overdue.push(r?);
        }
    }

    // Focus sessions aggregation
    let focus_cfg = db.load_focus_config()?;
    let recent_logs = db.list_focus_log(60)?;
    let mut cur_pomo_count = 0i64;
    let mut prev_pomo_count = 0i64;
    let mut cur_focus_sec = 0i64;
    let mut prev_focus_sec = 0i64;
    let mut yest_pomo_count = 0i64;
    let mut yest_focus_sec = 0i64;
    let mut total_logged_focus = 0i64;
    let mut filtered_anomalies_count = 0i64;
    let mut filtered_anomalies_sec = 0i64;

    let mut focus_list_sec: HashMap<String, i64> = HashMap::new();
    let mut focus_task_sec: HashMap<String, (String, i64)> = HashMap::new();
    let mut focus_tag_sec: HashMap<String, i64> = HashMap::new();
    let mut hourly_focus_sec = [0i64; 24];
    let mut daily_focus_sec: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let mut daily_focus_cnt: BTreeMap<NaiveDate, i64> = BTreeMap::new();

    {
        let mut s = db.conn.prepare(
            "SELECT f.item_uid, i.title, i.list_uid, i.tags_json, f.started_at, f.ended_at, f.duration_sec
             FROM focus_sessions_log f
             LEFT JOIN items i ON i.uid = f.item_uid
             WHERE f.completed = 1",
        )?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?;
        for r in rows {
            total_logged_focus += 1;
            let (item_uid, item_title, list_uid, tags_raw, st_at, en_at, dur_sec) = r?;
            if dur_sec > ANOMALY_DURATION_SEC {
                filtered_anomalies_count += 1;
                filtered_anomalies_sec += dur_sec;
                if exclude_anomalies {
                    continue;
                }
            }
            let Some(dt) = parse_utc(&en_at).or_else(|| parse_utc(&st_at)) else { continue };
            let ms = dt.timestamp_millis();
            let (local_d, local_hour, _) = to_local_dt(dt);

            if ms >= yest_start_ms && ms < today_start_ms {
                yest_pomo_count += 1;
                yest_focus_sec += dur_sec;
            }
            if ms >= heat_start_ms && ms < today_end_ms {
                *daily_focus_sec.entry(local_d).or_default() += dur_sec;
                *daily_focus_cnt.entry(local_d).or_default() += 1;
            }
            if norm_period != "all" && ms >= prev_start_ms && ms < prev_end_ms {
                prev_pomo_count += 1;
                prev_focus_sec += dur_sec;
            }
            if ms >= cur_start_ms && ms < cur_end_ms {
                cur_pomo_count += 1;
                cur_focus_sec += dur_sec;
                let hr = local_hour as usize;
                if hr < 24 {
                    hourly_focus_sec[hr] += dur_sec;
                }
                let lkey = list_uid.unwrap_or_else(|| "_unlinked".into());
                *focus_list_sec.entry(lkey).or_default() += dur_sec;

                let t_uid = item_uid.unwrap_or_else(|| "_unlinked".into());
                let t_label = item_title.unwrap_or_else(|| "Свободный фокус".into());
                let entry = focus_task_sec.entry(t_uid).or_insert((t_label, 0));
                entry.1 += dur_sec;

                if let Some(traw) = tags_raw {
                    let tgs: Vec<String> = serde_json::from_str(&traw).unwrap_or_default();
                    for tg in tgs {
                        let clean = tg.trim().trim_start_matches('#').to_lowercase();
                        if !clean.is_empty() {
                            *focus_tag_sec.entry(clean).or_default() += dur_sec;
                        }
                    }
                }
            }
        }
    }

    // Habits aggregation (Amendment #6: exclude vaccine & indicator from classic completion %)
    let habits_list = db.list_habits()?;
    let active_habits_count = habits_list
        .iter()
        .filter(|h| h.status == "active" && crate::jedi::is_classic_habit_kind(&h.jedi_kind))
        .count() as i64;
    let total_habit_checkins_all: i64 = db
        .conn
        .query_row("SELECT COUNT(*) FROM habit_checkins", [], |r| r.get(0))
        .unwrap_or(0);

    let from_stamp = from_date.format("%Y%m%d").to_string().parse::<i64>().unwrap_or(0);
    let to_stamp = to_date.format("%Y%m%d").to_string().parse::<i64>().unwrap_or(99999999);
    let heat_from_stamp = heat_start.format("%Y%m%d").to_string().parse::<i64>().unwrap_or(0);
    let habit_kind_map: HashMap<String, &str> = habits_list
        .iter()
        .map(|h| (h.uid.clone(), h.jedi_kind.as_str()))
        .collect();

    let mut habit_period_cnt: HashMap<String, i64> = HashMap::new();
    let mut habit_all_stamps: HashMap<String, Vec<i64>> = HashMap::new();
    let mut daily_habits_done: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    {
        let mut s = db.conn.prepare("SELECT habit_uid, stamp, value, goal FROM habit_checkins")?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, f64>(3)?,
            ))
        })?;
        for r in rows {
            let (h_uid, st, val, goal) = r?;
            let jkind = habit_kind_map.get(&h_uid).copied().unwrap_or("practice");
            if crate::jedi::is_habit_day_recorded(jkind, val, goal) {
                habit_all_stamps.entry(h_uid.clone()).or_default().push(st);
                if st >= from_stamp && st <= to_stamp {
                    *habit_period_cnt.entry(h_uid).or_default() += 1;
                }
                if st >= heat_from_stamp && crate::jedi::is_classic_habit_kind(jkind) {
                    let y = (st / 10000) as i32;
                    let m = ((st / 100) % 100) as u32;
                    let d = (st % 100) as u32;
                    if let Some(nd) = NaiveDate::from_ymd_opt(y, m, d) {
                        *daily_habits_done.entry(nd).or_default() += 1;
                    }
                }
            }
        }
    }

    let mut habit_rows = Vec::with_capacity(habits_list.len());
    let mut period_total_checkins = 0i64;
    for h in &habits_list {
        let p_cnt = habit_period_cnt.get(&h.uid).copied().unwrap_or(0);
        let is_classic = crate::jedi::is_classic_habit_kind(&h.jedi_kind);
        if h.status == "active" && is_classic {
            period_total_checkins += p_cnt;
        }
        let mut best_streak = h.current_streak;
        if let Some(stamps) = habit_all_stamps.get(&h.uid) {
            let mut sorted = stamps.clone();
            sorted.sort_unstable();
            sorted.dedup();
            let mut run = 0i64;
            let mut prev_d: Option<NaiveDate> = None;
            for st in sorted {
                let y = (st / 10000) as i32;
                let m = ((st / 100) % 100) as u32;
                let d = (st % 100) as u32;
                if let Some(nd) = NaiveDate::from_ymd_opt(y, m, d) {
                    if prev_d.map(|p| nd - p == Duration::days(1)).unwrap_or(false) {
                        run += 1;
                    } else {
                        run = 1;
                    }
                    if run > best_streak {
                        best_streak = run;
                    }
                    prev_d = Some(nd);
                }
            }
        }
        let rate = (((p_cnt as f64 / span_days as f64) * 1000.0).round() / 10.0).min(100.0);
        habit_rows.push(StatsHabitRowDto {
            uid: h.uid.clone(),
            name: h.name.clone(),
            icon: h.icon.clone(),
            color: h.color.clone(),
            status: h.status.clone(),
            current_streak: h.current_streak,
            best_streak,
            period_checkins: p_cnt,
            total_checkins: h.total_checkins,
            completion_rate_pct: rate,
        });
    }
    let overall_habit_rate = if active_habits_count > 0 {
        (((period_total_checkins as f64 / (active_habits_count * span_days) as f64) * 1000.0).round() / 10.0).min(100.0)
    } else {
        0.0
    };

    // Trends (sampled cleanly into <= 31 points so SVG charts stay crisp & readable)
    let trend_span = if norm_period == "day" { 7 } else { span_days.min(90) };
    let trend_start = to_date - Duration::days(trend_span - 1);
    let step_days = if trend_span > 31 { (trend_span + 29) / 30 } else { 1 };
    let mut trends = Vec::new();
    let mut cursor = trend_start;
    while cursor <= to_date {
        let bucket_end = (cursor + Duration::days(step_days - 1)).min(to_date);
        let mut comp = 0i64;
        let mut cr = 0i64;
        let mut pomo = 0i64;
        let mut fsec = 0i64;
        let mut d = cursor;
        while d <= bucket_end {
            comp += daily_tasks_done.get(&d).copied().unwrap_or(0);
            cr += daily_tasks_created.get(&d).copied().unwrap_or(0);
            pomo += daily_focus_cnt.get(&d).copied().unwrap_or(0);
            fsec += daily_focus_sec.get(&d).copied().unwrap_or(0);
            d += Duration::days(1);
        }
        let denom = comp + cr;
        let rate = if denom > 0 {
            ((comp as f64 / denom as f64) * 100.0).round()
        } else {
            0.0
        };
        trends.push(StatsTrendPoint {
            key: cursor.format("%Y-%m-%d").to_string(),
            label: cursor.format("%d.%m").to_string(),
            completed: comp,
            created: cr,
            rate_pct: rate,
            pomo_count: pomo,
            focus_minutes: fsec / 60,
        });
        cursor = bucket_end + Duration::days(1);
    }

    // Breakdown builders
    let build_rows = |map: HashMap<String, i64>, total: i64, resolver: &dyn Fn(&str) -> (String, Option<String>)| -> Vec<StatsBreakdownRow> {
        let denom = total.max(1) as f64;
        let mut vec: Vec<StatsBreakdownRow> = map
            .into_iter()
            .filter(|(_, v)| *v > 0)
            .map(|(k, v)| {
                let (lbl, clr) = resolver(&k);
                StatsBreakdownRow {
                    uid: k,
                    label: lbl,
                    color: clr,
                    value: v,
                    share_pct: ((v as f64 / denom) * 1000.0).round() / 10.0,
                }
            })
            .collect();
        vec.sort_by(|a, b| b.value.cmp(&a.value));
        vec.truncate(12);
        vec
    };

    let by_list = build_rows(list_counts, cur_completed, &|uid| {
        list_meta
            .get(uid)
            .map(|(n, c)| (n.clone(), c.clone()))
            .unwrap_or_else(|| (uid.to_string(), None))
    });
    let by_tag = build_rows(tag_counts, cur_completed, &|uid| {
        tag_colors
            .get(uid)
            .map(|(l, c)| (format!("#{l}"), c.clone()))
            .unwrap_or_else(|| (format!("#{uid}"), None))
    });
    let by_priority: Vec<StatsBreakdownRow> = [
        ("Высокий", Some("#FF4D6D")),
        ("Средний", Some("#F59E0B")),
        ("Низкий", Some("#3B82F6")),
        ("Без приоритета", Some("#6B7280")),
    ]
    .iter()
    .map(|(label, clr)| {
        let val = prio_counts.get(*label).copied().unwrap_or(0);
        StatsBreakdownRow {
            uid: label.to_string(),
            label: label.to_string(),
            color: clr.map(String::from),
            value: val,
            share_pct: if cur_completed > 0 {
                ((val as f64 / cur_completed as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            },
        }
    })
    .collect();

    let weekdays = [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
        Weekday::Sat,
        Weekday::Sun,
    ];
    let by_weekday: Vec<StatsBreakdownRow> = weekdays
        .iter()
        .map(|wd| {
            let idx = wd.num_days_from_monday();
            let val = weekday_counts.get(&idx).copied().unwrap_or(0);
            StatsBreakdownRow {
                uid: idx.to_string(),
                label: weekday_ru(*wd).to_string(),
                color: Some("#9A7CE0".into()),
                value: val,
                share_pct: if cur_completed > 0 {
                    ((val as f64 / cur_completed as f64) * 1000.0).round() / 10.0
                } else {
                    0.0
                },
            }
        })
        .collect();

    let cur_focus_min = cur_focus_sec / 60;
    let focus_by_list = {
        let mins_map: HashMap<String, i64> = focus_list_sec
            .into_iter()
            .map(|(k, sec)| (k, (sec / 60).max(1)))
            .collect();
        let tot: i64 = mins_map.values().sum();
        build_rows(mins_map, tot, &|uid| {
            if uid == "_unlinked" {
                ("Без списка".into(), Some("#6B7280".into()))
            } else {
                list_meta
                    .get(uid)
                    .map(|(n, c)| (n.clone(), c.clone()))
                    .unwrap_or_else(|| (uid.to_string(), None))
            }
        })
    };
    let focus_by_tag = {
        let mins_map: HashMap<String, i64> = focus_tag_sec
            .into_iter()
            .map(|(k, sec)| (k, (sec / 60).max(1)))
            .collect();
        let tot: i64 = mins_map.values().sum();
        build_rows(mins_map, tot, &|uid| {
            tag_colors
                .get(uid)
                .map(|(l, c)| (format!("#{l}"), c.clone()))
                .unwrap_or_else(|| (format!("#{uid}"), None))
        })
    };
    let focus_by_task = {
        let tot_mins: i64 = focus_task_sec.values().map(|(_, s)| (*s / 60).max(1)).sum();
        let denom = tot_mins.max(1) as f64;
        let mut rows: Vec<StatsBreakdownRow> = focus_task_sec
            .into_iter()
            .map(|(uid, (lbl, sec))| {
                let m = (sec / 60).max(1);
                StatsBreakdownRow {
                    uid,
                    label: lbl,
                    color: Some("#9A7CE0".into()),
                    value: m,
                    share_pct: ((m as f64 / denom) * 1000.0).round() / 10.0,
                }
            })
            .collect();
        rows.sort_by(|a, b| b.value.cmp(&a.value));
        rows.truncate(12);
        rows
    };

    let hourly_profile: Vec<StatsHourlyBucket> = (0..24)
        .map(|h| {
            let fmin = hourly_focus_sec[h] / 60;
            StatsHourlyBucket {
                hour: h as u32,
                label: format!("{h:02}"),
                focus_minutes: fmin,
                pomo_count: if fmin > 0 { (fmin + 24) / 25 } else { 0 },
                tasks_completed: hourly_tasks_done[h],
            }
        })
        .collect();

    let mut yearly_heatmap = Vec::with_capacity(365);
    for i in 0..365 {
        let d = heat_start + Duration::days(i);
        let fmin = daily_focus_sec.get(&d).copied().unwrap_or(0) / 60;
        let pomo = daily_focus_cnt.get(&d).copied().unwrap_or(0);
        let tdone = daily_tasks_done.get(&d).copied().unwrap_or(0);
        let hdone = daily_habits_done.get(&d).copied().unwrap_or(0);
        yearly_heatmap.push(StatsHeatmapCell {
            date: d.format("%Y-%m-%d").to_string(),
            focus_minutes: fmin,
            pomo_count: pomo,
            tasks_completed: tdone,
            habits_done: hdone,
            level: heatmap_level(fmin, tdone),
        });
    }

    let achievement_score = total_completed_all_time * 3 + total_pomo_all_time * 2 + total_habit_checkins_all * 2;
    let filtered_anomalies_minutes = filtered_anomalies_sec / 60;
    let effective_total_pomo_all_time = if exclude_anomalies {
        total_pomo_all_time.saturating_sub(filtered_anomalies_count)
    } else {
        total_pomo_all_time
    };
    let effective_total_focus_minutes_all_time = if exclude_anomalies {
        total_focus_minutes_all_time.saturating_sub(filtered_anomalies_minutes)
    } else {
        total_focus_minutes_all_time
    };

    let day_detail = if norm_period == "day" || from_date == to_date {
        let day_date = from_date;
        let day_stamp = day_date.format("%Y%m%d").to_string().parse::<i64>().unwrap_or(0);
        let day_start_ms = to_utc_ms(day_date);
        let day_end_ms = to_utc_ms(day_date + Duration::days(1));

        let mut completed_tasks = Vec::new();
        let mut planned_tasks = Vec::new();
        let mut day_overdue_count = 0i64;
        {
            let mut s = db.conn.prepare(
                "SELECT i.uid, i.title, i.list_uid, COALESCE(i.list_name, l.name), l.color, i.priority, i.status, i.due_at, i.due_epoch_ms, i.completed_at, i.updated_at, i.kind, COALESCE(l.kind, 'task'), COALESCE(l.smart_list_visibility, 'all')
                 FROM items i LEFT JOIN lists l ON l.uid = i.list_uid
                 WHERE i.status IN ('open', 'completed')",
            )?;
            let rows = s.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, i32>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<String>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, String>(11)?,
                    r.get::<_, String>(12)?,
                    r.get::<_, String>(13)?,
                ))
            })?;
            for row_res in rows {
                let (uid, title, list_uid, list_name, list_color, prio_i, status, due_at, due_ms, comp_at, upd_at, kind, list_kind, smart_vis) = row_res?;
                if status == "completed" {
                    let Some(comp_dt) = comp_at.as_deref().or(upd_at.as_deref()).and_then(parse_utc) else {
                        continue;
                    };
                    let ms = comp_dt.timestamp_millis();
                    if ms >= day_start_ms && ms < day_end_ms {
                        let time_label = Some(to_local_hm(comp_dt));
                        completed_tasks.push(StatsDayTaskDto {
                            uid,
                            title,
                            list_uid,
                            list_name,
                            list_color,
                            priority: int_to_priority(prio_i).to_string(),
                            status,
                            completed_at: comp_at.or(upd_at),
                            due_at,
                            time_label,
                        });
                    }
                } else if status == "open" && kind != "note" && list_kind != "note" && smart_vis != "hide" {
                    if let Some(dm) = due_ms {
                        if dm >= day_start_ms && dm < day_end_ms {
                            let time_label = due_at
                                .as_deref()
                                .and_then(parse_utc)
                                .map(&to_local_hm);
                            planned_tasks.push(StatsDayTaskDto {
                                uid,
                                title,
                                list_uid,
                                list_name,
                                list_color,
                                priority: int_to_priority(prio_i).to_string(),
                                status,
                                completed_at: None,
                                due_at,
                                time_label,
                            });
                        } else if dm < day_start_ms && day_date == local_today {
                            day_overdue_count += 1;
                        }
                    }
                }
            }
        }
        completed_tasks.sort_by(|a, b| b.completed_at.cmp(&a.completed_at));
        planned_tasks.sort_by(|a, b| a.due_at.cmp(&b.due_at));

        let mut focus_sessions = Vec::new();
        {
            let mut s = db.conn.prepare(
                "SELECT f.id, f.item_uid, i.title, COALESCE(i.list_name, l.name), l.color, f.started_at, f.ended_at, f.duration_sec, f.mode
                 FROM focus_sessions_log f
                 LEFT JOIN items i ON i.uid = f.item_uid
                 LEFT JOIN lists l ON l.uid = i.list_uid
                 WHERE f.completed = 1
                 ORDER BY f.ended_at DESC",
            )?;
            let rows = s.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, String>(8)?,
                ))
            })?;
            for row_res in rows {
                let (id, item_uid, item_title, list_name, list_color, st_at, en_at, dur_sec, mode) = row_res?;
                if exclude_anomalies && dur_sec > ANOMALY_DURATION_SEC {
                    continue;
                }
                let Some(en_dt) = parse_utc(&en_at).or_else(|| parse_utc(&st_at)) else { continue };
                let ms = en_dt.timestamp_millis();
                if ms >= day_start_ms && ms < day_end_ms {
                    let st_lbl = to_local_hm(parse_utc(&st_at).unwrap_or(en_dt));
                    let en_lbl = to_local_hm(en_dt);
                    focus_sessions.push(StatsDaySessionDto {
                        id,
                        item_uid,
                        item_title,
                        list_name,
                        list_color,
                        started_at: st_at,
                        ended_at: en_at,
                        start_label: st_lbl,
                        end_label: en_lbl,
                        duration_min: (dur_sec / 60).max(1),
                        mode,
                    });
                }
            }
        }
        focus_sessions.sort_by(|a, b| a.started_at.cmp(&b.started_at));

        let mut day_habit_vals: HashMap<String, (f64, f64)> = HashMap::new();
        {
            let mut s = db.conn.prepare(
                "SELECT habit_uid, value, goal FROM habit_checkins WHERE stamp = ?1",
            )?;
            let rows = s.query_map([day_stamp], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))
            })?;
            for r in rows {
                let (h_uid, val, goal) = r?;
                day_habit_vals.insert(h_uid, (val, goal));
            }
        }
        let mut day_habits = Vec::new();
        let mut day_habits_done = 0i64;
        for h in habits_list.iter().filter(|h| h.status == "active") {
            let (val, goal) = day_habit_vals.get(&h.uid).copied().unwrap_or((0.0, h.goal));
            let eff_goal = if goal > 0.0 { goal } else { h.goal.max(1.0) };
            let done = crate::jedi::is_habit_day_recorded(&h.jedi_kind, val, eff_goal);
            if done && crate::jedi::is_classic_habit_kind(&h.jedi_kind) {
                day_habits_done += 1;
            }
            day_habits.push(StatsDayHabitDto {
                uid: h.uid.clone(),
                name: h.name.clone(),
                icon: h.icon.clone(),
                color: h.color.clone(),
                value: val,
                goal: eff_goal,
                unit: h.unit.clone(),
                done,
                current_streak: h.current_streak,
            });
        }

        let mut avg7_comp_sum = 0i64;
        let mut avg7_focus_sum = 0i64;
        let mut last_7_days = Vec::with_capacity(7);
        for offset in (0..7).rev() {
            let d = day_date - Duration::days(offset);
            let comp = daily_tasks_done.get(&d).copied().unwrap_or(0);
            let cr = daily_tasks_created.get(&d).copied().unwrap_or(0);
            let pomo = daily_focus_cnt.get(&d).copied().unwrap_or(0);
            let fmin = daily_focus_sec.get(&d).copied().unwrap_or(0) / 60;
            avg7_comp_sum += comp;
            avg7_focus_sum += fmin;
            let denom = comp + cr;
            last_7_days.push(StatsTrendPoint {
                key: d.format("%Y-%m-%d").to_string(),
                label: d.format("%d.%m").to_string(),
                completed: comp,
                created: cr,
                rate_pct: if denom > 0 { ((comp as f64 / denom as f64) * 100.0).round() } else { 0.0 },
                pomo_count: pomo,
                focus_minutes: fmin,
            });
        }
        let prev_day = day_date - Duration::days(1);
        let prev_day_completed = daily_tasks_done.get(&prev_day).copied().unwrap_or(0);
        let prev_day_focus_minutes = daily_focus_sec.get(&prev_day).copied().unwrap_or(0) / 60;

        let hourly: Vec<StatsDayHourDto> = hourly_profile
            .iter()
            .map(|h| StatsDayHourDto {
                hour: h.hour,
                label: h.label.clone(),
                focus_minutes: h.focus_minutes,
                pomo_count: h.pomo_count,
                tasks_completed: h.tasks_completed,
            })
            .collect();
        let (peak_hour, peak_hour_minutes) = hourly
            .iter()
            .max_by_key(|h| (h.focus_minutes, h.tasks_completed))
            .filter(|h| h.focus_minutes > 0 || h.tasks_completed > 0)
            .map(|h| (Some(h.hour), h.focus_minutes))
            .unwrap_or((None, 0));

        let day_score = cur_completed * 3 + cur_pomo_count * 2 + day_habits_done * 2;
        Some(StatsDayDetailDto {
            date: day_date.format("%Y-%m-%d").to_string(),
            completed_count: cur_completed,
            planned_open_count: planned_tasks.len() as i64,
            overdue_count: if day_date == local_today { day_overdue_count } else { 0 },
            focus_minutes: cur_focus_min,
            pomo_count: cur_pomo_count,
            daily_goal_pomo: focus_cfg.daily_goal,
            avg_7d_completed: ((avg7_comp_sum as f64 / 7.0) * 10.0).round() / 10.0,
            avg_7d_focus_minutes: ((avg7_focus_sum as f64 / 7.0) * 10.0).round() / 10.0,
            prev_day_completed,
            prev_day_focus_minutes,
            habits_done: day_habits_done,
            habits_total: day_habits.len() as i64,
            day_score,
            peak_hour,
            peak_hour_minutes,
            hourly,
            completed_tasks,
            planned_tasks,
            focus_sessions,
            habits: day_habits,
            by_list_focus: focus_by_list.clone(),
            by_list_tasks: by_list.clone(),
            by_priority_tasks: by_priority.clone(),
            last_7_days,
        })
    } else {
        None
    };

    let week_detail = if norm_period == "week" {
        let mut days = Vec::with_capacity(7);
        let mut best_day: Option<(String, i64)> = None;
        let mut worst_day: Option<(String, i64)> = None;
        for offset in 0..span_days.min(7) {
            let d = from_date + Duration::days(offset);
            let comp = daily_tasks_done.get(&d).copied().unwrap_or(0);
            let cr = daily_tasks_created.get(&d).copied().unwrap_or(0);
            let fmin = daily_focus_sec.get(&d).copied().unwrap_or(0) / 60;
            let pomo = daily_focus_cnt.get(&d).copied().unwrap_or(0);
            let hdone = daily_habits_done.get(&d).copied().unwrap_or(0);
            let lbl = format!("{} {}", weekday_ru(d.weekday()), d.format("%d.%m"));
            if best_day.as_ref().map(|(_, v)| comp > *v).unwrap_or(true) {
                best_day = Some((lbl.clone(), comp));
            }
            if worst_day.as_ref().map(|(_, v)| comp < *v).unwrap_or(true) {
                worst_day = Some((lbl.clone(), comp));
            }
            days.push(StatsWeekDayDto {
                date: d.format("%Y-%m-%d").to_string(),
                label: lbl,
                weekday_idx: d.weekday().num_days_from_monday(),
                completed: comp,
                planned: cr,
                focus_minutes: fmin,
                pomo_count: pomo,
                habits_done: hdone,
                habits_total: active_habits_count,
            });
        }
        let mut habits_grid = Vec::new();
        for h in habits_list.iter().filter(|h| h.status == "active").take(12) {
            let mut hdays = Vec::with_capacity(7);
            let mut done_cnt = 0i64;
            let stamps = habit_all_stamps.get(&h.uid);
            for offset in 0..span_days.min(7) {
                let d = from_date + Duration::days(offset);
                let st = d.format("%Y%m%d").to_string().parse::<i64>().unwrap_or(0);
                let ok = stamps.map(|v| v.contains(&st)).unwrap_or(false);
                if ok {
                    done_cnt += 1;
                }
                hdays.push(ok);
            }
            habits_grid.push(StatsWeekHabitRowDto {
                uid: h.uid.clone(),
                name: h.name.clone(),
                icon: h.icon.clone(),
                color: h.color.clone(),
                days: hdays,
                done_count: done_cnt,
            });
        }
        Some(StatsWeekDetailDto {
            days,
            best_day_label: best_day.as_ref().map(|(l, _)| l.clone()),
            best_day_completed: best_day.map(|(_, v)| v).unwrap_or(0),
            worst_day_label: worst_day.as_ref().map(|(l, _)| l.clone()),
            worst_day_completed: worst_day.map(|(_, v)| v).unwrap_or(0),
            prev_week_completed: prev_completed,
            prev_week_focus_minutes: prev_focus_sec / 60,
            habits_grid,
        })
    } else {
        None
    };

    let month_detail = if norm_period == "month" {
        let mut calendar_cells = Vec::new();
        let mut active_days = 0i64;
        let mut weeks = Vec::new();
        let mut w_start = from_date;
        let mut w_idx = 1usize;
        while w_start <= to_date {
            let w_end = (w_start + Duration::days(6)).min(to_date);
            let mut w_comp = 0i64;
            let mut w_fsec = 0i64;
            let mut w_pomo = 0i64;
            let mut d = w_start;
            while d <= w_end {
                let comp = daily_tasks_done.get(&d).copied().unwrap_or(0);
                let fsec = daily_focus_sec.get(&d).copied().unwrap_or(0);
                let fmin = fsec / 60;
                let pomo = daily_focus_cnt.get(&d).copied().unwrap_or(0);
                let hdone = daily_habits_done.get(&d).copied().unwrap_or(0);
                if comp > 0 || fmin > 0 || hdone > 0 {
                    active_days += 1;
                }
                w_comp += comp;
                w_fsec += fsec;
                w_pomo += pomo;
                calendar_cells.push(StatsHeatmapCell {
                    date: d.format("%Y-%m-%d").to_string(),
                    focus_minutes: fmin,
                    pomo_count: pomo,
                    tasks_completed: comp,
                    habits_done: hdone,
                    level: heatmap_level(fmin, comp),
                });
                d += Duration::days(1);
            }
            weeks.push(StatsMonthWeekBucketDto {
                label: format!("W{w_idx}"),
                from_date: w_start.format("%d.%m").to_string(),
                to_date: w_end.format("%d.%m").to_string(),
                completed: w_comp,
                focus_minutes: w_fsec / 60,
                pomo_count: w_pomo,
            });
            w_idx += 1;
            w_start = w_end + Duration::days(1);
        }
        Some(StatsMonthDetailDto {
            weeks,
            calendar_cells,
            prev_month_completed: prev_completed,
            prev_month_focus_minutes: prev_focus_sec / 60,
            active_days,
            total_days: span_days,
        })
    } else {
        None
    };

    let year_detail = if norm_period == "year" || norm_period == "all" {
        let mut month_buckets: BTreeMap<(i32, u32), (i64, i64, i64)> = BTreeMap::new();
        let mut active_days = 0i64;
        let mut best_streak = 0i64;
        let mut cur_streak = 0i64;
        let mut d = heat_start;
        while d <= local_today {
            let comp = daily_tasks_done.get(&d).copied().unwrap_or(0);
            let fsec = daily_focus_sec.get(&d).copied().unwrap_or(0);
            let pomo = daily_focus_cnt.get(&d).copied().unwrap_or(0);
            let hdone = daily_habits_done.get(&d).copied().unwrap_or(0);
            let entry = month_buckets.entry((d.year(), d.month())).or_insert((0, 0, 0));
            entry.0 += comp;
            entry.1 += fsec;
            entry.2 += pomo;
            if comp > 0 || fsec >= 60 || hdone > 0 {
                active_days += 1;
                cur_streak += 1;
                if cur_streak > best_streak {
                    best_streak = cur_streak;
                }
            } else {
                cur_streak = 0;
            }
            d += Duration::days(1);
        }
        let mut best_month: Option<(String, i64)> = None;
        let months: Vec<StatsYearMonthBucketDto> = month_buckets
            .into_iter()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|((y, m), (comp, fsec, pomo))| {
                let lbl = format!("{m:02}.{y:04}");
                if best_month.as_ref().map(|(_, v)| comp > *v).unwrap_or(true) {
                    best_month = Some((lbl.clone(), comp));
                }
                StatsYearMonthBucketDto {
                    month_key: format!("{y:04}-{m:02}"),
                    label: lbl,
                    completed: comp,
                    focus_minutes: fsec / 60,
                    pomo_count: pomo,
                }
            })
            .collect();
        let mut top_lists = by_list.clone();
        top_lists.truncate(6);
        Some(StatsYearDetailDto {
            months,
            best_month_label: best_month.as_ref().map(|(l, _)| l.clone()),
            best_month_completed: best_month.map(|(_, v)| v).unwrap_or(0),
            best_streak_days: best_streak,
            active_days,
            top_lists,
        })
    } else {
        None
    };

    Ok(StatisticsBundleDto {
        period: norm_period.to_string(),
        from_date: from_date.format("%Y-%m-%d").to_string(),
        to_date: to_date.format("%Y-%m-%d").to_string(),
        generated_at: now_utc.to_rfc3339(),
        overview: StatsOverviewDto {
            total_items_all_time,
            total_completed_all_time,
            lists_count,
            days_active,
            achievement_score,
            period_completed: cur_completed,
            prev_period_completed: prev_completed,
            period_completion_rate_pct: completion_rate_pct,
            prev_period_completion_rate_pct: prev_completion_rate_pct,
            period_pomo_count: cur_pomo_count,
            prev_period_pomo_count: prev_pomo_count,
            period_focus_minutes: cur_focus_min,
            prev_period_focus_minutes: prev_focus_sec / 60,
            today_completed,
            yesterday_completed,
            today_pomo,
            yesterday_pomo: yest_pomo_count,
            today_focus_minutes,
            yesterday_focus_minutes: yest_focus_sec / 60,
            total_pomo_all_time: effective_total_pomo_all_time,
            total_focus_minutes_all_time: effective_total_focus_minutes_all_time,
            trends,
        },
        tasks: StatsTaskSectionDto {
            completed: cur_completed,
            completed_delta: cur_completed - prev_completed,
            completion_rate_pct,
            rate_delta_pct: ((completion_rate_pct - prev_completion_rate_pct) * 10.0).round() / 10.0,
            open_total,
            cancelled: cur_cancelled,
            on_time,
            overdue_completed,
            undated_completed,
            current_overdue_open,
            median_lead_hours,
            by_list,
            by_tag,
            by_priority,
            by_weekday,
            longest_overdue,
        },
        focus: StatsFocusSectionDto {
            daily_goal_pomo: focus_cfg.daily_goal,
            today_pomo,
            today_minutes: today_focus_minutes,
            period_pomo: cur_pomo_count,
            period_minutes: cur_focus_min,
            avg_daily_minutes: cur_focus_min / span_days.max(1),
            has_session_logs: total_logged_focus > 0,
            filtered_anomalies_count,
            filtered_anomalies_minutes,
            by_list: focus_by_list,
            by_task: focus_by_task,
            by_tag: focus_by_tag,
            hourly_profile,
            yearly_heatmap,
            recent_logs,
        },
        habits: StatsHabitSectionDto {
            active_count: active_habits_count,
            period_total_checkins,
            overall_rate_pct: overall_habit_rate,
            habits: habit_rows,
        },
        day_detail,
        week_detail,
        month_detail,
        year_detail,
    })
}

fn fmt_hm(mins: i64) -> String {
    let h = mins / 60;
    let m = mins % 60;
    format!("{h}ч {m}м")
}

/// Renders a portable, Obsidian-friendly Markdown analytics report from `StatisticsBundleDto`.
pub fn render_statistics_markdown(b: &StatisticsBundleDto) -> String {
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str("type: ticklite-statistics\n");
    out.push_str(&format!("period: \"{}\"\n", b.period));
    out.push_str(&format!("from: \"{}\"\n", b.from_date));
    out.push_str(&format!("to: \"{}\"\n", b.to_date));
    out.push_str(&format!("generated_at: \"{}\"\n", b.generated_at));
    out.push_str(&format!("achievement_score: {}\n", b.overview.achievement_score));
    out.push_str("---\n\n");

    out.push_str(&format!(
        "# Отчёт продуктивности TickLite ({} — {})\n\n",
        b.from_date, b.to_date
    ));

    out.push_str("## 1. Ключевые показатели (Обзор)\n\n");
    out.push_str("| Метрика | Значение | Сравнение / Всего |\n| --- | ---: | ---: |\n");
    out.push_str(&format!(
        "| Выполнено задач за период | {} | {:+} к пред. периоду |\n",
        b.tasks.completed, b.tasks.completed_delta
    ));
    out.push_str(&format!(
        "| Процент завершения | {:.1}% | {:+.1}% |\n",
        b.tasks.completion_rate_pct, b.tasks.rate_delta_pct
    ));
    out.push_str(&format!(
        "| Помо за период | {} | {} |\n",
        b.focus.period_pomo,
        fmt_hm(b.focus.period_minutes)
    ));
    out.push_str(&format!(
        "| Среднее фокуса в день | {} | Цель дня: {} помо |\n",
        fmt_hm(b.focus.avg_daily_minutes),
        b.focus.daily_goal_pomo
    ));
    out.push_str(&format!(
        "| Завершено всего (всё время) | {} | {} записей / {} дн |\n",
        b.overview.total_completed_all_time, b.overview.total_items_all_time, b.overview.days_active
    ));
    out.push_str(&format!(
        "| Фокус всего (всё время) | {} помо | {} |\n",
        b.overview.total_pomo_all_time,
        fmt_hm(b.overview.total_focus_minutes_all_time)
    ));
    out.push_str(&format!(
        "| Индекс достижений | {} | Активных привычек: {} ({:.1}%) |\n\n",
        b.overview.achievement_score, b.habits.active_count, b.habits.overall_rate_pct
    ));

    out.push_str("## 2. Скорость и дисциплина выполнения задач\n\n");
    out.push_str(&format!(
        "- **Вовремя:** {}\n- **С просрочкой:** {}\n- **Без даты:** {}\n- **Отменено:** {}\n- **Медианное время закрытия (Lead Time):** {:.1} ч\n- **Текущих просроченных открытых:** {}\n\n",
        b.tasks.on_time,
        b.tasks.overdue_completed,
        b.tasks.undated_completed,
        b.tasks.cancelled,
        b.tasks.median_lead_hours,
        b.tasks.current_overdue_open
    ));

    if !b.tasks.by_list.is_empty() {
        out.push_str("### Выполнено по спискам\n\n| Список | Задач | Доля |\n| --- | ---: | ---: |\n");
        for row in &b.tasks.by_list {
            out.push_str(&format!("| {} | {} | {:.1}% |\n", row.label, row.value, row.share_pct));
        }
        out.push('\n');
    }

    if !b.tasks.by_tag.is_empty() {
        out.push_str("### Выполнено по меткам\n\n| Метка | Задач | Доля |\n| --- | ---: | ---: |\n");
        for row in &b.tasks.by_tag {
            out.push_str(&format!("| {} | {} | {:.1}% |\n", row.label, row.value, row.share_pct));
        }
        out.push('\n');
    }

    if !b.focus.by_list.is_empty() {
        out.push_str("## 3. Фокус по спискам\n\n| Список | Минут | Доля |\n| --- | ---: | ---: |\n");
        for row in &b.focus.by_list {
            out.push_str(&format!("| {} | {}m | {:.1}% |\n", row.label, row.value, row.share_pct));
        }
        out.push('\n');
    }

    let mut top_hours = b.focus.hourly_profile.clone();
    top_hours.sort_by(|a, c| (c.focus_minutes * 10 + c.tasks_completed).cmp(&(a.focus_minutes * 10 + a.tasks_completed)));
    let active_peaks: Vec<_> = top_hours.into_iter().filter(|h| h.focus_minutes > 0 || h.tasks_completed > 0).take(5).collect();
    if !active_peaks.is_empty() {
        out.push_str("### Пиковые часы продуктивности\n\n| Час | Фокус | Завершено задач |\n| :---: | ---: | ---: |\n");
        for h in active_peaks {
            out.push_str(&format!("| {}:00 | {}m | {} |\n", h.label, h.focus_minutes, h.tasks_completed));
        }
        out.push('\n');
    }

    if !b.habits.habits.is_empty() {
        out.push_str("## 4. Привычки за период\n\n| Привычка | Чекины | Серия | Лучшая серия | Выполнение |\n| --- | ---: | ---: | ---: | ---: |\n");
        for h in &b.habits.habits {
            out.push_str(&format!(
                "| {} {} | {} | {} дн | {} дн | {:.1}% |\n",
                h.icon.as_deref().unwrap_or("✨"),
                h.name,
                h.period_checkins,
                h.current_streak,
                h.best_streak,
                h.completion_rate_pct
            ));
        }
        out.push('\n');
    }

    if !b.tasks.longest_overdue.is_empty() {
        out.push_str("## 5. Требуют внимания (долго просроченные открытые задачи)\n\n");
        for od in &b.tasks.longest_overdue {
            out.push_str(&format!(
                "- [ ] **{}** ({}) — просрочено {} дн\n",
                od.title,
                od.list_name.as_deref().unwrap_or("Список"),
                od.days_overdue
            ));
        }
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::UpsertItemInput;

    #[test]
    fn statistics_bundle_and_markdown_work() {
        let mut db = Database::open_in_memory("stats-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let it = db
            .upsert_item(UpsertItemInput {
                uid: Some("s1".into()),
                kind: Some("task".into()),
                title: "Подготовить отчёт".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: None,
                tags: vec!["работа".into()],
                start_at: None,
                due_at: Some((Utc::now() + Duration::hours(2)).to_rfc3339()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.toggle_complete(&it.uid).unwrap();
        db.record_focus_session(Some(&it.uid), 1500, "pomo").unwrap();

        let bundle = compute_statistics_bundle(&db, "month", None, None, Some("Europe/Moscow"), true).unwrap();
        assert_eq!(bundle.tasks.completed, 1);
        assert_eq!(bundle.tasks.on_time, 1);
        assert_eq!(bundle.focus.period_pomo, 1);
        assert_eq!(bundle.focus.period_minutes, 25);
        assert_eq!(bundle.focus.yearly_heatmap.len(), 365);
        assert_eq!(bundle.focus.hourly_profile.len(), 24);
        assert!(bundle.focus.has_session_logs);

        let md = render_statistics_markdown(&bundle);
        assert!(md.contains("type: ticklite-statistics"));
        assert!(md.contains("Отчёт продуктивности TickLite"));
        assert!(md.contains("100.0%") || md.contains("50.0%"));
    }

    #[test]
    fn statistics_earliest_date_includes_focus_logs_and_filters_anomalies() {
        let mut db = Database::open_in_memory("stats-anomaly-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let it = db
            .upsert_item(UpsertItemInput {
                uid: Some("t-early".into()),
                kind: Some("task".into()),
                title: "Недавняя задача".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.add_manual_focus_record(
            Some(&it.uid),
            "2020-01-05T10:00:00+00:00",
            "2020-01-05T10:25:00+00:00",
            "pomo",
        )
        .unwrap();
        db.add_manual_focus_record(
            Some(&it.uid),
            "2024-06-01T00:00:00+00:00",
            "2024-06-06T00:00:00+00:00",
            "stopwatch",
        )
        .unwrap();

        let filtered = compute_statistics_bundle(&db, "all", None, None, Some("Europe/Moscow"), true).unwrap();
        assert_eq!(filtered.from_date, "2020-01-05");
        assert_eq!(filtered.focus.period_pomo, 1);
        assert_eq!(filtered.focus.period_minutes, 25);
        assert_eq!(filtered.focus.filtered_anomalies_count, 1);
        assert_eq!(filtered.focus.filtered_anomalies_minutes, 5 * 24 * 60);

        let raw = compute_statistics_bundle(&db, "all", None, None, Some("Europe/Moscow"), false).unwrap();
        assert_eq!(raw.focus.period_pomo, 2);
        assert_eq!(raw.focus.period_minutes, 25 + 5 * 24 * 60);
        assert_eq!(raw.focus.filtered_anomalies_count, 1);
    }

    #[test]
    fn test_statistics_day_detail_for_selected_day() {
        let mut db = Database::open_in_memory("stats-day-detail-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let tz = parse_tz(Some("Europe/Moscow"));
        let target_day = Utc::now().with_timezone(&tz).date_naive() - Duration::days(2);
        let day_str = target_day.format("%Y-%m-%d").to_string();
        let midday_utc = from_civil_in_tz(target_day, NaiveTime::from_hms_opt(12, 0, 0).unwrap(), tz);
        let end_utc = from_civil_in_tz(target_day, NaiveTime::from_hms_opt(12, 25, 0).unwrap(), tz);

        let it = db
            .upsert_item(UpsertItemInput {
                uid: Some("dd-open".into()),
                kind: Some("task".into()),
                title: "Planned task".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(midday_utc.to_rfc3339()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let done_it = db
            .upsert_item(UpsertItemInput {
                uid: Some("dd-done".into()),
                kind: Some("task".into()),
                title: "Completed task".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("medium".into()),
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(midday_utc.to_rfc3339()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.conn
            .execute(
                "UPDATE items SET status = 'completed', completed_at = ?2, updated_at = ?2 WHERE uid = ?1",
                rusqlite::params![&done_it.uid, end_utc.to_rfc3339()],
            )
            .unwrap();
        db.add_manual_focus_record(
            Some(&it.uid),
            &midday_utc.to_rfc3339(),
            &end_utc.to_rfc3339(),
            "pomo",
        )
        .unwrap();

        let bundle = compute_statistics_bundle(
            &db,
            "custom",
            Some(&day_str),
            Some(&day_str),
            Some("Europe/Moscow"),
            true,
        )
        .unwrap();
        let dd = bundle.day_detail.expect("day_detail must be populated for single day");
        assert_eq!(dd.date, day_str);
        assert_eq!(dd.completed_count, 1);
        assert_eq!(dd.planned_open_count, 1);
        assert_eq!(dd.pomo_count, 1);
        assert_eq!(dd.focus_minutes, 25);
        assert_eq!(dd.hourly.len(), 24);
        assert_eq!(dd.hourly[12].focus_minutes, 25);
        assert_eq!(dd.hourly[12].tasks_completed, 1);
        assert_eq!(dd.peak_hour, Some(12));
        assert_eq!(dd.focus_sessions.len(), 1);
        assert_eq!(dd.completed_tasks.len(), 1);
        assert_eq!(dd.planned_tasks.len(), 1);
        assert_eq!(dd.last_7_days.len(), 7);
    }
}
