use anyhow::Result;
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

use crate::db::{parse_rfc3339_ms, Database};
use crate::models::{
    JediAgeProfileDto, JediCompletedTodayItemDto, JediInboxDaysDto, JediLibraryDto, JediMetricsDto,
    JediMigrationApplyResultDto, JediMigrationHintDto, JediNetDelta7dDto, JediPracticeItemDto,
    JediPruneCandidateDto, JediTimerSnapshotDto, JediTodayAnchorDto, JediTodayAnchorTaskDto,
    PendingPomodoroSummaryDto,
};
use crate::recurrence::{from_civil_in_tz, parse_tz};

pub const JEDI_LIBRARY_JSON: &str = include_str!("data/jedi_library.json");
pub const PROMPT_CORE_JEDI: &str = include_str!("prompts/jedi/core_jedi.md");
pub const PROMPT_SKILL_MONKEY_RADISH: &str = include_str!("prompts/jedi/skill_monkey_radish.md");
pub const PROMPT_SKILL_INBOX_DIGESTER: &str = include_str!("prompts/jedi/skill_inbox_digester.md");
pub const PROMPT_SKILL_KANO_PRUNING: &str = include_str!("prompts/jedi/skill_kano_pruning.md");
pub const PROMPT_SKILL_THINKING_NOTE: &str = include_str!("prompts/jedi/skill_thinking_note.md");

pub const TRAP_VERBS_RU: &[&str] = &[
    "подумать",
    "обдумать",
    "разобраться",
    "изучить",
    "исследовать",
    "решить",
    "выбрать",
    "узнать",
    "встретиться",
    "найти время",
    "дождаться",
    "прочитать книгу",
    "сделать проект",
    "доработать",
    "улучшить",
    "оптимизировать",
    "поработать над",
];

pub const TRAP_VERBS_EN: &[&str] = &[
    "think about",
    "figure out",
    "research",
    "study",
    "decide",
    "explore",
    "find time",
    "wait for",
    "work on",
    "improve",
];

const STOPWORDS: &[&str] = &[
    "и", "в", "на", "с", "по", "к", "у", "о", "от", "до", "за", "для", "что", "это", "как",
    "про", "при", "без", "под", "над", "the", "and", "for", "with", "from", "into",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskBucket {
    Excluded,
    InboxRaw,
    HiddenContainer,
    VacationHidden,
    DeferredFairy,
    ProjectRoot,
    Tails,
    MustToday,
    CanWeek,
    Later,
}

#[derive(Debug, Clone)]
pub struct JediBucketItemInput<'a> {
    pub kind: &'a str,
    pub status: &'a str,
    pub jedi_box: Option<&'a str>,
    pub is_project: bool,
    pub defer_until_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
}

#[derive(Debug, Clone)]
pub struct JediBucketListInput<'a> {
    pub uid: &'a str,
    pub kind: &'a str,
    pub smart_list_visibility: &'a str,
    pub is_work_scope: bool,
}

/// Pure bucket resolver (zero DB mutations).
/// Strictly honors Amendment #5 invariants:
/// - Notes, inactive items, and raw Inbox items are excluded BEFORE the cascade so Inbox never leaks into Later.
/// - `smart_list_visibility == "hide"` hides Incubator / People agenda containers.
/// - `vacation_mode && list.is_work_scope` hides work tasks without modifying DB.
/// - `has_active_subtasks` counts ONLY child rows in `items` (`parent_uid`), never `checklist_items`.
pub fn resolve_bucket(
    item: &JediBucketItemInput<'_>,
    list: &JediBucketListInput<'_>,
    has_active_subtasks: bool,
    today: NaiveDate,
    vacation_mode: bool,
) -> TaskBucket {
    if item.kind == "note" || list.kind == "note" || item.status != "open" {
        return TaskBucket::Excluded;
    }
    let is_inbox = list.uid == "inbox" || list.uid.starts_with("inbox");
    if is_inbox && item.jedi_box.is_none() && item.due_date.is_none() {
        return TaskBucket::InboxRaw;
    }
    if list.smart_list_visibility == "hide" {
        return TaskBucket::HiddenContainer;
    }
    if vacation_mode && list.is_work_scope {
        return TaskBucket::VacationHidden;
    }
    if let Some(defer) = item.defer_until_date {
        if defer > today {
            return TaskBucket::DeferredFairy;
        }
    }
    if item.is_project || has_active_subtasks {
        return TaskBucket::ProjectRoot;
    }
    if let Some(defer) = item.defer_until_date {
        if defer <= today && matches!(item.jedi_box, None | Some("later")) {
            return TaskBucket::CanWeek;
        }
    }
    match item.jedi_box {
        Some("must_today") => TaskBucket::MustToday,
        Some("can_week") => TaskBucket::CanWeek,
        Some("later") => TaskBucket::Later,
        _ => match item.due_date {
            Some(d) if d < today => TaskBucket::Tails,
            Some(d) if d == today => TaskBucket::MustToday,
            Some(d) if d <= today + Duration::days(7) => TaskBucket::CanWeek,
            _ => TaskBucket::Later,
        },
    }
}

pub fn is_banner_blind(
    bucket: TaskBucket,
    last_rephrased_at_ms: Option<i64>,
    now_ms: i64,
) -> bool {
    if !matches!(bucket, TaskBucket::MustToday | TaskBucket::Tails) {
        return false;
    }
    match last_rephrased_at_ms {
        Some(ts) => now_ms.saturating_sub(ts) >= 24 * 3600 * 1000,
        None => true,
    }
}

pub const PENDING_SUMMARY_TTL_MS: i64 = 30 * 60 * 1000;

/// Pure Rust auxiliary timer state machine for Jedi timers (`review_5m`, `review_15m`,
/// `crowbar_90s`, `brake_15m`, `silence_2m`, `silence_4m`). Runs inside the background loop
/// so timers survive unloaded/suspended WebView2 (~40 MB RAM tray mode).
#[derive(Debug, Default)]
pub struct JediAuxTimerState {
    pub kind: String,
    pub item_uid: Option<String>,
    pub item_title: Option<String>,
    pub running: bool,
    pub remaining_secs: u32,
    pub total_secs: u32,
    pub started_at_ms: i64,
}

impl JediAuxTimerState {
    pub fn default_duration_for(kind: &str) -> u32 {
        match kind {
            "review_5m" => 300,
            "review_15m" => 900,
            "crowbar_90s" => 90,
            "brake_15m" => 900,
            "silence_2m" => 120,
            "silence_4m" => 240,
            _ => 300,
        }
    }

    pub fn start(
        &mut self,
        kind: &str,
        item_uid: Option<String>,
        item_title: Option<String>,
        duration_secs: Option<u32>,
        now_ms: i64,
    ) -> JediTimerSnapshotDto {
        let total = duration_secs
            .filter(|&d| d > 0 && d <= 7200)
            .unwrap_or_else(|| Self::default_duration_for(kind));
        self.kind = kind.to_string();
        self.item_uid = item_uid;
        self.item_title = item_title;
        self.running = true;
        self.remaining_secs = total;
        self.total_secs = total;
        self.started_at_ms = now_ms;
        self.snapshot().expect("started timer always returns snapshot")
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.kind.clear();
        self.item_uid = None;
        self.item_title = None;
        self.remaining_secs = 0;
        self.total_secs = 0;
        self.started_at_ms = 0;
    }

    pub fn tick_one_sec(&mut self, now_ms: i64) -> Option<PendingPomodoroSummaryDto> {
        if !self.running {
            return None;
        }
        if self.remaining_secs > 1 {
            self.remaining_secs -= 1;
            return None;
        }
        let summary = PendingPomodoroSummaryDto {
            id: format!("{}:{now_ms}", self.kind),
            kind: self.kind.clone(),
            item_uid: self.item_uid.clone(),
            item_title: self.item_title.clone(),
            duration_secs: self.total_secs,
            completed_at_ms: now_ms,
        };
        self.stop();
        Some(summary)
    }

    pub fn snapshot(&self) -> Option<JediTimerSnapshotDto> {
        if !self.running && self.kind.is_empty() {
            return None;
        }
        Some(JediTimerSnapshotDto {
            kind: self.kind.clone(),
            item_uid: self.item_uid.clone(),
            item_title: self.item_title.clone(),
            running: self.running,
            remaining_secs: self.remaining_secs,
            total_secs: self.total_secs,
            started_at_ms: self.started_at_ms,
        })
    }
}

pub fn is_pending_summary_valid(s: &PendingPomodoroSummaryDto, now_ms: i64) -> bool {
    now_ms.saturating_sub(s.completed_at_ms) <= PENDING_SUMMARY_TTL_MS
}

pub fn is_habit_day_recorded(jedi_kind: &str, value: f64, goal: f64) -> bool {
    if matches!(jedi_kind, "vaccine" | "indicator") {
        value > 0.0
    } else {
        value >= goal && value > 0.0
    }
}

pub fn is_classic_habit_kind(jedi_kind: &str) -> bool {
    !matches!(jedi_kind, "vaccine" | "indicator")
}

pub fn resolve_today_date(tz_name: Option<&str>) -> NaiveDate {
    match tz_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => Utc::now().with_timezone(&parse_tz(Some(t))).date_naive(),
        None => Local::now().date_naive(),
    }
}

pub fn ms_to_local_date(ms: i64, tz: chrono_tz::Tz) -> Option<NaiveDate> {
    Utc.timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.with_timezone(&tz).date_naive())
}

pub fn ms_to_date_in_tz(ms: i64, tz_name: Option<&str>) -> Option<NaiveDate> {
    let dt = Utc.timestamp_millis_opt(ms).single()?;
    match tz_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => Some(dt.with_timezone(&parse_tz(Some(t))).date_naive()),
        None => Some(dt.with_timezone(&Local).date_naive()),
    }
}

pub fn rfc3339_to_local_date(s: &str, tz: chrono_tz::Tz) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(s.trim())
        .ok()
        .map(|dt| dt.with_timezone(&tz).date_naive())
}

pub fn rfc3339_to_date_in_tz(s: &str, tz_name: Option<&str>) -> Option<NaiveDate> {
    let dt = DateTime::parse_from_rfc3339(s.trim()).ok()?;
    match tz_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => Some(dt.with_timezone(&parse_tz(Some(t))).date_naive()),
        None => Some(dt.with_timezone(&Local).date_naive()),
    }
}

/// Converts a civil date/time in OS local timezone to UTC.
/// Handles DST spring-forward gaps by stepping forward in 15-minute increments (up to 3h)
/// instead of silently treating local wall time as UTC.
pub fn local_civil_to_utc(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let naive = date.and_time(time);
    if let Some(dt) = Local.from_local_datetime(&naive).earliest() {
        return dt.with_timezone(&Utc);
    }
    for step_min in (15..=180).step_by(15) {
        let shifted = naive + Duration::minutes(step_min);
        if let Some(dt) = Local.from_local_datetime(&shifted).earliest() {
            return dt.with_timezone(&Utc);
        }
    }
    eprintln!(
        "[jedi] warn: local_civil_to_utc DST gap fallback to UTC for {}",
        naive
    );
    DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc)
}

