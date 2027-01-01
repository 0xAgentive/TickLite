use serde::{Deserialize, Deserializer, Serialize};

/// Deserializes optional 64-bit integer that may appear as integer, float, string, or null
/// without losing precision for values like -9000000000000000 or 105553116266496.
pub fn deserialize_opt_i64_flexible<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                Ok(Some(i))
            } else if let Some(u) = n.as_u64() {
                Ok(Some(i64::try_from(u).unwrap_or(i64::MAX)))
            } else if let Some(f) = n.as_f64() {
                Ok(Some(f.round() as i64))
            } else {
                Err(serde::de::Error::custom("invalid number for sort_order"))
            }
        }
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed
                    .parse::<i64>()
                    .map(Some)
                    .map_err(serde::de::Error::custom)
            }
        }
        other => Err(serde::de::Error::custom(format!(
            "unexpected type for i64: {other:?}"
        ))),
    }
}

pub fn deserialize_opt_f64_flexible<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => Ok(n.as_f64()),
        Some(serde_json::Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                Ok(None)
            } else {
                t.parse::<f64>().map(Some).map_err(serde::de::Error::custom)
            }
        }
        other => Err(serde::de::Error::custom(format!(
            "unexpected type for f64: {other:?}"
        ))),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub id: String,
    pub title: String,
    pub completed: bool,
    pub sort_order: i64,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub reminder_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRef {
    pub id: String,
    #[serde(default)]
    pub ref_id: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    pub file_type: String,
    #[serde(default)]
    pub size_bytes: Option<i64>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub vault_rel_path: Option<String>,
    pub available: bool,
}

fn default_smart_vis() -> String {
    "all".to_string()
}

fn default_list_role() -> String {
    "standard".to_string()
}

fn default_repeat_mode() -> String {
    "calendar".to_string()
}

fn default_jedi_kind() -> String {
    "practice".to_string()
}

fn default_input_mode() -> String {
    "boolean".to_string()
}

fn default_jedi_mode() -> String {
    "off".to_string()
}

fn default_jedi_must_today_limit() -> u32 {
    3
}

fn default_auto_complete_chk() -> String {
    "prompt".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListRecord {
    pub schema_version: u32,
    pub uid: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub source_id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub view_mode: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default, deserialize_with = "deserialize_opt_i64_flexible")]
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub folder_name: Option<String>,
    #[serde(default = "default_smart_vis")]
    pub smart_list_visibility: String,
    #[serde(default)]
    pub ai_protected: bool,
    #[serde(default = "default_list_role")]
    pub list_role: String,
    #[serde(default)]
    pub is_work_scope: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionRecord {
    pub schema_version: u32,
    pub uid: String,
    pub list_uid: String,
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_opt_i64_flexible")]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagRecord {
    pub schema_version: u32,
    pub uid: String,
    pub name: String,
    pub label: String,
    #[serde(default)]
    pub parent_uid: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_i64_flexible")]
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub ai_protected: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemRecord {
    pub schema_version: u32,
    pub uid: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub source_id: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    #[serde(default)]
    pub desc: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub content_sha256: Option<String>,
    pub list_uid: String,
    #[serde(default)]
    pub list_name: Option<String>,
    #[serde(default)]
    pub section_uid: Option<String>,
    #[serde(default)]
    pub section_name: Option<String>,
    #[serde(default)]
    pub parent_uid: Option<String>,
    #[serde(default)]
    pub children_uids: Vec<String>,
    #[serde(default = "default_priority")]
    pub priority: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub start_at: Option<String>,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub timezone: Option<String>,
    #[serde(default)]
    pub repeat_rrule: Option<String>,
    #[serde(default)]
    pub reminders: Vec<String>,
    #[serde(default)]
    pub progress: Option<i64>,
    #[serde(default)]
    pub focus_sessions: i64,
    #[serde(default, deserialize_with = "deserialize_opt_i64_flexible")]
    pub sort_order: Option<i64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub deleted_at: Option<String>,
    #[serde(default)]
    pub vault_rel_path: Option<String>,
    #[serde(default)]
    pub checklist: Vec<ChecklistItem>,
    #[serde(default)]
    pub attachments: Vec<AttachmentRef>,
    #[serde(default)]
    pub ai_protected: bool,
    #[serde(default)]
    pub jedi_box: Option<String>,
    #[serde(default)]
    pub is_green: bool,
    #[serde(default)]
    pub is_project: bool,
    #[serde(default)]
    pub defer_until: Option<i64>,
    #[serde(default)]
    pub last_rephrased_at: Option<i64>,
    #[serde(default = "default_repeat_mode")]
    pub repeat_mode: String,
    #[serde(default)]
    pub folder_uid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteFolderDto {
    pub uid: String,
    pub list_uid: String,
    #[serde(default)]
    pub parent_uid: Option<String>,
    pub name: String,
    #[serde(default)]
    pub sort_order: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NoteFolderPreviewDto {
    pub root_dir: String,
    pub folder_count: usize,
    pub md_count: usize,
    pub txt_count: usize,
    pub pdf_count: usize,
    pub skipped_count: usize,
    pub total_bytes: u64,
    pub sample_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct NoteImportSummaryDto {
    pub target_list_uid: String,
    pub folders_created: usize,
    pub notes_created: usize,
    pub notes_updated: usize,
    pub pdfs_imported: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    pub created_uids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HabitSectionRecord {
    pub schema_version: u32,
    pub uid: String,
    #[serde(default)]
    pub raw_name: Option<String>,
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_opt_i64_flexible")]
    pub sort_order: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HabitRecord {
    pub schema_version: u32,
    pub uid: String,
    pub name: String,
    #[serde(default)]
    pub section_uid: Option<String>,
    #[serde(default, rename = "type")]
    pub habit_type: Option<String>,
    #[serde(default, deserialize_with = "deserialize_opt_f64_flexible")]
    pub goal: Option<f64>,
    #[serde(default, deserialize_with = "deserialize_opt_f64_flexible")]
    pub step: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub repeat_rrule: Option<String>,
    #[serde(default)]
    pub reminders: Vec<String>,
    #[serde(default)]
    pub total_checkins: i64,
    pub status: String,
    #[serde(default)]
    pub encouragement: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub archived_at: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub target_days: Option<i64>,
    #[serde(default)]
    pub auto_journal: bool,
    #[serde(default = "default_jedi_kind")]
    pub jedi_kind: String,
    #[serde(default = "default_input_mode")]
    pub input_mode: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HabitCheckinRecord {
    pub schema_version: u32,
    pub uid: String,
    pub habit_uid: String,
    pub stamp: i64,
    pub value: f64,
    pub goal: f64,
    pub status: i64,
    #[serde(default)]
    pub checkin_at: Option<String>,
    #[serde(default)]
    pub op_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "entity_type", rename_all = "snake_case")]
pub enum PortableEntity {
    List(ListRecord),
    Section(SectionRecord),
    Tag(TagRecord),
    Item(ItemRecord),
    HabitSection(HabitSectionRecord),
    Habit(HabitRecord),
    HabitCheckin(HabitCheckinRecord),
    JediDailyReflection(JediDailyReflectionDto),
    NoteFolder(NoteFolderDto),
}

fn default_source() -> String {
    "ticklite".to_string()
}

fn default_priority() -> String {
    "none".to_string()
}

pub fn priority_to_int(priority: &str) -> i32 {
    match priority {
        "low" => 1,
        "medium" => 2,
        "high" => 3,
        _ => 0,
    }
}

pub fn int_to_priority(v: i32) -> &'static str {
    match v {
        1 => "low",
        2 => "medium",
        3 => "high",
        _ => "none",
    }
}

/// UI-safe DTOs where 64-bit `sort_order` is serialized as string to avoid JS float64 precision loss.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListDto {
    pub uid: String,
    pub name: String,
    pub kind: String,
    pub color: Option<String>,
    pub view_mode: Option<String>,
    pub archived: bool,
    pub sort_order: Option<String>,
    pub open_count: i64,
    #[serde(default)]
    pub ai_protected: bool,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub folder_name: Option<String>,
    #[serde(default = "default_smart_vis")]
    pub smart_list_visibility: String,
    #[serde(default = "default_list_role")]
    pub list_role: String,
    #[serde(default)]
    pub is_work_scope: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagDto {
    pub uid: String,
    pub name: String,
    pub label: String,
    pub parent_uid: Option<String>,
    pub color: Option<String>,
    pub sort_order: Option<String>,
    pub open_count: i64,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub ai_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemSummaryDto {
    pub uid: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    pub list_uid: String,
    pub list_name: Option<String>,
    pub section_uid: Option<String>,
    #[serde(default)]
    pub section_name: Option<String>,
    pub parent_uid: Option<String>,
    pub priority: String,
    pub pinned: bool,
    pub tags: Vec<String>,
    #[serde(default)]
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub all_day: bool,
    pub timezone: Option<String>,
    pub repeat_rrule: Option<String>,
    pub checklist_total: i64,
    pub checklist_done: i64,
    #[serde(default)]
    pub subtask_total: i64,
    #[serde(default)]
    pub subtask_done: i64,
    #[serde(default)]
    pub subtask_active: i64,
    pub attachment_count: i64,
    pub focus_sessions: i64,
    pub sort_order: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub ai_protected: bool,
    #[serde(default)]
    pub jedi_box: Option<String>,
    #[serde(default)]
    pub is_green: bool,
    #[serde(default)]
    pub is_project: bool,
    #[serde(default)]
    pub defer_until: Option<i64>,
    #[serde(default)]
    pub last_rephrased_at: Option<i64>,
    #[serde(default = "default_repeat_mode")]
    pub repeat_mode: String,
    #[serde(default)]
    pub folder_uid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemParentCrumbDto {
    pub uid: String,
    pub title: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemDetailDto {
    pub uid: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    pub desc: Option<String>,
    pub content: Option<String>,
    pub list_uid: String,
    pub list_name: Option<String>,
    pub section_uid: Option<String>,
    pub parent_uid: Option<String>,
    pub priority: String,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub all_day: bool,
    pub timezone: Option<String>,
    pub repeat_rrule: Option<String>,
    pub reminders: Vec<String>,
    pub focus_sessions: i64,
    pub sort_order: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub completed_at: Option<String>,
    pub checklist: Vec<ChecklistItem>,
    pub attachments: Vec<AttachmentRef>,
    #[serde(default)]
    pub subtasks: Vec<ItemSummaryDto>,
    #[serde(default)]
    pub parent_chain: Vec<ItemParentCrumbDto>,
    #[serde(default)]
    pub ai_protected: bool,
    #[serde(default)]
    pub ai_session_id: Option<String>,
    #[serde(default)]
    pub jedi_box: Option<String>,
    #[serde(default)]
    pub is_green: bool,
    #[serde(default)]
    pub is_project: bool,
    #[serde(default)]
    pub defer_until: Option<i64>,
    #[serde(default)]
    pub last_rephrased_at: Option<i64>,
    #[serde(default = "default_repeat_mode")]
    pub repeat_mode: String,
    #[serde(default)]
    pub folder_uid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SidebarCountsDto {
    pub inbox: i64,
    pub today: i64,
    pub tomorrow: i64,
    pub next_7_days: i64,
    pub all_open: i64,
    pub notes: i64,
    #[serde(default)]
    pub later: i64,
    pub completed: i64,
    #[serde(default)]
    pub cancelled: i64,
    pub trash: i64,
    pub lists: Vec<ListDto>,
    pub tags: Vec<TagDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResultItem {
    pub uid: String,
    pub title: String,
    pub snippet: String,
    pub status: String,
    pub kind: String,
    pub list_uid: String,
    pub list_name: Option<String>,
    pub due_at: Option<String>,
    pub priority: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub parent_uid: Option<String>,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub checklist_total: i64,
    #[serde(default)]
    pub checklist_done: i64,
    #[serde(default)]
    pub subtask_total: i64,
    #[serde(default)]
    pub subtask_done: i64,
    #[serde(default)]
    pub attachment_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullBackupSummaryDto {
    pub format: String,
    pub db_size_bytes: u64,
    pub blob_count: usize,
    pub total_blob_bytes: u64,
    pub archive_bytes: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponseDto {
    pub items: Vec<SearchResultItem>,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportSummary {
    pub lists: usize,
    pub sections: usize,
    pub tags: usize,
    pub open_items: usize,
    pub completed_items: usize,
    pub trash_items: usize,
    pub habit_sections: usize,
    pub habits: usize,
    pub habit_checkins: usize,
    #[serde(default)]
    pub habit_journal: usize,
    #[serde(default)]
    pub focus_sessions: usize,
    #[serde(default)]
    pub task_templates: usize,
    #[serde(default)]
    pub custom_filters: usize,
    #[serde(default)]
    pub search_history: usize,
    pub total_entities: usize,
    pub baseline_pomo_count: i64,
    pub baseline_pomo_minutes: i64,
    pub elapsed_ms: u128,
    #[serde(default)]
    pub skipped_duplicates: usize,
    #[serde(default)]
    pub source_format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountMetaRaw {
    #[serde(rename = "pomodoroStats")]
    pub pomodoro_stats: Option<PomodoroStatsRaw>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PomodoroStatsRaw {
    #[serde(rename = "totalPomoCount")]
    pub total_pomo_count: i64,
    #[serde(rename = "totalPomoDuration")]
    pub total_pomo_duration: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SmartView {
    Inbox,
    Today,
    Tomorrow,
    Next7Days,
    AllOpen,
    Projects,
    Later,
    Notes,
    Completed,
    Cancelled,
    Trash,
    List { uid: String },
    Tag { uid: String },
    Filter { id: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewPrefsDto {
    pub view_mode: String,
    pub group_by: String,
    pub sort_by: String,
    pub sort_dir: String,
    pub show_completed: bool,
    pub show_details: bool,
    pub show_subtasks: bool,
    #[serde(default)]
    pub sort_subtasks: bool,
}

impl ViewPrefsDto {
    pub fn default_for(view_key: &str) -> Self {
        let group_by = if view_key == "today" { "list" } else { "none" };
        Self {
            view_mode: "list".to_string(),
            group_by: group_by.to_string(),
            sort_by: "default".to_string(),
            sort_dir: "asc".to_string(),
            show_completed: false,
            show_details: true,
            show_subtasks: true,
            sort_subtasks: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatePresetDto {
    pub id: String,
    pub label: String,
    pub kind: String,
    #[serde(default)]
    pub offset_days: Option<i64>,
    #[serde(default)]
    pub offset_minutes: Option<i64>,
    #[serde(default)]
    pub hour: Option<u32>,
    #[serde(default)]
    pub minute: Option<u32>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusLogEntryDto {
    pub id: String,
    pub item_uid: Option<String>,
    pub item_title: Option<String>,
    pub started_at: String,
    pub ended_at: String,
    pub duration_sec: i64,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHistoryEntryDto {
    pub id: i64,
    pub query: String,
    pub used_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HabitDayDto {
    pub date: String,
    pub stamp: i64,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSnapshotStats {
    pub lists: usize,
    pub sections: usize,
    pub tags: usize,
    pub items: usize,
    pub checklist_items: usize,
    pub habits: usize,
    pub habit_checkins: usize,
    pub focus_sessions: usize,
    pub compressed_bytes: usize,
    #[serde(default)]
    pub server_seq: i64,
}

fn default_snooze_presets() -> Vec<u32> {
    vec![5, 15, 60, 180]
}

fn default_notif_quick_actions() -> Vec<String> {
    vec!["complete".into(), "snooze_15m".into(), "snooze_1h".into()]
}

fn default_quick_add_date_presets() -> Vec<String> {
    vec![
        "today".into(),
        "evening".into(),
        "tomorrow".into(),
        "plus_7d".into(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationPrefsDto {
    pub mode: String,              // "smart" | "in_app" | "system" | "both" | "off"
    pub show_details: String,      // "always" | "unlocked" | "hide"
    pub ringtone: String,          // "default" | "chime" | "soft" | "mute"
    pub completion_sound: String,  // "soft-bell" | "marimba" | "waterdrop" | "chime" | "pop" | "crystal" | "custom:<file>" | "none" | "mute"
    #[serde(default = "default_true")]
    pub completion_sound_enabled: bool,
    pub volume: u32,               // 0..100
    #[serde(default = "default_snooze_presets")]
    pub snooze_presets: Vec<u32>,
    #[serde(default = "default_true")]
    pub show_description: bool,
    #[serde(default = "default_true")]
    pub show_checklist: bool,
    #[serde(default = "default_true")]
    pub show_subtasks: bool,
    #[serde(default = "default_notif_quick_actions")]
    pub quick_actions: Vec<String>,
    #[serde(default)]
    pub toast_auto_hide_secs: u32, // 0 = manual close via ×
}

impl Default for NotificationPrefsDto {
    fn default() -> Self {
        Self {
            mode: "smart".into(),
            show_details: "unlocked".into(),
            ringtone: "default".into(),
            completion_sound: "soft-bell".into(),
            completion_sound_enabled: true,
            volume: 85,
            snooze_presets: default_snooze_presets(),
            show_description: true,
            show_checklist: true,
            show_subtasks: true,
            quick_actions: default_notif_quick_actions(),
            toast_auto_hide_secs: 0,
        }
    }
}

fn default_mobile_swipes_left() -> Vec<String> {
    vec!["tags".into(), "none".into(), "move".into()]
}

fn default_mobile_swipes_right() -> Vec<String> {
    vec!["due".into(), "delete".into()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MobileSwipePrefsDto {
    #[serde(default = "default_mobile_swipes_left")]
    pub left: Vec<String>,
    #[serde(default = "default_mobile_swipes_right")]
    pub right: Vec<String>,
}

impl Default for MobileSwipePrefsDto {
    fn default() -> Self {
        Self {
            left: default_mobile_swipes_left(),
            right: default_mobile_swipes_right(),
        }
    }
}

fn default_mobile_detail_style() -> String {
    "page".into()
}

fn default_mobile_shortcuts() -> Vec<String> {
    vec!["quick_add".into(), "today".into(), "focus".into(), "search".into()]
}

fn default_mobile_bottom_tabs() -> Vec<String> {
    vec![
        "tasks".into(),
        "calendar".into(),
        "pomodoro".into(),
        "habits".into(),
        "search".into(),
    ]
}

fn default_reminder_presets() -> Vec<String> {
    vec![
        "PT0S".into(),
        "-PT10M".into(),
        "-PT30M".into(),
        "-PT1H".into(),
        "-P1D".into(),
        "-P2D".into(),
        "-P7D".into(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DefaultTaskPrefsDto {
    pub default_date: String,       // "none" | "today" | "tomorrow"
    pub date_format: String,        // "date" | "relative"
    pub duration_min: u32,          // 10
    pub timed_reminder: String,     // "at_time" | "none" | "min_10" | "min_30"
    pub all_day_reminder: String,   // "none" | "morning_9"
    pub priority: String,           // "none" | "low" | "medium" | "high"
    pub default_tag: Option<String>,
    pub default_list_uid: Option<String>,
    pub insert_position: String,    // "top" | "bottom"
    pub overdue_position: String,   // "top" | "bottom"
    #[serde(default = "default_reminder_presets")]
    pub reminder_presets: Vec<String>,
    #[serde(default)]
    pub recent_custom_reminders: Vec<String>,
    #[serde(default = "default_auto_complete_chk")]
    pub auto_complete_on_checklist_done: String, // "prompt" | "auto" | "off"
}

impl Default for DefaultTaskPrefsDto {
    fn default() -> Self {
        Self {
            default_date: "none".into(),
            date_format: "date".into(),
            duration_min: 10,
            timed_reminder: "at_time".into(),
            all_day_reminder: "none".into(),
            priority: "none".into(),
            default_tag: None,
            default_list_uid: None,
            insert_position: "top".into(),
            overdue_position: "top".into(),
            reminder_presets: default_reminder_presets(),
            recent_custom_reminders: Vec::new(),
            auto_complete_on_checklist_done: default_auto_complete_chk(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ModulePrefsDto {
    pub calendar: bool,
    pub pomodoro: bool,
    pub habits: bool,
    pub notes: bool,
    #[serde(default = "default_true")]
    pub ai_agent: bool,
    #[serde(default = "default_true")]
    pub statistics: bool,
}

impl Default for ModulePrefsDto {
    fn default() -> Self {
        Self {
            calendar: true,
            pomodoro: true,
            habits: true,
            notes: true,
            ai_agent: true,
            statistics: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DateTimePrefsDto {
    pub time_format: String,      // "system" | "24h" | "12h"
    pub date_format: String,      // "dd.mm.yyyy" | "dd/mm/yyyy" | "mm/dd/yyyy" | "yyyy-mm-dd" | "system"
    pub start_of_week: String,    // "mon" | "sun"
    pub extra_calendar: String,   // "none" | "lunar"
    pub show_week_numbers: bool,
    pub enable_timezone: bool,
}

impl Default for DateTimePrefsDto {
    fn default() -> Self {
        Self {
            time_format: "system".into(),
            date_format: "dd.mm.yyyy".into(),
            start_of_week: "mon".into(),
            extra_calendar: "none".into(),
            show_week_numbers: false,
            enable_timezone: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct McpPrefsDto {
    pub enabled: bool,
    pub port: u16,
    pub allow_write: bool,
    pub bearer_token: String,
}

impl Default for McpPrefsDto {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 38451,
            allow_write: false,
            bearer_token: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SmartRecogPrefsDto {
    pub parse_date: bool,
    pub strip_date_text: bool,
    pub parse_tags: bool,
    pub strip_tag_text: bool,
    pub parse_url_title: bool,
}

impl Default for SmartRecogPrefsDto {
    fn default() -> Self {
        Self {
            parse_date: true,
            strip_date_text: false,
            parse_tags: true,
            strip_tag_text: true,
            parse_url_title: true,
        }
    }
}

fn default_sidebar_section_order() -> Vec<String> {
    vec![
        "smart".into(),
        "lists".into(),
        "filters".into(),
        "tags".into(),
        "window_groups".into(),
    ]
}

fn default_detail_section_order() -> Vec<String> {
    vec!["notes".into(), "checklist".into(), "subtasks".into()]
}

fn default_detail_view_mode() -> String {
    "edit".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ObsidianSyncPrefsDto {
    pub vault_dir: String,
    pub default_md_export_dir: String,
    #[serde(default = "default_true")]
    pub bidirectional_enabled: bool,
    pub auto_sync_enabled: bool,
    pub include_completed: bool,
    #[serde(default = "default_true")]
    pub preserve_folder_hierarchy: bool,
    #[serde(default = "default_true")]
    pub copy_attachments: bool,
}

impl Default for ObsidianSyncPrefsDto {
    fn default() -> Self {
        Self {
            vault_dir: String::new(),
            default_md_export_dir: String::new(),
            bidirectional_enabled: true,
            auto_sync_enabled: false,
            include_completed: false,
            preserve_folder_hierarchy: true,
            copy_attachments: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ObsidianSyncReportDto {
    pub pushed: usize,
    pub pulled: usize,
    pub created_from_obsidian: usize,
    pub moved: usize,
    pub removed: usize,
    pub conflicts: usize,
    pub unchanged: usize,
    pub attachments_copied: usize,
    pub vault_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct VpsBlobQuotaDto {
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub blob_count: usize,
    pub free_bytes: u64,
    pub percent_used: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CloudShareDto {
    pub token: String,
    pub item_uid: String,
    pub title: String,
    pub url: String,
    pub md_url: String,
    pub created_at: String,
    pub updated_at: String,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WindowPinResultDto {
    pub pinned: bool,
    pub group_name: Option<String>,
    pub affected_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformCapabilitiesDto {
    pub platform: String,
    pub is_desktop: bool,
    pub is_mobile: bool,
    pub multi_window: bool,
    pub window_groups: bool,
    pub system_media_control: bool,
    pub global_hotkeys: bool,
    pub tray_daemon: bool,
    pub local_cli_ai: bool,
    pub cloud_http_ai: bool,
    pub local_obsidian_fs: bool,
    pub local_mcp_server: bool,
    pub vps_sync: bool,
    pub native_notifications: bool,
    pub telegram_bot: bool,
}

impl PlatformCapabilitiesDto {
    pub fn current(is_desktop: bool) -> Self {
        let platform = if cfg!(target_os = "android") {
            "android"
        } else if cfg!(target_os = "ios") {
            "ios"
        } else if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        };
        let is_mobile = !is_desktop;
        Self {
            platform: platform.to_string(),
            is_desktop,
            is_mobile,
            multi_window: is_desktop,
            window_groups: is_desktop && cfg!(target_os = "windows"),
            system_media_control: is_desktop && cfg!(target_os = "windows"),
            global_hotkeys: is_desktop,
            tray_daemon: is_desktop,
            local_cli_ai: is_desktop,
            cloud_http_ai: true,
            local_obsidian_fs: is_desktop,
            local_mcp_server: is_desktop,
            vps_sync: true,
            native_notifications: true,
            telegram_bot: true,
        }
    }
}

fn default_playback_rate() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SystemMediaSessionDto {
    pub app_id: String,
    pub app_label: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: String, // "playing" | "paused" | "stopped" | "unknown"
    pub can_play: bool,
    pub can_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_seek: bool,
    pub position_secs: f64,
    pub duration_secs: f64,
    #[serde(default = "default_playback_rate")]
    pub playback_rate: f64,
    #[serde(default)]
    pub snapshot_epoch_ms: i64,
    pub thumbnail_data_url: Option<String>,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SystemMediaSnapshotDto {
    pub sessions: Vec<SystemMediaSessionDto>,
}

fn default_sync_interval_mode() -> String {
    "on_change".into()
}

fn default_true() -> bool {
    true
}

fn default_window_dock_orientation() -> String {
    "vertical".into()
}

fn default_ai_provider() -> String {
    "agy_cli".into()
}

fn default_ai_model() -> String {
    "gemini-4-neon-high".into()
}

fn default_ai_effort() -> String {
    "medium".into()
}

fn default_ai_history_limit() -> usize {
    20
}

fn default_ui_font() -> String {
    "default".into()
}

fn default_haptic_intensity() -> String {
    "medium".into()
}

pub fn default_popout_toolbar_actions() -> Vec<String> {
    vec![
        "create_group".into(),
        "groups_menu".into(),
        "detach_group".into(),
        "minimize_group".into(),
        "close_group".into(),
        "pick_window".into(),
        "group_editor".into(),
        "toggle_dock".into(),
        "pin".into(),
    ]
}

pub fn default_window_dock_actions() -> Vec<String> {
    vec![
        "create_group".into(),
        "pin_group".into(),
        "pick_window".into(),
        "group_editor".into(),
        "minimize_all".into(),
        "close_except_main".into(),
        "collapse".into(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct AiSkillDto {
    pub id: String,
    pub name: String,
    pub scope: String, // "all" | "today" | "inbox" | "projects" | "task" | "notes" | "habits" | "statistics" | "selected"
    pub prompt: String,
    pub icon: Option<String>,
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AiPrefsDto {
    #[serde(default = "default_ai_provider")]
    pub provider_kind: String, // "agy_cli" | "claude_code" | "desktop_relay" | "openai_compat" | "anthropic" | "gemini" | "ollama" | "custom_cli"
    #[serde(default = "default_ai_model")]
    pub model_id: String,
    #[serde(default = "default_ai_effort")]
    pub effort: String, // "low" | "medium" | "high" | "max"
    pub api_base_url: String,
    pub api_key: String,
    pub custom_cli_path: String,
    pub custom_cli_args: String,
    #[serde(default)]
    pub cli_proxy_url: Option<String>,
    #[serde(default = "default_true")]
    pub exclude_protected: bool,
    pub auto_approve_low_risk: bool,
    #[serde(default = "default_true")]
    pub sandbox_mode: bool,
    pub preferred_window_group_id: Option<String>,
    #[serde(default)]
    pub custom_system_prompt: String,
    #[serde(default = "default_true")]
    pub remote_relay_enabled: bool,
    #[serde(default = "default_true")]
    pub show_reasoning: bool,
    #[serde(default = "default_ai_history_limit")]
    pub history_limit: usize,
    #[serde(default)]
    pub custom_skills: Vec<AiSkillDto>,
}

impl Default for AiPrefsDto {
    fn default() -> Self {
        Self {
            provider_kind: default_ai_provider(),
            model_id: default_ai_model(),
            effort: default_ai_effort(),
            api_base_url: String::new(),
            api_key: String::new(),
            custom_cli_path: String::new(),
            custom_cli_args: String::new(),
            cli_proxy_url: None,
            exclude_protected: true,
            auto_approve_low_risk: false,
            sandbox_mode: true,
            preferred_window_group_id: None,
            custom_system_prompt: String::new(),
            remote_relay_enabled: true,
            show_reasoning: true,
            history_limit: default_ai_history_limit(),
            custom_skills: Vec::new(),
        }
    }
}

fn default_mobile_quick_ball_opacity() -> u8 {
    85
}

fn default_calendar_hour_height() -> u16 {
    56
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct CustomThemeProfileDto {
    pub id: String,
    pub name: String,
    pub base_theme: String,
    pub accent: Option<String>,
    pub background: Option<String>,
    pub foreground: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppPrefsDto {
    pub theme: String, // "plum" | "obsidian-neon" (Antigravity Neon)
    #[serde(default)]
    pub custom_accent: Option<String>,
    #[serde(default)]
    pub custom_background: Option<String>,
    #[serde(default)]
    pub custom_foreground: Option<String>,
    pub language: String, // "ru" | "en"
    pub app_icon: String, // "plum-glow" | "cobalt-gold" | "minimal-white" | "circle-classic" | "soft-glass" | "monochrome-ink"
    pub display_density: String, // "compact" | "comfortable"
    pub font_scale: String, // "normal" | "large"
    pub pinned_quick_actions: Vec<String>,
    pub smart_list_visibility: std::collections::BTreeMap<String, String>,
    #[serde(default = "default_sidebar_section_order")]
    pub sidebar_section_order: Vec<String>,
    #[serde(default = "default_detail_section_order")]
    pub detail_section_order: Vec<String>,
    #[serde(default = "default_detail_view_mode")]
    pub detail_view_mode: String, // "edit" | "read"
    #[serde(default = "default_true")]
    pub editor_show_line_numbers: bool,
    #[serde(default = "default_true")]
    pub show_window_dock: bool,
    #[serde(default = "default_window_dock_orientation")]
    pub window_dock_orientation: String, // "vertical" | "horizontal"
    #[serde(default = "default_true")]
    pub show_activity_log: bool,
    #[serde(default = "default_true")]
    pub editor_toolbar_open: bool,
    #[serde(default = "default_sync_interval_mode")]
    pub sync_interval_mode: String, // "manual_only" | "on_change" | "1m" | "5m" | "15m" | "30m"
    #[serde(default)]
    pub launch_at_startup: bool,
    #[serde(default)]
    pub start_minimized_to_tray: bool,
    #[serde(default)]
    pub app_lock_enabled: bool,
    #[serde(default)]
    pub mcp: McpPrefsDto,
    #[serde(default)]
    pub ai: AiPrefsDto,
    #[serde(default)]
    pub obsidian: ObsidianSyncPrefsDto,
    pub notifications: NotificationPrefsDto,
    pub defaults: DefaultTaskPrefsDto,
    pub enabled_modules: ModulePrefsDto,
    pub date_time: DateTimePrefsDto,
    pub smart_recognition: SmartRecogPrefsDto,
    pub auto_sync: bool,
    #[serde(default = "default_mobile_detail_style")]
    pub mobile_detail_style: String, // "page" | "dialog"
    #[serde(default)]
    pub mobile_swipes: MobileSwipePrefsDto,
    #[serde(default = "default_mobile_shortcuts")]
    pub mobile_shortcuts: Vec<String>,
    #[serde(default = "default_mobile_bottom_tabs")]
    pub mobile_bottom_tabs: Vec<String>,
    #[serde(default = "default_true")]
    pub mobile_quick_add_bar: bool,
    #[serde(default)]
    pub mobile_quick_ball: bool,
    #[serde(default = "default_true")]
    pub mobile_process_text: bool,
    #[serde(default)]
    pub mobile_ongoing_notif: bool,
    #[serde(default = "default_true")]
    pub mobile_bottom_nav_labels: bool,
    #[serde(default)]
    pub onboarding_completed: bool,
    #[serde(default)]
    pub custom_theme_profiles: Vec<CustomThemeProfileDto>,
    #[serde(default)]
    pub active_custom_profile_id: Option<String>,
    #[serde(default = "default_mobile_quick_ball_opacity")]
    pub mobile_quick_ball_opacity: u8,
    #[serde(default = "default_calendar_hour_height")]
    pub calendar_hour_height: u16,
    #[serde(default)]
    pub show_title_links: bool,
    #[serde(default = "default_ui_font")]
    pub ui_font: String, // "default" | "system" | "inter" | "google-sans"
    #[serde(default = "default_true")]
    pub cascade_parent_changes: bool,
    #[serde(default = "default_true")]
    pub haptic_enabled: bool,
    #[serde(default = "default_haptic_intensity")]
    pub haptic_intensity: String, // "off" | "light" | "medium" | "strong"
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub popout_hide_top_bar: bool,
    #[serde(default = "default_popout_toolbar_actions")]
    pub popout_toolbar_actions: Vec<String>,
    #[serde(default = "default_window_dock_actions")]
    pub window_dock_actions: Vec<String>,
    #[serde(default)]
    pub show_completed_global: bool,
    #[serde(default = "default_jedi_mode")]
    pub jedi_mode: String, // "off" | "calm_start" | "full" | "custom"
    #[serde(default = "default_jedi_must_today_limit")]
    pub jedi_must_today_limit: u32,
    #[serde(default = "default_true")]
    pub jedi_hide_parents_in_monkey_view: bool,
    #[serde(default = "default_true")]
    pub jedi_hide_sidebar_counts: bool,
    #[serde(default)]
    pub jedi_vacation_mode: bool,
    #[serde(default = "default_true")]
    pub jedi_quiet_alarms: bool,
    #[serde(default = "default_true")]
    pub jedi_hide_achievement_score: bool,
    #[serde(default)]
    pub jedi_migration_prompt_dismissed: bool,
    #[serde(default)]
    pub jedi_calendar_meetings_only: bool,
    #[serde(default)]
    pub jedi_ritual_morning_ping_enabled: bool,
    #[serde(default = "default_jedi_ritual_morning_time")]
    pub jedi_ritual_morning_time: String,
    #[serde(default)]
    pub jedi_ritual_evening_ping_enabled: bool,
    #[serde(default = "default_jedi_ritual_evening_time")]
    pub jedi_ritual_evening_time: String,
    #[serde(default)]
    pub jedi_ritual_weekly_ping_enabled: bool,
    #[serde(default)]
    pub jedi_ritual_weekly_day: u8, // 0 = Sunday .. 6 = Saturday
    #[serde(default = "default_jedi_ritual_weekly_time")]
    pub jedi_ritual_weekly_time: String,
    #[serde(default)]
    pub show_empty_section_counters: bool,
    #[serde(default = "default_true")]
    pub quick_add_presets_enabled: bool,
    #[serde(default = "default_quick_add_date_presets")]
    pub quick_add_date_presets: Vec<String>,
}

fn default_jedi_ritual_morning_time() -> String {
    "09:00".to_string()
}

fn default_jedi_ritual_evening_time() -> String {
    "20:30".to_string()
}

fn default_jedi_ritual_weekly_time() -> String {
    "19:00".to_string()
}

impl Default for AppPrefsDto {
    fn default() -> Self {
        let mut vis = std::collections::BTreeMap::new();
        for (k, v) in [
            ("all_open", "hide"),
            ("today", "show"),
            ("tomorrow", "show"),
            ("next7_days", "hide"),
            ("inbox", "show"),
            ("notes", "show"),
            ("tags", "show"),
            ("completed", "hide"),
            ("cancelled", "show_if_nonempty"),
            ("trash", "show"),
        ] {
            vis.insert(k.to_string(), v.to_string());
        }
        Self {
            theme: "obsidian-neon".into(),
            custom_accent: None,
            custom_background: None,
            custom_foreground: None,
            language: "ru".into(),
            app_icon: "plum-glow".into(),
            display_density: "compact".into(),
            font_scale: "normal".into(),
            pinned_quick_actions: vec![
                "due_today".into(),
                "priority_high".into(),
                "pin".into(),
                "move".into(),
                "focus".into(),
            ],
            smart_list_visibility: vis,
            sidebar_section_order: default_sidebar_section_order(),
            detail_section_order: default_detail_section_order(),
            detail_view_mode: default_detail_view_mode(),
            editor_show_line_numbers: true,
            show_window_dock: true,
            window_dock_orientation: default_window_dock_orientation(),
            show_activity_log: true,
            editor_toolbar_open: true,
            sync_interval_mode: default_sync_interval_mode(),
            launch_at_startup: false,
            start_minimized_to_tray: false,
            app_lock_enabled: false,
            mcp: McpPrefsDto::default(),
            ai: AiPrefsDto::default(),
            obsidian: ObsidianSyncPrefsDto::default(),
            notifications: NotificationPrefsDto::default(),
            defaults: DefaultTaskPrefsDto::default(),
            enabled_modules: ModulePrefsDto::default(),
            date_time: DateTimePrefsDto::default(),
            smart_recognition: SmartRecogPrefsDto::default(),
            auto_sync: true,
            mobile_detail_style: default_mobile_detail_style(),
            mobile_swipes: MobileSwipePrefsDto::default(),
            mobile_shortcuts: default_mobile_shortcuts(),
            mobile_bottom_tabs: default_mobile_bottom_tabs(),
            mobile_quick_add_bar: true,
            mobile_quick_ball: false,
            mobile_process_text: true,
            mobile_ongoing_notif: false,
            mobile_bottom_nav_labels: true,
            onboarding_completed: false,
            custom_theme_profiles: Vec::new(),
            active_custom_profile_id: None,
            mobile_quick_ball_opacity: default_mobile_quick_ball_opacity(),
            calendar_hour_height: default_calendar_hour_height(),
            show_title_links: false,
            ui_font: default_ui_font(),
            cascade_parent_changes: true,
            haptic_enabled: true,
            haptic_intensity: default_haptic_intensity(),
            auto_check_updates: true,
            popout_hide_top_bar: false,
            popout_toolbar_actions: default_popout_toolbar_actions(),
            window_dock_actions: default_window_dock_actions(),
            show_completed_global: false,
            jedi_mode: default_jedi_mode(),
            jedi_must_today_limit: default_jedi_must_today_limit(),
            jedi_hide_parents_in_monkey_view: true,
            jedi_hide_sidebar_counts: true,
            jedi_vacation_mode: false,
            jedi_quiet_alarms: true,
            jedi_hide_achievement_score: true,
            jedi_migration_prompt_dismissed: false,
            jedi_calendar_meetings_only: false,
            jedi_ritual_morning_ping_enabled: false,
            jedi_ritual_morning_time: default_jedi_ritual_morning_time(),
            jedi_ritual_evening_ping_enabled: false,
            jedi_ritual_evening_time: default_jedi_ritual_evening_time(),
            jedi_ritual_weekly_ping_enabled: false,
            jedi_ritual_weekly_day: 0,
            jedi_ritual_weekly_time: default_jedi_ritual_weekly_time(),
            show_empty_section_counters: false,
            quick_add_presets_enabled: true,
            quick_add_date_presets: default_quick_add_date_presets(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskTemplateDto {
    pub id: String,
    pub title: String,
    pub content: Option<String>,
    pub priority: String,
    pub tags: Vec<String>,
    pub checklist: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomFilterDto {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub list_uids: Vec<String>,
    pub tags: Vec<String>,
    pub priorities: Vec<String>,
    pub date_scope: String, // "any" | "today" | "overdue" | "next7" | "nodate"
    pub only_with_attachments: bool,
    pub kind: String, // "all" | "task" | "note"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemActivityDto {
    pub id: i64,
    pub item_uid: String,
    pub action: String,
    pub detail: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedSearchQuery {
    pub query: String,
    pub include_completed: bool,
    pub list_uid: Option<String>,
    pub tag: Option<String>,
    pub priority: Option<String>,
    pub has_attachments: bool,
    pub date_scope: Option<String>,
    pub limit: usize,
}

impl Default for AdvancedSearchQuery {
    fn default() -> Self {
        Self {
            query: String::new(),
            include_completed: true,
            list_uid: None,
            tag: None,
            priority: None,
            has_attachments: false,
            date_scope: None,
            limit: 50,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationConnectionDto {
    pub id: String,
    pub provider: String, // "google_calendar" | "outlook_calendar" | "google_two_way" | "gmail"
    pub account_label: String,
    pub mode: String, // "ics" | "oauth"
    pub ics_url: Option<String>,
    pub client_id: Option<String>,
    pub has_secret: bool,
    pub has_tokens: bool,
    pub sync_list_uid: Option<String>,
    pub default_tags: Vec<String>,
    pub gmail_label: Option<String>,
    pub enabled: bool,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalCalendarEventDto {
    pub id: String,
    pub connection_id: String,
    pub provider: String,
    pub external_uid: String,
    pub title: String,
    pub start_at: String,
    pub end_at: Option<String>,
    pub all_day: bool,
    pub location: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGroupMemberDto {
    pub kind: String, // "ticklite" | "external"
    pub target_kind: Option<String>,
    pub target_id: Option<String>,
    pub title: String,
    pub hwnd: Option<isize>,
    pub exe_name: Option<String>,
    pub exe_path: Option<String>,
    pub class_name: Option<String>,
    #[serde(default)]
    pub explorer_path: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub always_on_top: bool,
}

impl Default for WindowGroupMemberDto {
    fn default() -> Self {
        Self {
            kind: "ticklite".into(),
            target_kind: None,
            target_id: None,
            title: String::new(),
            hwnd: None,
            exe_name: None,
            exe_path: None,
            class_name: None,
            explorer_path: None,
            x: 80,
            y: 80,
            width: 900,
            height: 680,
            maximized: false,
            always_on_top: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGroupDto {
    pub id: String,
    pub name: String,
    pub hotkey: String,
    pub sort_order: i64,
    pub windows: Vec<WindowGroupMemberDto>,
    pub created_at: String,
    pub updated_at: String,
}

impl Default for WindowGroupDto {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            hotkey: String::new(),
            sort_order: 0,
            windows: Vec::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowGroupStatusDto {
    pub id: String,
    pub state: String, // "empty" | "active" | "hidden" | "closed"
    pub open_count: usize,
    pub total_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopWindowInfoDto {
    pub kind: String, // "ticklite" | "external"
    pub label: Option<String>,
    pub target_kind: Option<String>,
    pub target_id: Option<String>,
    pub hwnd: isize,
    pub exe_name: String,
    pub exe_path: String,
    pub class_name: String,
    #[serde(default)]
    pub explorer_path: Option<String>,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    #[serde(default)]
    pub is_minimized: bool,
    pub always_on_top: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TelegramEventsDto {
    pub pomo_start: bool,
    pub pomo_end: bool,
    pub break_start: bool,
    pub break_end: bool,
    pub pomo_stop: bool,
    pub stopwatch_end: bool,
    pub task_reminder: bool,
}

impl Default for TelegramEventsDto {
    fn default() -> Self {
        Self {
            pomo_start: true,
            pomo_end: true,
            break_start: true,
            break_end: true,
            pomo_stop: false,
            stopwatch_end: false,
            task_reminder: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TelegramPrefsDto {
    pub enabled: bool,
    pub bot_token: String,
    pub chat_id: String,
    pub proxy_fallback_url: String,
    pub quiet_hours_enabled: bool,
    pub quiet_start: String,
    pub quiet_end: String,
    pub events: TelegramEventsDto,
    pub format_preset: String, // "concise" | "detailed" | "minimal" | "custom"
    pub per_event_templates: bool,
    pub template: String,
    pub event_templates: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub jedi_morning_anchor_enabled: bool,
    #[serde(default = "default_jedi_morning_time")]
    pub jedi_morning_time: String,
    #[serde(default)]
    pub jedi_evening_crowbar_enabled: bool,
    #[serde(default = "default_jedi_evening_time")]
    pub jedi_evening_time: String,
    #[serde(default)]
    pub jedi_inbound_polling_enabled: bool,
}

fn default_jedi_morning_time() -> String {
    "08:30".into()
}

fn default_jedi_evening_time() -> String {
    "21:00".into()
}

impl Default for TelegramPrefsDto {
    fn default() -> Self {
        Self {
            enabled: false,
            bot_token: String::new(),
            chat_id: String::new(),
            proxy_fallback_url: String::new(),
            quiet_hours_enabled: false,
            quiet_start: "23:00".into(),
            quiet_end: "08:00".into(),
            events: TelegramEventsDto::default(),
            format_preset: "concise".into(),
            per_event_templates: false,
            template: "{emoji} TickLite: {event} ({duration})\n📌 {task}".into(),
            event_templates: std::collections::BTreeMap::new(),
            jedi_morning_anchor_enabled: false,
            jedi_morning_time: default_jedi_morning_time(),
            jedi_evening_crowbar_enabled: false,
            jedi_evening_time: default_jedi_evening_time(),
            jedi_inbound_polling_enabled: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelegramSendResultDto {
    pub ok: bool,
    pub route: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BulkItemActionDto {
    pub uids: Vec<String>,
    pub action: String, // "set_due" | "move_list" | "set_priority" | "add_tag" | "remove_tag" | "complete" | "reopen" | "cancel" | "trash"
    pub due_at: Option<String>,
    pub all_day: Option<bool>,
    pub list_uid: Option<String>,
    pub priority: Option<String>,
    pub tag: Option<String>,
}

impl Default for BulkItemActionDto {
    fn default() -> Self {
        Self {
            uids: Vec::new(),
            action: String::new(),
            due_at: None,
            all_day: None,
            list_uid: None,
            priority: None,
            tag: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SettingsBundleDto {
    pub format: String,
    pub schema_version: u32,
    pub app_version: String,
    pub exported_at: String,
    pub includes_secrets: bool,
    pub sections: std::collections::BTreeMap<String, serde_json::Value>,
}

impl Default for SettingsBundleDto {
    fn default() -> Self {
        Self {
            format: "ticklite-settings".into(),
            schema_version: 1,
            app_version: env!("CARGO_PKG_VERSION").into(),
            exported_at: String::new(),
            includes_secrets: false,
            sections: std::collections::BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SettingsImportReportDto {
    pub schema_version: u32,
    pub app_version: Option<String>,
    pub applied_sections: Vec<String>,
    pub ignored_sections: Vec<String>,
    pub ignored_keys: Vec<String>,
    pub secrets_detected: bool,
    pub secrets_applied: bool,
    pub counts: std::collections::BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct McpStatusDto {
    pub running: bool,
    pub endpoint_url: String,
    pub allow_write: bool,
    pub require_auth: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RuntimePathsDto {
    pub db_path: String,
    pub cli_exe_path: String,
    pub data_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiModelDto {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub supports_effort: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiModelsDiscoveryDto {
    pub agy_detected: bool,
    pub agy_path: Option<String>,
    pub claude_detected: bool,
    pub claude_path: Option<String>,
    pub provider_kind: String,
    pub models: Vec<AiModelDto>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiProposalOpDto {
    pub op: String,
    pub uid: Option<String>,
    pub habit_uid: Option<String>,
    #[serde(default)]
    pub item_uids: Vec<String>,
    pub kind: Option<String>, // "task" | "note"
    pub title: Option<String>,
    pub name: Option<String>,
    pub content: Option<String>,
    pub desc: Option<String>,
    pub description: Option<String>,
    pub note: Option<String>,
    pub list_uid: Option<String>,
    pub list_name: Option<String>,
    pub section_uid: Option<String>,
    pub section_name: Option<String>,
    pub parent_uid: Option<String>,
    pub priority: Option<String>,
    pub pinned: Option<bool>,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub clear_due: Option<bool>,
    pub all_day: Option<bool>,
    pub repeat_rrule: Option<String>,
    pub clear_repeat: Option<bool>,
    pub reminders: Option<Vec<String>>,
    pub reminder_times: Option<Vec<String>>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub checklist: Vec<String>,
    pub checklist_mode: Option<String>, // "append" | "replace"
    pub color: Option<String>,
    pub goal: Option<f64>,
    pub goal_value: Option<f64>,
    pub unit: Option<String>,
    pub goal_unit: Option<String>,
    pub target_days: Option<i64>,
    pub archived: Option<bool>,
    pub day_key: Option<String>,
    pub status: Option<String>,
    pub value: Option<f64>,
    pub pomo_minutes: Option<u32>,
    pub short_break_minutes: Option<u32>,
    pub long_break_minutes: Option<u32>,
    pub long_break_interval: Option<u32>,
    pub daily_goal: Option<u32>,
    pub auto_start_break: Option<bool>,
    pub auto_start_pomo: Option<bool>,
    pub pink_noise_enabled: Option<bool>,
    pub date_scope: Option<String>,
    pub reason: Option<String>,
    pub jedi_box: Option<String>,
    pub is_green: Option<bool>,
    pub is_project: Option<bool>,
    pub defer_until: Option<i64>,
    pub mark_rephrased: Option<bool>,
    pub list_role: Option<String>,
    pub smart_list_visibility: Option<String>,
    pub is_work_scope: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiChangeSetDto {
    pub summary: String,
    pub reasoning: Option<String>,
    #[serde(default)]
    pub advisory_markdown: Option<String>,
    #[serde(default)]
    pub insights: Vec<String>,
    #[serde(default)]
    pub follow_ups: Vec<String>,
    #[serde(default)]
    pub ops: Vec<AiProposalOpDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiDiffOpDto {
    pub index: usize,
    pub op: String,
    pub target_uid: Option<String>,
    pub target_title: String,
    pub risk: String, // "low" | "medium" | "blocked"
    pub allowed: bool,
    pub block_reason: Option<String>,
    pub before: String,
    pub after: String,
    #[serde(default)]
    pub changed_fields: Vec<String>,
    #[serde(default)]
    pub detail_lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiDiffPreviewDto {
    pub summary: String,
    pub reasoning: Option<String>,
    #[serde(default)]
    pub advisory_markdown: Option<String>,
    #[serde(default)]
    pub insights: Vec<String>,
    #[serde(default)]
    pub follow_ups: Vec<String>,
    pub ops: Vec<AiDiffOpDto>,
    pub allowed_count: usize,
    pub blocked_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiProposalResponseDto {
    pub run_id: String,
    pub provider: String,
    pub model_id: String,
    pub session_id: Option<String>,
    pub changeset: AiChangeSetDto,
    pub diff: AiDiffPreviewDto,
    pub raw_output: String,
    #[serde(default)]
    pub est_input_tokens: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiRunRecordDto {
    pub id: String,
    pub provider: String,
    pub model_id: String,
    pub session_id: Option<String>,
    pub prompt: String,
    pub summary: String,
    pub status: String, // "proposed" | "applied" | "rolled_back" | "failed" | "blocked"
    pub ops_applied: usize,
    pub ops_blocked: usize,
    pub can_rollback: bool,
    pub created_at: String,
    pub rolled_back_at: Option<String>,
    #[serde(default)]
    pub diff: Option<AiDiffPreviewDto>,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub scope_id: Option<String>,
    #[serde(default)]
    pub changeset: Option<AiChangeSetDto>,
    #[serde(default)]
    pub est_input_tokens: usize,
    #[serde(default)]
    pub source_device: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiApplyResultDto {
    pub run_id: String,
    pub status: String,
    pub applied_count: usize,
    pub blocked_count: usize,
    pub affected_uids: Vec<String>,
    pub can_rollback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ListSaveInputDto {
    pub uid: Option<String>,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub kind: String,                  // "task" | "note"
    pub view_mode: Option<String>,     // "list" | "kanban" | "timeline"
    pub folder_name: Option<String>,
    pub smart_list_visibility: String, // "all" | "hide"
    #[serde(default = "default_list_role")]
    pub list_role: String, // "standard" | "incubator" | "waiting" | "people_agenda"
    #[serde(default)]
    pub is_work_scope: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HabitSaveInputDto {
    pub uid: Option<String>,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub section_name: Option<String>,
    pub habit_type: Option<String>,
    pub goal: f64,
    pub step: f64,
    pub unit: Option<String>,
    pub repeat_rrule: Option<String>,
    pub start_date: Option<String>,
    pub target_days: Option<i64>,
    pub reminders: Vec<String>,
    pub encouragement: Option<String>,
    pub auto_journal: bool,
    #[serde(default = "default_jedi_kind")]
    pub jedi_kind: String, // "practice" | "vaccine" | "indicator"
    #[serde(default = "default_input_mode")]
    pub input_mode: String, // "boolean" | "scale_1_10" | "number"
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HabitJournalEntryDto {
    pub uid: String,
    pub habit_uid: String,
    pub stamp: i64,
    pub mood: Option<String>,
    pub note: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HabitMonthDayDto {
    pub stamp: i64,
    pub date: String,
    pub day: u32,
    pub value: f64,
    pub goal: f64,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FocusImportSummaryDto {
    pub imported: usize,
    pub skipped_duplicates: usize,
    pub total_minutes_imported: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsReportDto {
    pub id: String,
    pub period_key: String,
    pub scope: String,
    pub title: String,
    pub summary_json: String,
    pub markdown: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsTrendPoint {
    pub key: String,
    pub label: String,
    pub completed: i64,
    pub created: i64,
    pub rate_pct: f64,
    pub pomo_count: i64,
    pub focus_minutes: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsBreakdownRow {
    pub uid: String,
    pub label: String,
    pub color: Option<String>,
    pub value: i64,
    pub share_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsHeatmapCell {
    pub date: String,
    pub focus_minutes: i64,
    pub pomo_count: i64,
    pub tasks_completed: i64,
    pub habits_done: i64,
    pub level: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsHourlyBucket {
    pub hour: u32,
    pub label: String,
    pub focus_minutes: i64,
    pub pomo_count: i64,
    pub tasks_completed: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsOverdueTaskRow {
    pub uid: String,
    pub title: String,
    pub list_name: Option<String>,
    pub due_at: String,
    pub days_overdue: i64,
    pub priority: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsOverviewDto {
    pub total_items_all_time: i64,
    pub total_completed_all_time: i64,
    pub lists_count: i64,
    pub days_active: i64,
    pub achievement_score: i64,
    pub period_completed: i64,
    pub prev_period_completed: i64,
    pub period_completion_rate_pct: f64,
    pub prev_period_completion_rate_pct: f64,
    pub period_pomo_count: i64,
    pub prev_period_pomo_count: i64,
    pub period_focus_minutes: i64,
    pub prev_period_focus_minutes: i64,
    pub today_completed: i64,
    pub yesterday_completed: i64,
    pub today_pomo: i64,
    pub yesterday_pomo: i64,
    pub today_focus_minutes: i64,
    pub yesterday_focus_minutes: i64,
    pub total_pomo_all_time: i64,
    pub total_focus_minutes_all_time: i64,
    pub trends: Vec<StatsTrendPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsTaskSectionDto {
    pub completed: i64,
    pub completed_delta: i64,
    pub completion_rate_pct: f64,
    pub rate_delta_pct: f64,
    pub open_total: i64,
    pub cancelled: i64,
    pub on_time: i64,
    pub overdue_completed: i64,
    pub undated_completed: i64,
    pub current_overdue_open: i64,
    pub median_lead_hours: f64,
    pub by_list: Vec<StatsBreakdownRow>,
    pub by_tag: Vec<StatsBreakdownRow>,
    pub by_priority: Vec<StatsBreakdownRow>,
    pub by_weekday: Vec<StatsBreakdownRow>,
    pub longest_overdue: Vec<StatsOverdueTaskRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsFocusSectionDto {
    pub daily_goal_pomo: u32,
    pub today_pomo: i64,
    pub today_minutes: i64,
    pub period_pomo: i64,
    pub period_minutes: i64,
    pub avg_daily_minutes: i64,
    pub has_session_logs: bool,
    pub filtered_anomalies_count: i64,
    pub filtered_anomalies_minutes: i64,
    pub by_list: Vec<StatsBreakdownRow>,
    pub by_task: Vec<StatsBreakdownRow>,
    pub by_tag: Vec<StatsBreakdownRow>,
    pub hourly_profile: Vec<StatsHourlyBucket>,
    pub yearly_heatmap: Vec<StatsHeatmapCell>,
    pub recent_logs: Vec<FocusLogEntryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsHabitRowDto {
    pub uid: String,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub status: String,
    pub current_streak: i64,
    pub best_streak: i64,
    pub period_checkins: i64,
    pub total_checkins: i64,
    pub completion_rate_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsHabitSectionDto {
    pub active_count: i64,
    pub period_total_checkins: i64,
    pub overall_rate_pct: f64,
    pub habits: Vec<StatsHabitRowDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsDayTaskDto {
    pub uid: String,
    pub title: String,
    pub list_uid: String,
    pub list_name: Option<String>,
    pub list_color: Option<String>,
    pub priority: String,
    pub status: String,
    pub completed_at: Option<String>,
    pub due_at: Option<String>,
    pub time_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsDaySessionDto {
    pub id: String,
    pub item_uid: Option<String>,
    pub item_title: Option<String>,
    pub list_name: Option<String>,
    pub list_color: Option<String>,
    pub started_at: String,
    pub ended_at: String,
    pub start_label: String,
    pub end_label: String,
    pub duration_min: i64,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsDayHabitDto {
    pub uid: String,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub value: f64,
    pub goal: f64,
    pub unit: Option<String>,
    pub done: bool,
    pub current_streak: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsDayHourDto {
    pub hour: u32,
    pub label: String,
    pub focus_minutes: i64,
    pub pomo_count: i64,
    pub tasks_completed: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsDayDetailDto {
    pub date: String,
    pub completed_count: i64,
    pub planned_open_count: i64,
    pub overdue_count: i64,
    pub focus_minutes: i64,
    pub pomo_count: i64,
    pub daily_goal_pomo: u32,
    pub avg_7d_completed: f64,
    pub avg_7d_focus_minutes: f64,
    pub prev_day_completed: i64,
    pub prev_day_focus_minutes: i64,
    pub habits_done: i64,
    pub habits_total: i64,
    pub day_score: i64,
    pub peak_hour: Option<u32>,
    pub peak_hour_minutes: i64,
    pub hourly: Vec<StatsDayHourDto>,
    pub completed_tasks: Vec<StatsDayTaskDto>,
    pub planned_tasks: Vec<StatsDayTaskDto>,
    pub focus_sessions: Vec<StatsDaySessionDto>,
    pub habits: Vec<StatsDayHabitDto>,
    pub by_list_focus: Vec<StatsBreakdownRow>,
    pub by_list_tasks: Vec<StatsBreakdownRow>,
    pub by_priority_tasks: Vec<StatsBreakdownRow>,
    pub last_7_days: Vec<StatsTrendPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsWeekDayDto {
    pub date: String,
    pub label: String,
    pub weekday_idx: u32,
    pub completed: i64,
    pub planned: i64,
    pub focus_minutes: i64,
    pub pomo_count: i64,
    pub habits_done: i64,
    pub habits_total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsWeekHabitRowDto {
    pub uid: String,
    pub name: String,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub days: Vec<bool>,
    pub done_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsWeekDetailDto {
    pub days: Vec<StatsWeekDayDto>,
    pub best_day_label: Option<String>,
    pub best_day_completed: i64,
    pub worst_day_label: Option<String>,
    pub worst_day_completed: i64,
    pub prev_week_completed: i64,
    pub prev_week_focus_minutes: i64,
    pub habits_grid: Vec<StatsWeekHabitRowDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsMonthWeekBucketDto {
    pub label: String,
    pub from_date: String,
    pub to_date: String,
    pub completed: i64,
    pub focus_minutes: i64,
    pub pomo_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsMonthDetailDto {
    pub weeks: Vec<StatsMonthWeekBucketDto>,
    pub calendar_cells: Vec<StatsHeatmapCell>,
    pub prev_month_completed: i64,
    pub prev_month_focus_minutes: i64,
    pub active_days: i64,
    pub total_days: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsYearMonthBucketDto {
    pub month_key: String,
    pub label: String,
    pub completed: i64,
    pub focus_minutes: i64,
    pub pomo_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsYearDetailDto {
    pub months: Vec<StatsYearMonthBucketDto>,
    pub best_month_label: Option<String>,
    pub best_month_completed: i64,
    pub best_streak_days: i64,
    pub active_days: i64,
    pub top_lists: Vec<StatsBreakdownRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatisticsBundleDto {
    pub period: String,
    pub from_date: String,
    pub to_date: String,
    pub generated_at: String,
    pub overview: StatsOverviewDto,
    pub tasks: StatsTaskSectionDto,
    pub focus: StatsFocusSectionDto,
    pub habits: StatsHabitSectionDto,
    #[serde(default)]
    pub day_detail: Option<StatsDayDetailDto>,
    #[serde(default)]
    pub week_detail: Option<StatsWeekDetailDto>,
    #[serde(default)]
    pub month_detail: Option<StatsMonthDetailDto>,
    #[serde(default)]
    pub year_detail: Option<StatsYearDetailDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppUpdateInfoDto {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_name: String,
    pub release_notes: String,
    pub published_at: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size_bytes: u64,
    pub expected_sha256: Option<String>,
    pub platform_variant: String, // "windows-nsis" | "windows-portable" | "android-apk" | "other"
    pub checked_at: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct DemoModeStatusDto {
    pub active: bool,
    pub db_path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediDailyReflectionDto {
    pub day_key: String,
    pub gratitude_yesterday: String,
    pub morning_freshness: Option<i32>,
    pub subjective_minute_sec: Option<f64>,
    pub inbox_zero_reached: bool,
    pub no_list_day: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediAgeProfileDto {
    pub d0_3: i64,
    pub d4_7: i64,
    pub d8_30: i64,
    pub d30_plus: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediInboxDaysDto {
    pub count: i64,
    pub linear: i64,
    pub taguchi: i64,
    pub last_inbox_zero_day: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediNetDelta7dDto {
    pub created_7d: i64,
    pub completed_7d: i64,
    pub cancelled_7d: i64,
    pub net_delta: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediPruneCandidateDto {
    pub uid: String,
    pub title: String,
    pub list_name: Option<String>,
    pub parent_uid: Option<String>,
    pub age_days: i64,
    pub is_green: bool,
    pub priority: String,
    pub jedi_box: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediCompletedTodayItemDto {
    pub uid: String,
    pub title: String,
    pub completed_at: Option<String>,
    pub is_green: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediMetricsDto {
    pub median_30d: f64,
    pub active_days_count: usize,
    pub task_days: i64,
    pub must_today_count: i64,
    pub can_week_count: i64,
    pub tails_count: i64,
    pub later_count: i64,
    pub active_projects_count: i64,
    pub completed_today_count: i64,
    pub green_completed_today_count: i64,
    pub completed_today_items: Vec<JediCompletedTodayItemDto>,
    pub backlog_age_profile: JediAgeProfileDto,
    pub inbox_days: JediInboxDaysDto,
    pub net_delta_7d: JediNetDelta7dDto,
    pub oldest_prune_candidates: Vec<JediPruneCandidateDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediTodayAnchorTaskDto {
    pub id: String,
    pub title: String,
    pub is_green: bool,
    pub priority: String,
    pub age_days: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediTodayAnchorDto {
    pub is_no_list_day: bool,
    pub must_today_count: i64,
    pub historical_median: f64,
    pub tasks: Vec<JediTodayAnchorTaskDto>,
    pub formatted_anchor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediPracticeItemDto {
    pub id: String,
    pub level: u8,
    pub kind: String,
    pub input_mode: String,
    pub title: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediLibraryDto {
    pub practices: Vec<JediPracticeItemDto>,
    pub daily_thoughts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediMigrationHintDto {
    pub has_suggestions: bool,
    pub incubator_list_uids: Vec<String>,
    pub waiting_list_uids: Vec<String>,
    pub people_list_uids: Vec<String>,
    pub green_tag_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediMigrationApplyResultDto {
    pub updated_lists: usize,
    pub updated_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct JediTimerSnapshotDto {
    pub kind: String,
    pub item_uid: Option<String>,
    pub item_title: Option<String>,
    pub running: bool,
    pub remaining_secs: u32,
    pub total_secs: u32,
    pub started_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PendingPomodoroSummaryDto {
    pub id: String,
    pub kind: String,
    pub item_uid: Option<String>,
    pub item_title: Option<String>,
    pub duration_secs: u32,
    pub completed_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GmailMailDaysDto {
    pub count: i64,
    pub linear_days: i64,
    pub taguchi_days: i64,
    pub fetched_at_ms: i64,
    pub truncated: bool,
    pub connected: bool,
    pub account_label: Option<String>,
    pub error: Option<String>,
}