pub fn civil_to_utc_rfc3339(date: NaiveDate, time: NaiveTime, tz_name: Option<&str>) -> String {
    let dt_utc = match tz_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => from_civil_in_tz(date, time, parse_tz(Some(t))),
        None => local_civil_to_utc(date, time),
    };
    dt_utc.to_rfc3339()
}

pub fn detect_trap_verb(title: &str) -> Option<&'static str> {
    let lc = title.trim().to_lowercase();
    if lc.is_empty() {
        return None;
    }
    for v in TRAP_VERBS_RU.iter().chain(TRAP_VERBS_EN.iter()) {
        if lc.starts_with(v) {
            return Some(*v);
        }
        let needle = format!(" {v} ");
        if lc.contains(&needle) {
            return Some(*v);
        }
    }
    None
}

fn tokenize_radish_words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            let len = w.chars().count();
            len > 3 && !STOPWORDS.contains(w)
        })
        .map(str::to_string)
        .collect()
}

pub fn check_radish_overlap(old_title: &str, new_title: &str) -> Vec<String> {
    let old_words = tokenize_radish_words(old_title);
    let new_words = tokenize_radish_words(new_title);
    let mut overlaps = Vec::new();
    let mut seen = HashSet::new();
    for nw in &new_words {
        let n_chars: Vec<char> = nw.chars().collect();
        for ow in &old_words {
            let o_chars: Vec<char> = ow.chars().collect();
            let pref = n_chars.len().min(o_chars.len()).min(5);
            if pref >= 4 && n_chars[..pref] == o_chars[..pref] && seen.insert(nw.clone()) {
                overlaps.push(nw.clone());
                break;
            }
        }
    }
    overlaps
}

pub fn kano_emoji(is_green: bool, priority: &str) -> &'static str {
    if is_green {
        return "🟢";
    }
    if priority == "high" {
        "🔴"
    } else {
        "⚪"
    }
}

pub fn select_jedi_skill(scope: &str, user_prompt: &str) -> (&'static str, &'static str) {
    let p_lc = user_prompt.to_lowercase();
    if scope == "inbox"
        || p_lc.contains("инбокс")
        || p_lc.contains("входящ")
        || p_lc.contains("1 → n")
        || p_lc.contains("1->n")
        || p_lc.contains("process")
        || p_lc.contains("inbox")
        || p_lc.contains("разобрать")
        || p_lc.contains("разобра")
    {
        return ("inbox_digester", PROMPT_SKILL_INBOX_DIGESTER);
    }
    if scope == "statistics"
        || p_lc.contains("проред")
        || p_lc.contains("прореж")
        || p_lc.contains("-10%")
        || p_lc.contains("зеле")
        || p_lc.contains("зелё")
        || p_lc.contains("кано")
        || p_lc.contains("чтобычтотор")
        || p_lc.contains("баланс")
        || p_lc.contains("медиан")
        || p_lc.contains("к цели")
        || p_lc.contains("хотелк")
        || p_lc.contains("goal-moving")
        || p_lc.contains("wishlist")
        || p_lc.contains("prune")
        || p_lc.contains("stale")
        || p_lc.contains("cancel_task")
        || p_lc.contains("хвост")
        || p_lc.contains("приток")
        || p_lc.contains("отток")
        || p_lc.contains("разгруз")
    {
        return ("kano_pruning", PROMPT_SKILL_KANO_PRUNING);
    }
    if scope == "notes"
        || p_lc.contains("улитк")
        || p_lc.contains("душн")
        || p_lc.contains("ach")
        || p_lc.contains("челпанов")
        || p_lc.contains("цру")
        || p_lc.contains("сопротивлен")
        || p_lc.contains("плюс")
        || p_lc.contains("риск")
        || p_lc.contains("решени")
        || p_lc.contains("логик")
        || p_lc.contains("не хочется")
        || p_lc.contains("допущ")
        || p_lc.contains("resistance")
        || p_lc.contains("pros")
        || p_lc.contains("decision")
        || p_lc.contains("logic")
        || p_lc.contains("hesitation")
    {
        return ("thinking_note", PROMPT_SKILL_THINKING_NOTE);
    }
    if p_lc.contains("инкубатор") || p_lc.contains("incubator") {
        return ("inbox_digester", PROMPT_SKILL_INBOX_DIGESTER);
    }
    ("monkey_radish", PROMPT_SKILL_MONKEY_RADISH)
}

#[derive(Deserialize)]
struct RawLibraryFile {
    practices: Vec<RawPracticeEntry>,
    daily_thoughts_ru: Vec<String>,
    daily_thoughts_en: Vec<String>,
}

#[derive(Deserialize)]
struct RawPracticeEntry {
    id: String,
    level: u8,
    kind: String,
    input_mode: String,
    title_ru: String,
    why_ru: String,
    title_en: String,
    why_en: String,
}

pub fn get_jedi_library(lang: &str) -> JediLibraryDto {
    let is_en = lang.trim().to_ascii_lowercase().starts_with("en");
    let raw: RawLibraryFile =
        serde_json::from_str(JEDI_LIBRARY_JSON).expect("embedded jedi_library.json must parse");
    let practices = raw
        .practices
        .into_iter()
        .map(|p| JediPracticeItemDto {
            id: p.id,
            level: p.level,
            kind: p.kind,
            input_mode: p.input_mode,
            title: if is_en { p.title_en } else { p.title_ru },
            why: if is_en { p.why_en } else { p.why_ru },
        })
        .collect();
    let daily_thoughts = if is_en {
        raw.daily_thoughts_en
    } else {
        raw.daily_thoughts_ru
    };
    JediLibraryDto {
        practices,
        daily_thoughts,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct BuiltinJediTemplate {
    pub id: &'static str,
    pub title: &'static str,
    pub content: &'static str,
    pub tags: &'static [&'static str],
    pub checklist: &'static [&'static str],
}

pub fn builtin_jedi_templates(lang: &str) -> Vec<BuiltinJediTemplate> {
    if lang.trim().to_ascii_lowercase().starts_with("en") {
        vec![
            BuiltinJediTemplate {
                id: "jedi_daily_review_5m",
                title: "Daily Review — Full Pipeline (5 min)",
                content: "> Timer: 5 minutes. Goal — close the day calmly and remove morning rush.",
                tags: &["jedi_review"],
                checklist: &[
                    "Review Focus Today leftovers: simplify into a first step, move to This Week, or drop ('Won't Do')",
                    "Check Calendar for tomorrow (hard meetings only: any prep needed?)",
                    "Pick 1–3 tasks for Focus Today tomorrow (checked against 30d pace)",
                    "Choose 1 🟢 Toward Goal task for the first 15–30 min in the morning (before mail and chats)",
                    "Look at Done Today ('Well done!') and write 1 line of thanks to yesterday's self",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_weekly_review_15m",
                title: "Weekly Review — Tidy Up Lists (15 min)",
                content: "> Timer: 15 minutes. Success means slightly cleaner than before. Stop when the timer rings and schedule leftover items for the week.",
                tags: &["jedi_review"],
                checklist: &[
                    "Inbox (3–5 min): process oldest items first so nothing stalls",
                    "Memory sweep: skim 3–5 rows from the Memory Checklist",
                    "Projects: confirm every active project has ≥1 clear step this week (aim for 3–5 active projects)",
                    "Calendar 2 weeks ahead: spot meetings, deadlines, and birthdays early",
                    "Later (1–3 old items): if doing it tomorrow is pointless or too early, defer until a date; otherwise simplify, move to Incubator, or drop ('Won't Do')",
                    "Cross-check with #wishlist: are there 🟢 Toward Goal tasks planned this week?",
                    "Open Completed (last 7 days) and say 'Well done!'",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_triggers_map",
                title: "Memory Checklist (quick offload map)",
                content: "> Skim the list. Drop anything that surfaces straight into Inbox.\n\n### Work & Projects\n- Started but stalled projects\n- Promises to colleagues, clients, or manager\n- Waiting-for items to nudge (ball in someone else's court)\n- Emails and chats waiting for a reply\n- Reports, decks, approvals, edits\n- Upcoming meetings in the next 2 weeks\n\n### Personal, Family, People\n- Promises to loved ones and friends\n- Upcoming birthdays, holidays, gifts\n- People you wanted to call or meet\n- Learning, hobbies, trips, weekends\n\n### Health & Home\n- Doctors, labs, dentist, meds\n- Small repairs at home / car / gear\n- Documents, passport/insurance/tax dates\n- Bills, subscriptions, purchases\n\n### Digital World\n- Open browser tabs you hesitate to close\n- Files on Desktop and Downloads\n- Backups, passwords, updates\n- Paper notes and phone screenshots",
                tags: &["jedi_triggers"],
                checklist: &[],
            },
            BuiltinJediTemplate {
                id: "jedi_small_stuff_20m",
                title: "Batch of small stuff (20 min)",
                content: "> Park tiny non-urgent items (<5 min) here so they do not break deep work. Batch them in 15–20 minutes instead of interrupting the day.",
                tags: &["jedi_batch"],
                checklist: &[
                    "Clear 5 old screenshots / bookmarks",
                    "Reply to a couple of small non-urgent messages",
                    "Ask: what in this routine can be simplified or dropped altogether?",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_joy_map",
                title: "Joy Map",
                content: "> Simple things that delight you with zero goal, zero utility, and zero guilt. Send reclaimed energy here first instead of piling on new work!",
                tags: &["карта_радости", "joy_map"],
                checklist: &[
                    "15-minute joys (quiet coffee, walk without phone, favorite track…)",
                    "1–2 hour joys (movie, sauna, sport, book for pleasure…)",
                    "Weekend joys (nature trip, hobby, meeting friends…)",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_wishlist",
                title: "Wishlist",
                content: "> Sincere wishes without invented SMART digits or forced 'shoulds'. Used to pick and protect 🟢 Toward Goal tasks.",
                tags: &["хотелки", "wishlist"],
                checklist: &[
                    "Wish 1 — (for what?)",
                    "Wish 2 — (for what?)",
                ],
            },
        ]
    } else {
        vec![
            BuiltinJediTemplate {
                id: "jedi_daily_review_5m",
                title: "Ежедневный обзор (5 мин)",
                content: "> Таймер: 5 минут. Цель — закрыть день спокойно и убрать утреннюю суету.",
                tags: &["jedi_review"],
                checklist: &[
                    "Разобрать остатки «Главных на сегодня»: упростить первый шаг, перенести на эту неделю или отменить («Не буду выполнять»)",
                    "Заглянуть в Календарь на завтра (только встречи со временем: нужна ли подготовка?)",
                    "Выбрать 1–3 задачи в «Главные на сегодня» на завтра (сверяясь со своим темпом)",
                    "Выбрать 1 задачу «🟢 К цели» на первые 15–30 минут утра (до почты и чатов)",
                    "Посмотреть «Выполнено сегодня» («Я молодец!») и записать 1 строку «Спасибо вчерашнему себе»",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_weekly_review_15m",
                title: "Обзор недели — порядок в списках (15 мин)",
                content: "> Таймер: 15 минут. Успех — если стало чуть чище, чем было. По звонку таймера останавливаемся, а оставшееся отправляем задачей на неделю.",
                tags: &["jedi_review"],
                checklist: &[
                    "Входящие (3–5 мин): разобрать самые старые элементы, чтобы ничего не залёживалось",
                    "Разгрузка памяти: пробежать глазами 3–5 строк из «Напоминалки для памяти»",
                    "Проекты: проверить, у каждого ли активного проекта есть ≥1 понятный шаг на этой неделе (комфортный ориентир — 3–5 проектов)",
                    "Календарь на 2 недели вперёд: заметить встречи, дедлайны и дни рождения заранее",
                    "«Позже» (1–3 старые задачи): если делать завтра рано или вредно — отложить до даты; если нет — упростить шаг, убрать в Инкубатор или отменить («Не буду выполнять»)",
                    "Сверить список с #хотелки: есть ли задачи «🟢 К цели» на эту неделю?",
                    "Открыть «Выполнено за 7 дней» и сказать себе «Я молодец!»",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_triggers_map",
                title: "Напоминалка для памяти (карта разгрузки)",
                content: "> Пробеги глазами по списку. Всё, что всплыло и «царапает» голову, сразу скидывай во Входящие.\n\n### Работа и проекты\n- Начатые, но зависшие проекты\n- Обещания коллегам, клиентам, руководителю\n- Кому нужно напомнить о себе (мяч на чужой стороне — «Список долгов»)\n- Письма и чаты, на которые отложил ответ\n- Отчёты, презентации, согласования, правки\n- Предстоящие встречи на 2 недели вперёд\n\n### Личное, семья, люди\n- Обещания близким и друзьям\n- Предстоящие дни рождения, праздники и подарки\n- С кем давно хотел созвониться или увидеться\n- Учёба, хобби, поездки и выходные\n\n### Здоровье и быт\n- Врачи, анализы, стоматолог, лекарства\n- Мелкий ремонт дома / машины / техники\n- Документы, сроки паспортов, страховки, налоги\n- Счета, подписки, долги, нужные покупки\n\n### Цифровой мир\n- Открытые вкладки браузера, которые жалко закрыть\n- Файлы на рабочем столе и в Загрузках\n- Резервные копии, пароли, обновления\n- Заметки на бумажках и скриншоты на телефоне",
                tags: &["jedi_triggers"],
                checklist: &[],
            },
            BuiltinJediTemplate {
                id: "jedi_small_stuff_20m",
                title: "Список мелких дел (20 мин)",
                content: "> Сюда складываются мелкие несрочные дела (<5 мин), чтобы они не перебивали глубокую работу. Закрываются пакетом за 15–20 минут, а не посреди дня.",
                tags: &["jedi_batch"],
                checklist: &[
                    "Разобрать 5 старых скриншотов / закладок",
                    "Ответить на пару мелких несрочных сообщений",
                    "(Спроси себя: что в этой рутине можно упростить или вообще перестать делать?)",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_joy_map",
                title: "Карта радости",
                content: "> Список простых вещей, которые радуют меня просто так — без цели, без пользы и без чувства вины. Сюда направляем первые высвободившиеся силы вместо новой работы!",
                tags: &["карта_радости"],
                checklist: &[
                    "15-минутные радости (кофе в тишине, прогулка без телефона, любимый трек…)",
                    "Радости на 1–2 часа (кино, баня, спорт, книга для души…)",
                    "Радости на выходной (вылазка на природу, хобби, встреча с друзьями…)",
                ],
            },
            BuiltinJediTemplate {
                id: "jedi_wishlist",
                title: "Список целей и желаний",
                content: "> Искренние желания, без выдуманных цифр SMART и навязанных «надо». Используется, чтобы отмечать задачи «🟢 К цели».",
                tags: &["хотелки"],
                checklist: &[
                    "Желание 1 — (для чего это важно?)",
                    "Желание 2 — (для чего это важно?)",
                ],
            },
        ]
    }
}

pub fn install_jedi_templates(db: &mut Database, lang: &str) -> Result<usize> {
    let existing = db.list_task_templates()?;
    let existing_ids: HashSet<String> = existing.into_iter().map(|t| t.id).collect();
    let mut installed = 0usize;
    for tpl in builtin_jedi_templates(lang) {
        if existing_ids.contains(tpl.id) {
            continue;
        }
        let tags: Vec<String> = tpl.tags.iter().map(|s| s.to_string()).collect();
        let checklist: Vec<String> = tpl.checklist.iter().map(|s| s.to_string()).collect();
        db.save_task_template(Some(tpl.id), tpl.title, Some(tpl.content), "none", tags, checklist)?;
        installed += 1;
    }
    Ok(installed)
}

pub fn compute_jedi_metrics(db: &Database, tz_name: Option<&str>) -> Result<JediMetricsDto> {
    let eff_tz = tz_name.map(str::trim).filter(|s| !s.is_empty());
    let now_utc = Utc::now();
    let now_ms = now_utc.timestamp_millis();
    let today = resolve_today_date(eff_tz);
    let vacation_mode = db
        .get_app_prefs()
        .map(|p| p.jedi_vacation_mode)
        .unwrap_or(false);

    // Preload lists metadata
    let mut lists_map: BTreeMap<String, (String, String, bool)> = BTreeMap::new();
    {
        let mut s = db.conn.prepare(
            "SELECT uid, kind, COALESCE(smart_list_visibility, 'all'), COALESCE(is_work_scope, 0) FROM lists",
        )?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3).unwrap_or(0) != 0,
            ))
        })?;
        for r in rows {
            let (uid, kind, vis, ws) = r?;
            lists_map.insert(uid, (kind, vis, ws));
        }
    }

    // Active child subtasks strictly from `items.parent_uid` (`kind != 'note'`, `status == 'open'`)
    let mut parent_has_open_subtask: HashSet<String> = HashSet::new();
    {
        let mut s = db.conn.prepare(
            "SELECT DISTINCT parent_uid FROM items WHERE parent_uid IS NOT NULL AND status = 'open' AND kind != 'note'",
        )?;
        let rows = s.query_map([], |r| r.get::<_, String>(0))?;
        for r in rows {
            parent_has_open_subtask.insert(r?);
        }
    }

    let mut must_today_count = 0i64;
    let mut can_week_count = 0i64;
    let mut tails_count = 0i64;
    let mut later_count = 0i64;
    let mut active_projects_count = 0i64;
    let mut task_days = 0i64;
    let mut d0_3 = 0i64;
    let mut d4_7 = 0i64;
    let mut d8_30 = 0i64;
    let mut d30_plus = 0i64;
    let mut inbox_count = 0i64;
    let mut inbox_linear = 0i64;
    let mut inbox_taguchi = 0i64;
    let mut prune_candidates: Vec<JediPruneCandidateDto> = Vec::new();

    {
        let mut s = db.conn.prepare(
            "SELECT i.uid, i.title, i.kind, i.status, i.list_uid, COALESCE(i.list_name, l.name),
                    i.priority, i.due_at, i.created_at, i.jedi_box,
                    COALESCE(i.is_green, 0), COALESCE(i.is_project, 0), i.defer_until, i.parent_uid
             FROM items i
             LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open'",
        )?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, i32>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
                r.get::<_, i64>(10).unwrap_or(0) != 0,
                r.get::<_, i64>(11).unwrap_or(0) != 0,
                r.get::<_, Option<i64>>(12)?,
                r.get::<_, Option<String>>(13)?,
            ))
        })?;
        for row_res in rows {
            let (
                uid,
                title,
                kind,
                status,
                list_uid,
                list_name,
                prio_i,
                due_at,
                created_at,
                jedi_box,
                is_green,
                is_project,
                defer_until,
                parent_uid,
            ) = row_res?;
            let (list_kind, smart_vis, is_work_scope) = lists_map
                .get(&list_uid)
                .map(|(k, v, w)| (k.as_str(), v.as_str(), *w))
                .unwrap_or(("task", "all", false));
            let due_date = due_at.as_deref().and_then(|s| rfc3339_to_date_in_tz(s, eff_tz));
            let defer_date = defer_until.and_then(|ms| ms_to_date_in_tz(ms, eff_tz));
            let created_date = created_at
                .as_deref()
                .and_then(|s| rfc3339_to_date_in_tz(s, eff_tz))
                .unwrap_or(today);
            let age_days = (today - created_date).num_days().max(0);
            let has_subs = parent_has_open_subtask.contains(&uid);

            let bucket = resolve_bucket(
                &JediBucketItemInput {
                    kind: &kind,
                    status: &status,
                    jedi_box: jedi_box.as_deref(),
                    is_project,
                    defer_until_date: defer_date,
                    due_date,
                },
                &JediBucketListInput {
                    uid: &list_uid,
                    kind: list_kind,
                    smart_list_visibility: smart_vis,
                    is_work_scope,
                },
                has_subs,
                today,
                vacation_mode,
            );

            match bucket {
                TaskBucket::InboxRaw => {
                    inbox_count += 1;
                    inbox_linear += age_days;
                    inbox_taguchi += age_days.saturating_mul(age_days);
                }
                TaskBucket::ProjectRoot => {
                    active_projects_count += 1;
                }
                TaskBucket::MustToday | TaskBucket::CanWeek | TaskBucket::Tails | TaskBucket::Later => {
                    match bucket {
                        TaskBucket::MustToday => {
                            must_today_count += 1;
                            task_days += age_days;
                        }
                        TaskBucket::CanWeek => {
                            can_week_count += 1;
                            task_days += age_days;
                        }
                        TaskBucket::Tails => {
                            tails_count += 1;
                            task_days += age_days;
                        }
                        TaskBucket::Later => {
                            later_count += 1;
                        }
                        _ => {}
                    }
                    if age_days <= 3 {
                        d0_3 += 1;
                    } else if age_days <= 7 {
                        d4_7 += 1;
                    } else if age_days <= 30 {
                        d8_30 += 1;
                    } else {
                        d30_plus += 1;
                    }
                    prune_candidates.push(JediPruneCandidateDto {
                        uid,
                        title,
                        list_name,
                        parent_uid,
                        age_days,
                        is_green,
                        priority: crate::models::int_to_priority(prio_i).to_string(),
                        jedi_box,
                    });
                }
                TaskBucket::Excluded
                | TaskBucket::HiddenContainer
                | TaskBucket::VacationHidden
                | TaskBucket::DeferredFairy => {}
            }
        }
    }

    prune_candidates.sort_by(|a, b| b.age_days.cmp(&a.age_days));
    prune_candidates.truncate(15);

    // 30d median of completed tasks per active day + today counts + 7d net delta (excluding hidden lists)
    let start_30d = today - Duration::days(29);
    let start_7d = today - Duration::days(6);
    let mut comp_by_day_30d: BTreeMap<NaiveDate, i64> = BTreeMap::new();
    let mut completed_today_count = 0i64;
    let mut green_completed_today_count = 0i64;
    let mut completed_today_items: Vec<JediCompletedTodayItemDto> = Vec::new();
    let mut created_7d = 0i64;
    let mut completed_7d = 0i64;
    let mut cancelled_7d = 0i64;

    {
        let mut s = db.conn.prepare(
            "SELECT i.uid, i.title, i.status, i.kind, i.list_uid, i.created_at, i.completed_at, i.updated_at,
                    COALESCE(i.is_green, 0), COALESCE(l.smart_list_visibility, 'all'),
                    COALESCE(l.kind, 'task'), COALESCE(l.is_work_scope, 0)
             FROM items i
             LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status != 'trashed'",
        )?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, i64>(8).unwrap_or(0) != 0,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, i64>(11).unwrap_or(0) != 0,
            ))
        })?;
        for r in rows {
            let (uid, title, status, kind, list_uid, cr_at, comp_at, upd_at, is_green, smart_vis, list_kind, is_work_scope) = r?;
            if kind == "note" || list_kind == "note" || smart_vis == "hide" {
                continue;
            }
            let is_inbox_item = list_uid == "inbox" || list_uid.starts_with("inbox");
            if is_inbox_item {
                // Exclude Inbox items from both inflow/outflow net_delta_7d and median_30d/completed_today_items
                // so capturing & digesting Inbox notes never skews throughput stats.
                continue;
            }
            if let Some(cd) = cr_at.as_deref().and_then(|s| rfc3339_to_date_in_tz(s, eff_tz)) {
                if cd >= start_7d && cd <= today {
                    created_7d += 1;
                }
            }
            if status == "completed" {
                let ts_ref = comp_at.as_deref().or(upd_at.as_deref());
                if let Some(dd) = ts_ref.and_then(|s| rfc3339_to_date_in_tz(s, eff_tz)) {
                    if dd >= start_30d && dd <= today {
                        *comp_by_day_30d.entry(dd).or_default() += 1;
                    }
                    if dd >= start_7d && dd <= today {
                        completed_7d += 1;
                    }
                    if dd == today && !(vacation_mode && is_work_scope) {
                        completed_today_count += 1;
                        if is_green {
                            green_completed_today_count += 1;
                        }
                        completed_today_items.push(JediCompletedTodayItemDto {
                            uid,
                            title,
                            completed_at: ts_ref.map(str::to_string),
                            is_green,
                        });
                    }
                }
            } else if status == "cancelled" {
                if let Some(dd) = upd_at.as_deref().and_then(|s| rfc3339_to_date_in_tz(s, eff_tz)) {
                    if dd >= start_7d && dd <= today {
                        cancelled_7d += 1;
                    }
                }
            }
        }
    }

    completed_today_items.sort_by(|a, b| {
        let b_ms = b.completed_at.as_deref().and_then(parse_rfc3339_ms).unwrap_or(0);
        let a_ms = a.completed_at.as_deref().and_then(parse_rfc3339_ms).unwrap_or(0);
        b_ms.cmp(&a_ms).then_with(|| a.uid.cmp(&b.uid))
    });
    completed_today_items.truncate(20);

    let mut active_counts: Vec<i64> = comp_by_day_30d.into_values().filter(|&c| c > 0).collect();
    active_counts.sort_unstable();
    let active_days_count = active_counts.len();
    let median_30d = if active_counts.is_empty() {
        0.0
    } else if active_counts.len() % 2 == 1 {
        active_counts[active_counts.len() / 2] as f64
    } else {
        let mid = active_counts.len() / 2;
        (active_counts[mid - 1] + active_counts[mid]) as f64 / 2.0
    };

    let last_inbox_zero_day: Option<String> = db
        .conn
        .query_row(
            "SELECT day_key FROM jedi_daily_reflections WHERE inbox_zero_reached = 1 ORDER BY day_key DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok();

    let _ = now_ms;
    Ok(JediMetricsDto {
        median_30d,
        active_days_count,
        task_days,
        must_today_count,
        can_week_count,
        tails_count,
        later_count,
        active_projects_count,
        completed_today_count,
        green_completed_today_count,
        completed_today_items,
        backlog_age_profile: JediAgeProfileDto {
            d0_3,
            d4_7,
            d8_30,
            d30_plus,
        },
        inbox_days: JediInboxDaysDto {
            count: inbox_count,
            linear: inbox_linear,
            taguchi: inbox_taguchi,
            last_inbox_zero_day,
        },
        net_delta_7d: JediNetDelta7dDto {
            created_7d,
            completed_7d,
            cancelled_7d,
            net_delta: created_7d - completed_7d - cancelled_7d,
        },
        oldest_prune_candidates: prune_candidates,
    })
}

pub fn get_jedi_today_anchor(
    db: &Database,
    limit: usize,
    tz_name: Option<&str>,
) -> Result<JediTodayAnchorDto> {
    let eff_limit = limit.clamp(1, 10);
    let eff_tz = tz_name.map(str::trim).filter(|s| !s.is_empty());
    let today = resolve_today_date(eff_tz);
    let day_key = today.format("%Y-%m-%d").to_string();
    let prefs = db.get_app_prefs().unwrap_or_default();
    let vacation_mode = prefs.jedi_vacation_mode;
    let is_no_list_day: bool = {
        use rusqlite::OptionalExtension;
        db.conn
            .query_row(
                "SELECT COALESCE(no_list_day, 0) FROM jedi_daily_reflections WHERE day_key = ?1",
                [&day_key],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .unwrap_or(0)
            != 0
    };
    let metrics = compute_jedi_metrics(db, eff_tz)?;

    if is_no_list_day {
        let formatted_anchor = "---\n**Сегодня включён «День без списка задач»** — можно спокойно отдохнуть.".to_string();
        return Ok(JediTodayAnchorDto {
            is_no_list_day: true,
            must_today_count: metrics.must_today_count,
            historical_median: metrics.median_30d,
            tasks: Vec::new(),
            formatted_anchor,
        });
    }

    let mut parent_has_open_subtask: HashSet<String> = HashSet::new();
    {
        let mut s = db.conn.prepare(
            "SELECT DISTINCT parent_uid FROM items WHERE parent_uid IS NOT NULL AND status = 'open' AND kind != 'note'",
        )?;
        for r in s.query_map([], |r| r.get::<_, String>(0))? {
            parent_has_open_subtask.insert(r?);
        }
    }

    let mut must_pool: Vec<(bool, bool, i64, i32, JediTodayAnchorTaskDto)> = Vec::new();
    {
        let mut s = db.conn.prepare(
            "SELECT i.uid, i.title, i.kind, i.status, i.list_uid, i.priority, i.due_at, i.created_at,
                    i.jedi_box, COALESCE(i.is_green, 0), COALESCE(i.is_project, 0), i.defer_until,
                    COALESCE(i.sort_order, 0), COALESCE(i.pinned, 0), COALESCE(l.kind, 'task'),
                    COALESCE(l.smart_list_visibility, 'all'), COALESCE(l.is_work_scope, 0)
             FROM items i
             LEFT JOIN lists l ON l.uid = i.list_uid
             WHERE i.status = 'open'",
        )?;
        let rows = s.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i32>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, i64>(9).unwrap_or(0) != 0,
                r.get::<_, i64>(10).unwrap_or(0) != 0,
                r.get::<_, Option<i64>>(11)?,
                r.get::<_, i64>(12).unwrap_or(0),
                r.get::<_, i64>(13).unwrap_or(0) != 0,
                r.get::<_, String>(14)?,
                r.get::<_, String>(15)?,
                r.get::<_, i64>(16).unwrap_or(0) != 0,
            ))
        })?;
        for row_res in rows {
            let (
                uid,
                title,
                kind,
                status,
                list_uid,
                prio_i,
                due_at,
                created_at,
                jedi_box,
                is_green,
                is_project,
                defer_until,
                sort_order,
                pinned,
                list_kind,
                smart_vis,
                is_work_scope,
            ) = row_res?;
            let due_date = due_at.as_deref().and_then(|s| rfc3339_to_date_in_tz(s, eff_tz));
            let defer_date = defer_until.and_then(|ms| ms_to_date_in_tz(ms, eff_tz));
            let created_date = created_at
                .as_deref()
                .and_then(|s| rfc3339_to_date_in_tz(s, eff_tz))
                .unwrap_or(today);
            let age_days = (today - created_date).num_days().max(0);
            let bucket = resolve_bucket(
                &JediBucketItemInput {
                    kind: &kind,
                    status: &status,
                    jedi_box: jedi_box.as_deref(),
                    is_project,
                    defer_until_date: defer_date,
                    due_date,
                },
                &JediBucketListInput {
                    uid: &list_uid,
                    kind: &list_kind,
                    smart_list_visibility: &smart_vis,
                    is_work_scope,
                },
                parent_has_open_subtask.contains(&uid),
                today,
                vacation_mode,
            );
            let dto = JediTodayAnchorTaskDto {
                id: uid,
                title,
                is_green,
                priority: crate::models::int_to_priority(prio_i).to_string(),
                age_days,
            };
            match bucket {
                TaskBucket::MustToday => must_pool.push((is_green, pinned, sort_order, prio_i, dto)),
                _ => {}
            }
        }
    }

    // Match Today screen: Green first, then Pinned, then manual sort_order ASC, then priority DESC, then uid ASC.
    let cmp_entry = |a: &(bool, bool, i64, i32, JediTodayAnchorTaskDto),
                     b: &(bool, bool, i64, i32, JediTodayAnchorTaskDto)| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| a.4.id.cmp(&b.4.id))
    };
    must_pool.sort_by(cmp_entry);

    // BL-211: Strictly populate anchor tasks from MustToday ONLY — never leak CanWeek tasks.
    let mut tasks: Vec<JediTodayAnchorTaskDto> = Vec::with_capacity(eff_limit);
    for (_, _, _, _, t) in must_pool.into_iter().take(eff_limit) {
        tasks.push(t);
    }

    let formatted_anchor = if tasks.is_empty() {
        "---\n**В «Главных на сегодня» пусто** — можно отдохнуть или добрать 1 задачу из «На этой неделе».".to_string()
    } else {
        let mut lines = vec!["---".to_string(), "**А ещё сегодня стоит сделать…**".to_string()];
        for t in &tasks {
            lines.push(format!("- {} {}", kano_emoji(t.is_green, &t.priority), t.title));
        }
        lines.join("\n")
    };

    Ok(JediTodayAnchorDto {
        is_no_list_day: false,
        must_today_count: metrics.must_today_count,
        historical_median: metrics.median_30d,
        tasks,
        formatted_anchor,
    })
}

pub fn detect_jedi_migration_hint(db: &Database) -> Result<JediMigrationHintDto> {
    let mut incubator_list_uids = Vec::new();
    let mut waiting_list_uids = Vec::new();
    let mut people_list_uids = Vec::new();
    {
        let mut s = db
            .conn
            .prepare("SELECT uid, name, COALESCE(list_role, 'standard') FROM lists")?;
        for r in s
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .flatten()
        {
            let (uid, name, role) = r;
            if role != "standard" {
                continue;
            }
            let lc = name.to_lowercase();
            if lc.contains("инкубатор") || lc.contains("incubator") {
                incubator_list_uids.push(uid);
            } else if lc.contains("долги") || lc.contains("waiting") {
                waiting_list_uids.push(uid);
            } else if lc.contains("по людям") || lc.contains("на поговорить") || lc.contains("people") {
                people_list_uids.push(uid);
            }
        }
    }
    let green_tag_count: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(DISTINCT it.item_uid)
             FROM item_tags it
             JOIN items i ON i.uid = it.item_uid
             WHERE i.status = 'open'
               AND COALESCE(i.is_green, 0) = 0
               AND LOWER(it.tag_uid) IN ('зеленые', 'зелёные', 'зеленая', 'зелёная', 'green')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let has_suggestions = !incubator_list_uids.is_empty()
        || !waiting_list_uids.is_empty()
        || !people_list_uids.is_empty()
        || green_tag_count > 0;
    Ok(JediMigrationHintDto {
        has_suggestions,
        incubator_list_uids,
        waiting_list_uids,
        people_list_uids,
        green_tag_count,
    })
}

pub fn apply_jedi_migration_hint(
    db: &mut Database,
    apply_lists: bool,
    migrate_green_tag: bool,
) -> Result<JediMigrationApplyResultDto> {
    let hint = detect_jedi_migration_hint(db)?;
    let mut updated_lists = 0usize;
    let mut updated_items = 0usize;
    if apply_lists {
        for uid in &hint.incubator_list_uids {
            if db.update_list_jedi_meta(uid, Some("incubator"), Some("hide"), None)? {
                updated_lists += 1;
            }
        }
        for uid in &hint.waiting_list_uids {
            if db.update_list_jedi_meta(uid, Some("waiting"), None, None)? {
                updated_lists += 1;
            }
        }
        for uid in &hint.people_list_uids {
            if db.update_list_jedi_meta(uid, Some("people_agenda"), Some("hide"), None)? {
                updated_lists += 1;
            }
        }
    }
    if migrate_green_tag {
        let uids: Vec<String> = {
            let mut s = db.conn.prepare(
                "SELECT DISTINCT it.item_uid
                 FROM item_tags it
                 JOIN items i ON i.uid = it.item_uid
                 WHERE i.status = 'open'
                   AND COALESCE(i.is_green, 0) = 0
                   AND LOWER(it.tag_uid) IN ('зеленые', 'зелёные', 'зеленая', 'зелёная', 'green')",
            )?;
            let rows = s
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            rows
        };
        for uid in uids {
            if db
                .set_item_jedi_fields(&uid, None, Some(true), None, None, None, false)?
                .is_some()
            {
                updated_items += 1;
            }
        }
    }
    let mut prefs = db.get_app_prefs()?;
    prefs.jedi_migration_prompt_dismissed = true;
    db.save_app_prefs(&prefs)?;
    Ok(JediMigrationApplyResultDto {
        updated_lists,
        updated_items,
    })
}

pub fn local_today_key(tz_name: Option<&str>) -> String {
    resolve_today_date(tz_name).format("%Y-%m-%d").to_string()
}

pub fn age_days_from_created(created_at: Option<&str>, tz_name: Option<&str>) -> i64 {
    let today = resolve_today_date(tz_name);
    let cd = created_at
        .and_then(|s| rfc3339_to_date_in_tz(s, tz_name))
        .unwrap_or(today);
    (today - cd).num_days().max(0)
}

#[allow(dead_code)]
fn _keep_parse_import(s: &str) -> Option<i64> {
    parse_rfc3339_ms(s)
}

#[allow(dead_code)]
pub fn local_now_ms() -> i64 {
    Local::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::UpsertItemInput;

    const P0_STOPWORDS_RU: &[&str] = &[
        "дофамин",
        "серотонин",
        "окситоцин",
        "кортизол",
        "выйти из зоны комфорта",
        "выход из зоны комфорта",
        "выдели время",
        "выделить время",
        "найди время",
        "соберись, тряпка",
        "отдавайся на 100%",
    ];
    const P0_STOPWORDS_EN: &[&str] = &[
        "dopamine",
        "serotonin",
        "oxytocin",
        "cortisol",
        "out of your comfort zone",
        "find time",
        "give 100%",
    ];

    fn strip_rule_clauses(name: &str, text: &str) -> String {
        match name {
            "core_jedi.md" => {
                // Exclude the explicit ### STRICT P0 PROHIBITIONS section (until next heading)
                let mut out = Vec::new();
                let mut skip = false;
                for line in text.lines() {
                    if line.trim().starts_with("### STRICT P0 PROHIBITIONS") {
                        skip = true;
                        continue;
                    }
                    if skip && line.trim().starts_with("### ") {
                        skip = false;
                    }
                    if !skip {
                        out.push(line);
                    }
                }
                out.join("\n")
            }
            "skill_thinking_note.md" => text
                .lines()
                .filter(|l| !l.trim().starts_with("(0) No stop-words"))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => text.to_string(),
        }
    }

    #[test]
    fn kano_emoji_green_always_pure_green() {
        assert_eq!(kano_emoji(true, "high"), "🟢");
        assert_eq!(kano_emoji(true, "medium"), "🟢");
        assert_eq!(kano_emoji(true, "low"), "🟢");
        assert_eq!(kano_emoji(true, "none"), "🟢");
        assert_eq!(kano_emoji(false, "high"), "🔴");
        assert_eq!(kano_emoji(false, "none"), "⚪");
    }

    #[test]
    fn select_jedi_skill_routes_plain_language_prompts() {
        assert_eq!(
            select_jedi_skill("today", "Разгрузи «Главные на сегодня» до 3 задач").0,
            "kano_pruning"
        );
        assert_eq!(
            select_jedi_skill("today", "Предложи 1 задачу «🟢 К цели» на утро").0,
            "kano_pruning"
        );
        assert_eq!(
            select_jedi_skill("today", "Read my wishlist and recommend 1 goal-moving task").0,
            "kano_pruning"
        );
        assert_eq!(
            select_jedi_skill("today", "Найди размытые задачи и перепиши в первый шаг").0,
            "monkey_radish"
        );
        assert_eq!(
            select_jedi_skill("today", "Предложи прореживание старых хвостов или перенос в Инкубатор").0,
            "kano_pruning"
        );
        assert_eq!(
            select_jedi_skill("today", "Identify stale tasks and propose cancel_task or moving them to Incubator").0,
            "kano_pruning"
        );
        assert_eq!(
            select_jedi_skill("task", "Спокойно разбери, почему не хочется браться за эту задачу").0,
            "thinking_note"
        );
        assert_eq!(
            select_jedi_skill("task", "Evaluate this decision with 4 pros and 4 negative consequences").0,
            "thinking_note"
        );
        assert_eq!(
            select_jedi_skill("inbox", "Process the oldest items").0,
            "inbox_digester"
        );
        assert_eq!(
            select_jedi_skill("task", "Помоги разобрать эту запись из очереди").0,
            "inbox_digester"
        );
        assert_eq!(
            select_jedi_skill("notes", "Check logic of arguments").0,
            "thinking_note"
        );
        assert_eq!(
            select_jedi_skill("statistics", "Balance weekly inflow").0,
            "kano_pruning"
        );
    }

    #[test]
    fn list_jedi_reflections_returns_recent_desc() {
        let mut db = Database::open_in_memory("jedi-ref-list").unwrap();
        for (dk, mf) in [("2026-12-20", 3), ("2026-12-22", 7), ("2026-12-21", 4)] {
            db.save_jedi_reflection(&crate::models::JediDailyReflectionDto {
                day_key: dk.into(),
                morning_freshness: Some(mf),
                ..Default::default()
            })
            .unwrap();
        }
        let rows = db.list_jedi_reflections(2).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].day_key, "2026-12-22");
        assert_eq!(rows[1].day_key, "2026-12-21");
    }

    #[test]
    fn ci_no_book_jargon_in_library_and_templates() {
        let banned = [
            "редиск",
            "улитк",
            "обезьян",
            "фланёр",
            "душнот",
            "кальсон",
            "горилл",
            "золушк",
            "рукожоп",
            "гвоздодёр",
            "задачедн",
            "волшебной фе",
            "закон хомяка",
            "radish",
            "snail",
            "monkey",
            "flaneur",
            "flâneur",
            "gorilla",
            "cinderella",
            "crowbar",
            "nail-puller",
            "magic fairy",
            "hamster law",
        ];
        let raw_lib: RawLibraryFile = serde_json::from_str(JEDI_LIBRARY_JSON).unwrap();
        let mut blobs: Vec<(String, String)> = Vec::new();
        for p in raw_lib.practices {
            blobs.push((
                format!("library:{}", p.id),
                format!("{} {} {} {}", p.title_ru, p.why_ru, p.title_en, p.why_en),
            ));
        }
        blobs.push((
            "library:daily_thoughts_ru".into(),
            raw_lib.daily_thoughts_ru.join(" "),
        ));
        blobs.push((
            "library:daily_thoughts_en".into(),
            raw_lib.daily_thoughts_en.join(" "),
        ));
        for lang in ["ru", "en"] {
            for t in builtin_jedi_templates(lang) {
                blobs.push((
                    format!("template:{lang}:{}", t.id),
                    format!("{} {} {}", t.title, t.content, t.checklist.join(" ")),
                ));
            }
        }
        for (src, txt) in blobs {
            let lc = txt.to_lowercase();
            for term in banned {
                assert!(
                    !lc.contains(term),
                    "Book jargon '{}' found in '{}'",
                    term,
                    src
                );
            }
        }
    }

    #[test]
    fn ci_p0_stop_words_clean_across_prompts_library_and_templates() {
        let mut blobs: Vec<(String, String)> = vec![
            ("core_jedi.md".into(), strip_rule_clauses("core_jedi.md", PROMPT_CORE_JEDI)),
            ("skill_monkey_radish.md".into(), PROMPT_SKILL_MONKEY_RADISH.into()),
            ("skill_inbox_digester.md".into(), PROMPT_SKILL_INBOX_DIGESTER.into()),
            ("skill_kano_pruning.md".into(), PROMPT_SKILL_KANO_PRUNING.into()),
            (
                "skill_thinking_note.md".into(),
                strip_rule_clauses("skill_thinking_note.md", PROMPT_SKILL_THINKING_NOTE),
            ),
            ("jedi_library.json".into(), JEDI_LIBRARY_JSON.into()),
        ];
        for lang in ["ru", "en"] {
            for t in builtin_jedi_templates(lang) {
                blobs.push((
                    format!("template:{lang}:{}", t.id),
                    format!("{} {} {}", t.title, t.content, t.checklist.join(" ")),
                ));
            }
        }
        for (source, content) in blobs {
            let lc = content.to_lowercase();
            for sw in P0_STOPWORDS_RU.iter().chain(P0_STOPWORDS_EN.iter()) {
                assert!(
                    !lc.contains(sw),
                    "P0 stop-word '{}' found in '{}'",
                    sw,
                    source
                );
            }
        }
    }

    #[test]
    fn resolve_bucket_invariants_and_mutual_exclusivity() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 28).unwrap();
        let std_list = JediBucketListInput {
            uid: "work",
            kind: "task",
            smart_list_visibility: "all",
            is_work_scope: true,
        };
        let inbox_list = JediBucketListInput {
            uid: "inbox123",
            kind: "task",
            smart_list_visibility: "all",
            is_work_scope: false,
        };
        let inc_list = JediBucketListInput {
            uid: "inc",
            kind: "task",
            smart_list_visibility: "hide",
            is_work_scope: false,
        };

        // Note excluded before cascade
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "note",
                    status: "open",
                    jedi_box: Some("must_today"),
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today),
                },
                &std_list,
                false,
                today,
                false,
            ),
            TaskBucket::Excluded
        );

        // Inactive item excluded
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "completed",
                    jedi_box: Some("must_today"),
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today),
                },
                &std_list,
                false,
                today,
                false,
            ),
            TaskBucket::Excluded
        );

        // Inbox never leaks into Later
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: None,
                    is_project: false,
                    defer_until_date: None,
                    due_date: None,
                },
                &inbox_list,
                false,
                today,
                false,
            ),
            TaskBucket::InboxRaw
        );

        // Hidden container (Incubator / People)
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: Some("must_today"),
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today),
                },
                &inc_list,
                false,
                today,
                false,
            ),
            TaskBucket::HiddenContainer
        );

        // Vacation mode hides work scope
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: Some("must_today"),
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today),
                },
                &std_list,
                false,
                today,
                true,
            ),
            TaskBucket::VacationHidden
        );

        // Fairy defer > today hides; == today surfaces to CanWeek
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: Some("later"),
                    is_project: false,
                    defer_until_date: Some(today + Duration::days(3)),
                    due_date: None,
                },
                &std_list,
                false,
                today,
                false,
            ),
            TaskBucket::DeferredFairy
        );
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: Some("later"),
                    is_project: false,
                    defer_until_date: Some(today),
                    due_date: None,
                },
                &std_list,
                false,
                today,
                false,
            ),
            TaskBucket::CanWeek
        );

        // ProjectRoot when has_active_subtasks (real parent_uid) or is_project
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: Some("must_today"),
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today),
                },
                &std_list,
                true,
                today,
                false,
            ),
            TaskBucket::ProjectRoot
        );

        // Fallback by due_date
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: None,
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today - Duration::days(1)),
                },
                &std_list,
                false,
                today,
                false,
            ),
            TaskBucket::Tails
        );
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: None,
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today + Duration::days(4)),
                },
                &std_list,
                false,
                today,
                false,
            ),
            TaskBucket::CanWeek
        );
    }

    #[test]
    fn checklist_items_do_not_hide_task_as_project_in_metrics() {
        let mut db = Database::open_in_memory("jedi-chk-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Personal", None, Some("task")).unwrap();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("dose_1".into()),
                kind: Some("task".into()),
                title: "Доза мелкой фигни (20 мин)".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: Some(true),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.add_checklist_item(&item.uid, "Скриншоты").unwrap();
        db.add_checklist_item(&item.uid, "Сообщения").unwrap();
        db.move_item_jedi_box(&item.uid, "must_today", None, Some("Europe/Moscow"))
            .unwrap();

        let metrics = compute_jedi_metrics(&db, Some("Europe/Moscow")).unwrap();
        assert_eq!(metrics.must_today_count, 1);
        assert_eq!(metrics.active_projects_count, 0);
    }

    #[test]
    fn radish_overlap_and_trap_verb_linter() {
        assert_eq!(detect_trap_verb("Подумать про отпуск"), Some("подумать"));
        assert_eq!(detect_trap_verb("Research vector DBs"), Some("research"));
        assert_eq!(detect_trap_verb("Открыть файл сметы"), None);
        let overlaps = check_radish_overlap(
            "Доработать презентацию для клиента",
            "Открыть презентацию и поправить слайд",
        );
        assert!(overlaps.iter().any(|w| w.starts_with("презе")));
        let clean = check_radish_overlap(
            "Разобраться с отчётом",
            "Открыть Excel и посчитать выручку",
        );
        assert!(clean.is_empty());
    }

    #[test]
    fn move_item_jedi_box_preserves_timed_meeting_and_clears_all_day() {
        let mut db = Database::open_in_memory("jedi-move-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Work", None, Some("task")).unwrap();

        let meeting = db
            .upsert_item(UpsertItemInput {
                uid: Some("meet_1".into()),
                kind: Some("task".into()),
                title: "Встреча с командой".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: None,
                tags: vec![],
                start_at: Some("2026-12-28T10:00:00Z".into()),
                due_at: Some("2026-12-28T11:00:00Z".into()),
                all_day: Some(false),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let moved_meet = db
            .move_item_jedi_box(&meeting.uid, "can_week", None, Some("Europe/Moscow"))
            .unwrap()
            .unwrap();
        assert_eq!(moved_meet.jedi_box.as_deref(), Some("can_week"));
        assert_eq!(moved_meet.due_at.as_deref(), Some("2026-12-28T11:00:00Z"));

        let soft = db
            .upsert_item(UpsertItemInput {
                uid: Some("soft_1".into()),
                kind: Some("task".into()),
                title: "Написать план".into(),
                desc: None,
                content: None,
                list_uid: lst.uid,
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some("2026-12-20T00:00:00Z".into()),
                all_day: Some(true),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let moved_soft = db
            .move_item_jedi_box(&soft.uid, "can_week", None, Some("Europe/Moscow"))
            .unwrap()
            .unwrap();
        assert_eq!(moved_soft.jedi_box.as_deref(), Some("can_week"));
        assert!(moved_soft.due_at.is_none());
    }

    #[test]
    fn fail_closed_vacuum_backup_created_on_non_empty_legacy_db_only() {
        let dir = std::env::temp_dir().join(format!("ticklite_jedi_bak_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("legacy.db");
        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE lists (uid TEXT PRIMARY KEY, source TEXT NOT NULL DEFAULT 'ticklite', source_id TEXT NOT NULL DEFAULT '', name TEXT NOT NULL, kind TEXT NOT NULL DEFAULT 'task', color TEXT, view_mode TEXT, archived INTEGER NOT NULL DEFAULT 0, sort_order INTEGER);
                 CREATE TABLE tags (uid TEXT PRIMARY KEY, name TEXT NOT NULL, label TEXT NOT NULL, parent_uid TEXT, color TEXT, sort_order INTEGER);
                 CREATE TABLE items (uid TEXT PRIMARY KEY, source TEXT NOT NULL DEFAULT 'ticklite', source_id TEXT NOT NULL DEFAULT '', kind TEXT NOT NULL DEFAULT 'task', status TEXT NOT NULL DEFAULT 'open', title TEXT NOT NULL, desc_text TEXT, content TEXT, content_sha256 TEXT, list_uid TEXT NOT NULL, list_name TEXT, section_uid TEXT, section_name TEXT, parent_uid TEXT, children_uids_json TEXT NOT NULL DEFAULT '[]', priority INTEGER NOT NULL DEFAULT 0, pinned INTEGER NOT NULL DEFAULT 0, tags_text TEXT NOT NULL DEFAULT '', tags_json TEXT NOT NULL DEFAULT '[]', start_at TEXT, due_at TEXT, all_day INTEGER NOT NULL DEFAULT 0, timezone TEXT, repeat_rrule TEXT, reminders_json TEXT NOT NULL DEFAULT '[]', progress INTEGER, focus_sessions INTEGER NOT NULL DEFAULT 0, sort_order INTEGER, created_at TEXT, updated_at TEXT, completed_at TEXT, deleted_at TEXT, vault_rel_path TEXT);
                 INSERT INTO lists(uid, name, kind) VALUES ('inbox1', 'Inbox', 'task');
                 INSERT INTO items(uid, title, list_uid, created_at, updated_at) VALUES ('i1', 'Keep me', 'inbox1', '2026-12-01T10:00:00Z', '2026-12-02T10:00:00Z');",
            )
            .unwrap();
        }
        let db = Database::open(&db_path, "bak-test").unwrap();
        let bak_path = dir.join("legacy.db.pre-jedi-vNext.bak");
        assert!(bak_path.exists(), "expected .pre-jedi-vNext.bak for non-empty legacy DB");
        let integrity: String = db
            .conn()
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(integrity.to_lowercase(), "ok");
        let det = db.get_item_detail("i1").unwrap().unwrap();
        assert_eq!(det.updated_at.as_deref(), Some("2026-12-02T10:00:00Z"));
        assert!(det.last_rephrased_at.is_some());
        drop(db);

        // Fresh empty file DB must NOT create .bak
        let empty_path = dir.join("empty.db");
        let _empty_db = Database::open(&empty_path, "empty-test").unwrap();
        let empty_bak = dir.join("empty.db.pre-jedi-vNext.bak");
        assert!(!empty_bak.exists(), "empty DB must not produce .bak file");
        drop(_empty_db);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeat_mode_after_completion_vs_calendar() {
        let mut db = Database::open_in_memory("jedi-repeat-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let old_due = (Utc::now() - Duration::days(10)).format("%Y-%m-%dT00:00:00Z").to_string();
        let item = db
            .upsert_item(UpsertItemInput {
                uid: Some("rep_after".into()),
                kind: Some("task".into()),
                title: "Полить цветы".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(old_due.clone()),
                due_at: Some(old_due),
                all_day: Some(true),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: Some("RRULE:FREQ=DAILY;INTERVAL=3".into()),
                reminders: None,
            })
            .unwrap();
        db.set_item_jedi_fields(&item.uid, None, None, None, None, Some("after_completion"), false)
            .unwrap();
        let rolled = db.toggle_complete(&item.uid).unwrap().unwrap();
        assert_eq!(rolled.status, "open");
        let next_due = rolled.due_at.unwrap();
        let next_dt = DateTime::parse_from_rfc3339(&next_due).unwrap().with_timezone(&Utc);
        assert!(next_dt > Utc::now(), "after_completion must anchor from now, got {next_due}");
    }

    #[test]
    fn habits_vaccine_and_indicator_excluded_from_classic_rate() {
        let mut db = Database::open_in_memory("jedi-hab-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let prac = db
            .save_habit_full(&crate::models::HabitSaveInputDto {
                name: "2 мин тишины".into(),
                goal: 1.0,
                step: 1.0,
                jedi_kind: "practice".into(),
                input_mode: "boolean".into(),
                ..Default::default()
            })
            .unwrap();
        let ind = db
            .save_habit_full(&crate::models::HabitSaveInputDto {
                name: "Свежесть 1-10".into(),
                goal: 10.0,
                step: 1.0,
                jedi_kind: "indicator".into(),
                input_mode: "scale_1_10".into(),
                ..Default::default()
            })
            .unwrap();
        let today_stamp = crate::db::habit_date_stamp(Local::now().date_naive());
        db.set_habit_checkin_value(&prac.uid, today_stamp, 1.0).unwrap();
        db.set_habit_checkin_value(&ind.uid, today_stamp, 4.0).unwrap();
        let habits = db.list_habits().unwrap();
        let ind_v = habits.iter().find(|h| h.uid == ind.uid).unwrap();
        assert!(ind_v.checked_today, "indicator value=4 (<goal=10) must be recorded, not failed");

        let bundle = crate::stats::compute_statistics_bundle(&db, "day", None, None, Some("Europe/Moscow"), true).unwrap();
        assert_eq!(bundle.habits.overall_rate_pct, 100.0, "indicator must be excluded from classic %");
    }

    #[test]
    fn ai_jedi_ops_undo_protection_context_and_mcp_anchor() {
        use crate::ai::{apply_changeset, build_context_payload, preview_changeset, rollback_agent_run};
        use crate::models::{AiChangeSetDto, AiProposalOpDto};

        let mut db = Database::open_in_memory("jedi-ai-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Personal", None, Some("task")).unwrap();
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.jedi_mode = "full".into();
        db.save_app_prefs(&prefs).unwrap();

        let t = db
            .upsert_item(UpsertItemInput {
                uid: Some("task_g1".into()),
                kind: Some("task".into()),
                title: "Написать главу книги".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: Some("none".into()),
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(Utc::now().to_rfc3339()),
                all_day: Some(true),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        let _wish = db
            .upsert_item(UpsertItemInput {
                uid: Some("wish_1".into()),
                kind: Some("note".into()),
                title: "Список Хотелок".into(),
                desc: None,
                content: Some("Издать свою книгу".into()),
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec!["хотелки".into()],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();

        let ctx = build_context_payload(&db, "today", None, false, 20).unwrap();
        assert_eq!(ctx["jedi_mode"], "full");
        assert!(ctx.get("wishlist_note").is_some());
        assert!(ctx.get("historical_median").is_some());

        // Apply update_task with jedi_box + is_green + mark_rephrased, then rollback
        let cs = AiChangeSetDto {
            summary: "Mark green".into(),
            ops: vec![AiProposalOpDto {
                op: "update_task".into(),
                uid: Some(t.uid.clone()),
                jedi_box: Some("must_today".into()),
                is_green: Some(true),
                mark_rephrased: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        };
        let preview = preview_changeset(&db, &cs).unwrap();
        assert_eq!(preview.allowed_count, 1);
        let applied = apply_changeset(&mut db, None, "test", "m", None, "p", &cs).unwrap();
        assert_eq!(applied.applied_count, 1);
        assert!(db.get_item_detail(&t.uid).unwrap().unwrap().is_green);

        // MCP anchor shows green task
        let anchor = get_jedi_today_anchor(&db, 3, Some("Europe/Moscow")).unwrap();
        assert!(anchor.formatted_anchor.contains("🟢"));
        assert!(anchor.formatted_anchor.contains("Написать главу книги"));

        // Rollback restores is_green = false
        rollback_agent_run(&mut db, &applied.run_id).unwrap();
        assert!(!db.get_item_detail(&t.uid).unwrap().unwrap().is_green);

        // Reflection is local-only (NO op_log entry — Amendment #2)
        let before_ops: i64 = db.conn().query_row("SELECT COUNT(*) FROM op_log", [], |r| r.get(0)).unwrap();
        db.save_jedi_reflection(&crate::models::JediDailyReflectionDto {
            day_key: local_today_key(Some("Europe/Moscow")),
            gratitude_yesterday: "Выспался".into(),
            no_list_day: true,
            ..Default::default()
        })
        .unwrap();
        let after_ops: i64 = db.conn().query_row("SELECT COUNT(*) FROM op_log", [], |r| r.get(0)).unwrap();
        assert_eq!(before_ops, after_ops, "jedi_daily_reflections must stay local-only in Iteration 1");

        // No-list day changes formatted_anchor
        let anchor_rest = get_jedi_today_anchor(&db, 3, Some("Europe/Moscow")).unwrap();
        assert!(anchor_rest.is_no_list_day);
        assert!(anchor_rest.formatted_anchor.contains("День без списка задач"));
    }

    #[test]
    fn sync_2db_jedi_fields_replay_and_legacy_payload_compat() {
        let mut a = Database::open_in_memory("sync-a").unwrap();
        let mut b = Database::open_in_memory("sync-b").unwrap();
        a.ensure_default_inbox().unwrap();
        b.ensure_default_inbox().unwrap();
        let lst = a.create_list("Incubator", None, Some("task")).unwrap();
        a.update_list_jedi_meta(&lst.uid, Some("incubator"), Some("hide"), Some(false))
            .unwrap();
        let it = a
            .upsert_item(UpsertItemInput {
                uid: Some("sync_j1".into()),
                kind: Some("task".into()),
                title: "Read book".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: None,
                all_day: Some(true),
                timezone: Some("Europe/Moscow".into()),
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        a.set_item_jedi_fields(&it.uid, Some(Some("later")), Some(true), Some(true), Some(Some(12345)), Some("after_completion"), true)
            .unwrap();
        let ops: Vec<ticklite_sync_proto::SyncOp> = a.pending_ops(100).unwrap().into_iter().map(|(_, o)| o).collect();
        b.apply_remote_ops(&ops).unwrap();
        let synced_it = b.get_item_detail("sync_j1").unwrap().unwrap();
        assert_eq!(synced_it.jedi_box.as_deref(), Some("later"));
        assert!(synced_it.is_green);
        assert!(synced_it.is_project);
        assert_eq!(synced_it.repeat_mode, "after_completion");
        let synced_list = b
            .get_sidebar_counts(None)
            .unwrap()
            .lists
            .into_iter()
            .find(|l| l.uid == lst.uid)
            .unwrap();
        assert_eq!(synced_list.list_role, "incubator");
        assert_eq!(synced_list.smart_list_visibility, "hide");
        assert!(synced_it.content.as_deref().unwrap_or("").contains("Источник:"));
    }

    #[test]
    fn jedi_anchor_ordering_and_system_tz_boundaries() {
        // Default None uses OS local timezone (never hardcoded Europe/Moscow).
        assert_eq!(resolve_today_date(None), Local::now().date_naive());

        // Berlin (UTC+1 in Dec) vs Moscow (UTC+3 in Dec) boundary at 2026-12-28T22:30:00Z
        let ts = "2026-12-28T22:30:00Z";
        assert_eq!(
            rfc3339_to_date_in_tz(ts, Some("Europe/Berlin")),
            Some(NaiveDate::from_ymd_opt(2026, 12, 28).unwrap())
        );
        assert_eq!(
            rfc3339_to_date_in_tz(ts, Some("Europe/Moscow")),
            Some(NaiveDate::from_ymd_opt(2026, 12, 29).unwrap())
        );

        let mut db = Database::open_in_memory("jedi-anchor-order-test").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Work", None, Some("task")).unwrap();
        let today = resolve_today_date(None);
        let due_str = civil_to_utc_rfc3339(today, NaiveTime::from_hms_opt(12, 0, 0).unwrap(), None);

        // Task A: high priority, later sort_order, NOT green
        let a = db
            .upsert_item(UpsertItemInput {
                uid: Some("ord_red_late".into()),
                kind: Some("task".into()),
                title: "Red late".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: Some(false),
                tags: vec![],
                start_at: None,
                due_at: Some(due_str.clone()),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        // Task B: no priority, earlier sort_order, NOT green
        let b = db
            .upsert_item(UpsertItemInput {
                uid: Some("ord_plain_early".into()),
                kind: Some("task".into()),
                title: "Plain early".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: Some("none".into()),
                pinned: Some(false),
                tags: vec![],
                start_at: None,
                due_at: Some(due_str.clone()),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        // Task C: no priority, latest sort_order, GREEN
        let c = db
            .upsert_item(UpsertItemInput {
                uid: Some("ord_green_latest".into()),
                kind: Some("task".into()),
                title: "Green latest".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: Some("none".into()),
                pinned: Some(false),
                tags: vec![],
                start_at: None,
                due_at: Some(due_str.clone()),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.set_item_jedi_fields(&c.uid, Some(Some("must_today")), Some(true), None, None, None, false)
            .unwrap();
        db.conn()
            .execute("UPDATE items SET sort_order = 500 WHERE uid = ?1", [&a.uid])
            .unwrap();
        db.conn()
            .execute("UPDATE items SET sort_order = 100 WHERE uid = ?1", [&b.uid])
            .unwrap();
        db.conn()
            .execute("UPDATE items SET sort_order = 900 WHERE uid = ?1", [&c.uid])
            .unwrap();

        // Task D: completed today (must appear in completed_today_items)
        let d = db
            .upsert_item(UpsertItemInput {
                uid: Some("ord_done_today".into()),
                kind: Some("task".into()),
                title: "Finished task today".into(),
                desc: None,
                content: None,
                list_uid: lst.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: Some(due_str),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        db.toggle_complete(&d.uid).unwrap();

        let anchor = get_jedi_today_anchor(&db, 3, None).unwrap();
        let ids: Vec<&str> = anchor.tasks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["ord_green_latest", "ord_plain_early", "ord_red_late"]);

        // BL-211: Add 5 future-dated CanWeek tasks and assert anchor never leaks them into MustToday.
        let future_due = civil_to_utc_rfc3339(today + Duration::days(3), NaiveTime::from_hms_opt(12, 0, 0).unwrap(), None);
        for k in 0..5 {
            db.upsert_item(UpsertItemInput {
                uid: Some(format!("can_week_{k}")),
                kind: Some("task".into()),
                title: format!("Future task {k}"),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: Some(false),
                tags: vec![],
                start_at: None,
                due_at: Some(future_due.clone()),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        }
        let anchor_strict = get_jedi_today_anchor(&db, 10, None).unwrap();
        assert_eq!(anchor_strict.tasks.len(), 3, "anchor.tasks must contain strictly MustToday items");
        assert!(anchor_strict.tasks.iter().all(|t| !t.id.starts_with("can_week_")));
        assert!(anchor_strict.tasks.len() <= anchor_strict.must_today_count as usize);

        let metrics = compute_jedi_metrics(&db, None).unwrap();
        assert_eq!(metrics.completed_today_count, 1);
        assert_eq!(metrics.completed_today_items.len(), 1);
        assert_eq!(metrics.completed_today_items[0].title, "Finished task today");

        // Chronological sort of completed_today_items across mixed RFC3339 offsets (Z vs +03:00 vs fractional)
        let e1 = db
            .upsert_item(UpsertItemInput {
                uid: Some("done_earlier".into()),
                kind: Some("task".into()),
                title: "Earlier".into(),
                desc: None,
                content: None,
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
        let e2 = db
            .upsert_item(UpsertItemInput {
                uid: Some("done_later".into()),
                kind: Some("task".into()),
                title: "Later".into(),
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
        let early_ts = civil_to_utc_rfc3339(today, NaiveTime::from_hms_opt(10, 0, 0).unwrap(), None);
        let later_ts = format!(
            "{}+03:00",
            today
                .and_time(NaiveTime::from_hms_opt(13, 30, 0).unwrap())
                .format("%Y-%m-%dT%H:%M:%S")
        );
        let early_dt = DateTime::parse_from_rfc3339(&early_ts).unwrap().with_timezone(&Utc);
        let later_dt = early_dt + Duration::minutes(30);
        let later_offset_ts = later_dt.with_timezone(&chrono::FixedOffset::east_opt(3 * 3600).unwrap()).to_rfc3339();
        let _ = later_ts;
        db.conn()
            .execute(
                "UPDATE items SET status = 'completed', completed_at = ?2 WHERE uid = ?1",
                rusqlite::params![e1.uid, early_dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)],
            )
            .unwrap();
        db.conn()
            .execute(
                "UPDATE items SET status = 'completed', completed_at = ?2 WHERE uid = ?1",
                rusqlite::params![e2.uid, later_offset_ts],
            )
            .unwrap();
        let m2 = compute_jedi_metrics(&db, None).unwrap();
        let pos_later = m2.completed_today_items.iter().position(|x| x.uid == e2.uid).unwrap();
        let pos_early = m2.completed_today_items.iter().position(|x| x.uid == e1.uid).unwrap();
        assert!(pos_later < pos_early, "Later instant (+03:00) must sort before earlier instant (Millis Z)");

        // repeat_mode = after_completion with timezone: None must roll to tomorrow (NOT today)
        let rep = db
            .upsert_item(UpsertItemInput {
                uid: Some("rep_local_none".into()),
                kind: Some("task".into()),
                title: "Daily local none tz".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(civil_to_utc_rfc3339(today - Duration::days(3), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), None)),
                due_at: Some(civil_to_utc_rfc3339(today - Duration::days(3), NaiveTime::from_hms_opt(0, 0, 0).unwrap(), None)),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: Some("RRULE:FREQ=DAILY;INTERVAL=1".into()),
                reminders: None,
            })
            .unwrap();
        db.set_item_jedi_fields(&rep.uid, None, None, None, None, Some("after_completion"), false)
            .unwrap();
        let rolled = db.toggle_complete(&rep.uid).unwrap().unwrap();
        let rolled_date = rfc3339_to_date_in_tz(rolled.due_at.as_deref().unwrap(), None).unwrap();
        assert_eq!(rolled_date, today + Duration::days(1), "after_completion with timezone=None must advance to tomorrow in local TZ");

        // parse_quick_add with timezone: None must use OS local TZ (not UTC)
        let parsed = crate::smart_date::parse_quick_add("завтра 19:00", Utc::now(), None);
        let p_dt = DateTime::parse_from_rfc3339(parsed.due_at.as_deref().unwrap())
            .unwrap()
            .with_timezone(&Local);
        assert_eq!(p_dt.date_naive(), today + Duration::days(1));
        assert_eq!(p_dt.time(), NaiveTime::from_hms_opt(19, 0, 0).unwrap());
    }

    #[test]
    fn ci_p0_stop_words_clean_in_telegram_jedi_templates() {
        let anchor = JediTodayAnchorDto {
            is_no_list_day: false,
            must_today_count: 2,
            historical_median: 4.0,
            tasks: vec![JediTodayAnchorTaskDto {
                id: "t1".into(),
                title: "Написать письмо".into(),
                is_green: true,
                priority: "none".into(),
                age_days: 1,
            }],
            formatted_anchor: String::new(),
        };
        let blobs = [
            ("tg_morning_ru", crate::telegram::render_jedi_morning_anchor(&anchor, 3, false)),
            ("tg_morning_en", crate::telegram::render_jedi_morning_anchor(&anchor, 3, true)),
            ("tg_evening_ru", crate::telegram::render_jedi_evening_crowbar(false)),
            ("tg_evening_en", crate::telegram::render_jedi_evening_crowbar(true)),
        ];
        for (src, txt) in blobs {
            let lc = txt.to_lowercase();
            for sw in P0_STOPWORDS_RU.iter().chain(P0_STOPWORDS_EN.iter()) {
                assert!(!lc.contains(sw), "P0 stop-word '{}' found in '{}'", sw, src);
            }
        }
    }

    #[test]
    fn inbox_digestion_excluded_from_median_and_completed_today() {
        let mut db = Database::open_in_memory("jedi-inbox-med").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Work", None, Some("task")).unwrap();
        let work_item = db
            .upsert_item(UpsertItemInput {
                uid: Some("w1".into()),
                kind: Some("task".into()),
                title: "Real task".into(),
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
        db.toggle_complete(&work_item.uid).unwrap();
        for idx in 0..10 {
            let inb = db
                .upsert_item(UpsertItemInput {
                    uid: Some(format!("inb_{idx}")),
                    kind: Some("task".into()),
                    title: format!("Raw inbox {idx}"),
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
                    all_day: Some(true),
                    timezone: None,
                    repeat_rrule: None,
                    reminders: None,
                })
                .unwrap();
            db.toggle_complete(&inb.uid).unwrap();
        }
        let metrics = compute_jedi_metrics(&db, None).unwrap();
        assert_eq!(metrics.median_30d, 1.0, "digested Inbox items must not skew median_30d");
        assert_eq!(metrics.completed_today_count, 1);
        assert_eq!(metrics.completed_today_items.len(), 1);
    }

    #[test]
    fn jedi_aux_timer_lifecycle_and_summary_ttl() {
        let mut t = JediAuxTimerState::default();
        let snap = t.start("crowbar_90s", None, Some("Гвоздодёр".into()), Some(2), 1000);
        assert!(snap.running);
        assert_eq!(snap.remaining_secs, 2);
        assert!(t.tick_one_sec(2000).is_none());
        let done = t.tick_one_sec(3000).expect("must complete on 2nd tick");
        assert_eq!(done.kind, "crowbar_90s");
        assert_eq!(done.duration_secs, 2);
        assert!(t.snapshot().is_none());
        assert!(is_pending_summary_valid(&done, 3000 + PENDING_SUMMARY_TTL_MS));
        assert!(!is_pending_summary_valid(&done, 3000 + PENDING_SUMMARY_TTL_MS + 1));
    }

    #[test]
    fn jedi_quiet_alarms_marks_all_day_and_work_scope_on_due_reminders() {
        let mut db = Database::open_in_memory("jedi-quiet-rem").unwrap();
        db.ensure_default_inbox().unwrap();
        let work = db.create_list("Work", None, Some("task")).unwrap();
        db.update_list_jedi_meta(&work.uid, None, None, Some(true)).unwrap();
        let past_due = (Utc::now() - Duration::minutes(5)).to_rfc3339();
        let it_all = db
            .upsert_item(UpsertItemInput {
                uid: Some("rem_allday".into()),
                kind: Some("task".into()),
                title: "Soft all-day".into(),
                desc: None,
                content: None,
                list_uid: work.uid.clone(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: Some(past_due.clone()),
                due_at: Some(past_due.clone()),
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: Some(vec!["TRIGGER:PT0S".into()]),
            })
            .unwrap();
        db.conn()
            .execute(
                "INSERT INTO reminder_queue(item_uid, trigger_at, status) VALUES (?1, ?2, 'pending')",
                rusqlite::params![it_all.uid, past_due],
            )
            .unwrap();
        let due = db.poll_due_reminders().unwrap();
        let hit = due.iter().find(|d| d.item_uid == "rem_allday").unwrap();
        assert!(hit.all_day);
        assert!(hit.is_work_scope);
    }

    #[test]
    fn jedi_sidebar_today_count_matches_must_today_metrics() {
        let mut db = Database::open_in_memory("jedi-sb-today").unwrap();
        db.ensure_default_inbox().unwrap();
        let lst = db.create_list("Work", None, Some("task")).unwrap();
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.jedi_mode = "full".into();
        db.save_app_prefs(&prefs).unwrap();
        let today = resolve_today_date(None);
        let due_today = civil_to_utc_rfc3339(today, NaiveTime::from_hms_opt(12, 0, 0).unwrap(), None);
        let due_old = civil_to_utc_rfc3339(today - Duration::days(3), NaiveTime::from_hms_opt(12, 0, 0).unwrap(), None);
        // 1 undated inbox item (excluded), 1 dated inbox item (counted), 1 tail (excluded), 1 must_today (counted)
        for (uid, luid, due) in [
            ("sb_inb_raw", "inbox", None),
            ("sb_inb_dated", "inbox", Some(due_today.clone())),
            ("sb_tail", lst.uid.as_str(), Some(due_old)),
            ("sb_must", lst.uid.as_str(), Some(due_today)),
        ] {
            db.upsert_item(UpsertItemInput {
                uid: Some(uid.into()),
                kind: Some("task".into()),
                title: uid.into(),
                desc: None,
                content: None,
                list_uid: luid.into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: due,
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        }
        let sb = db.get_sidebar_counts(None).unwrap();
        let jm = compute_jedi_metrics(&db, None).unwrap();
        assert_eq!(sb.today, 2);
        assert_eq!(sb.today, jm.must_today_count);
    }

    #[test]
    fn resolve_bucket_dated_inbox_items_surface_like_classic() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let inbox_list = JediBucketListInput {
            uid: "inbox",
            kind: "task",
            smart_list_visibility: "all",
            is_work_scope: false,
        };
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: None,
                    is_project: false,
                    defer_until_date: None,
                    due_date: None,
                },
                &inbox_list,
                false,
                today,
                false,
            ),
            TaskBucket::InboxRaw
        );
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: None,
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today),
                },
                &inbox_list,
                false,
                today,
                false,
            ),
            TaskBucket::MustToday
        );
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: None,
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today + Duration::days(3)),
                },
                &inbox_list,
                false,
                today,
                false,
            ),
            TaskBucket::CanWeek
        );
        assert_eq!(
            resolve_bucket(
                &JediBucketItemInput {
                    kind: "task",
                    status: "open",
                    jedi_box: None,
                    is_project: false,
                    defer_until_date: None,
                    due_date: Some(today - Duration::days(1)),
                },
                &inbox_list,
                false,
                today,
                false,
            ),
            TaskBucket::Tails
        );
    }

    #[test]
    fn jedi_today_query_and_sidebar_include_dated_inbox_tasks() {
        let mut db = Database::open_in_memory("jedi-dated-inbox").unwrap();
        db.ensure_default_inbox().unwrap();
        let mut prefs = db.get_app_prefs().unwrap();
        prefs.jedi_mode = "full".into();
        db.save_app_prefs(&prefs).unwrap();

        let today = resolve_today_date(None);
        let due_today = civil_to_utc_rfc3339(today, NaiveTime::from_hms_opt(12, 0, 0).unwrap(), None);
        let due_plus2 = civil_to_utc_rfc3339(today + Duration::days(2), NaiveTime::from_hms_opt(12, 0, 0).unwrap(), None);

        for (uid, due) in [
            ("inb_raw", None),
            ("inb_today", Some(due_today)),
            ("inb_week", Some(due_plus2)),
        ] {
            db.upsert_item(UpsertItemInput {
                uid: Some(uid.into()),
                kind: Some("task".into()),
                title: uid.into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: None,
                pinned: None,
                tags: vec![],
                start_at: None,
                due_at: due,
                all_day: Some(true),
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        }

        let today_items = db
            .query_smart_view(&crate::models::SmartView::Today, 100, 0, None)
            .unwrap();
        let uids: Vec<&str> = today_items.iter().map(|x| x.uid.as_str()).collect();
        assert!(!uids.contains(&"inb_raw"), "undated Inbox item must stay out of Today");
        assert!(uids.contains(&"inb_today"), "Inbox item due today must appear in Today");
        assert!(uids.contains(&"inb_week"), "Inbox item due +2d must appear in Today week bucket");

        let sb = db.get_sidebar_counts(None).unwrap();
        let jm = compute_jedi_metrics(&db, None).unwrap();
        assert_eq!(sb.today, 1);
        assert_eq!(sb.today, jm.must_today_count);
        assert_eq!(jm.inbox_days.count, 1);
    }
}
