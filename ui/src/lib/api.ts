import { invoke as tauriInvoke } from "@tauri-apps/api/core";

const SECRET_KEY_RE = /token|secret|password|api_?key|pin|bearer/i;

function summarizeInvokeArgs(args?: Record<string, unknown>): string[] {
  if (!args) return [];
  return Object.keys(args).map((k) => (SECRET_KEY_RE.test(k) ? `${k}:[redacted]` : k));
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await tauriInvoke<T>(cmd, args);
  } catch (err) {
    const errMsg = err instanceof Error ? err.message : String(err);
    if (cmd !== "log_client_event" && typeof window !== "undefined") {
      tauriInvoke("log_client_event", {
        level: "error",
        event: "ipc_error",
        message: `${cmd}: ${errMsg}`,
        detail: {
          cmd,
          route: window.location.hash || window.location.pathname || "main",
          args_keys: summarizeInvokeArgs(args),
          error: errMsg,
        },
      }).catch(() => {});
    }
    throw err;
  }
}

export interface ListDto {
  uid: string;
  name: string;
  kind: string;
  icon?: string | null;
  color: string | null;
  view_mode: string | null;
  folder_name?: string | null;
  smart_list_visibility?: "all" | "hide" | string;
  archived: boolean;
  sort_order: string | null;
  open_count: number;
  ai_protected?: boolean;
  list_role?: "standard" | "incubator" | "waiting" | "people_agenda" | string;
  is_work_scope?: boolean;
}

export interface ListSaveInputDto {
  uid?: string | null;
  name: string;
  icon?: string | null;
  color?: string | null;
  kind: "task" | "note";
  view_mode?: "list" | "kanban" | "timeline" | null;
  folder_name?: string | null;
  smart_list_visibility: "all" | "hide";
  list_role?: "standard" | "incubator" | "waiting" | "people_agenda" | string;
  is_work_scope?: boolean;
}

export interface TagDto {
  uid: string;
  name: string;
  label: string;
  parent_uid: string | null;
  color: string | null;
  sort_order: string | null;
  open_count: number;
  pinned: boolean;
  ai_protected?: boolean;
}

export interface ChecklistItem {
  id: string;
  title: string;
  completed: boolean;
  sort_order: number;
  completed_at: string | null;
  reminder_at: string | null;
}

export interface AttachmentRef {
  id: string;
  ref_id: string | null;
  file_name: string | null;
  file_type: string;
  size_bytes: number | null;
  sha256: string | null;
  vault_rel_path: string | null;
  available: boolean;
}

export interface ItemSummaryDto {
  uid: string;
  kind: string;
  status: string;
  title: string;
  list_uid: string;
  list_name: string | null;
  section_uid: string | null;
  section_name: string | null;
  parent_uid: string | null;
  priority: string;
  pinned: boolean;
  tags: string[];
  start_at: string | null;
  due_at: string | null;
  all_day: boolean;
  timezone: string | null;
  repeat_rrule: string | null;
  checklist_total: number;
  checklist_done: number;
  subtask_total: number;
  subtask_done: number;
  subtask_active?: number;
  attachment_count: number;
  focus_sessions: number;
  sort_order: string | null;
  created_at: string | null;
  completed_at: string | null;
  ai_protected?: boolean;
  jedi_box?: "must_today" | "can_week" | "later" | string | null;
  is_green?: boolean;
  is_project?: boolean;
  defer_until?: number | null;
  last_rephrased_at?: number | null;
  repeat_mode?: "calendar" | "after_completion" | string;
  folder_uid?: string | null;
}

export interface NoteFolderDto {
  uid: string;
  list_uid: string;
  parent_uid: string | null;
  name: string;
  sort_order: string | null;
  created_at: string | null;
  updated_at: string | null;
  deleted_at?: string | null;
}

export interface NoteFolderPreviewDto {
  root_dir: string;
  folder_count: number;
  md_count: number;
  txt_count: number;
  pdf_count: number;
  skipped_count: number;
  total_bytes: number;
  sample_paths: string[];
}

export interface NoteImportSummaryDto {
  target_list_uid: string;
  folders_created: number;
  notes_created: number;
  notes_updated: number;
  pdfs_imported: number;
  skipped: number;
  errors: string[];
  created_uids: string[];
}

export interface ItemParentCrumbDto {
  uid: string;
  title: string;
  status: string;
}

export interface ItemDetailDto {
  uid: string;
  kind: string;
  status: string;
  title: string;
  desc: string | null;
  content: string | null;
  list_uid: string;
  list_name: string | null;
  section_uid: string | null;
  parent_uid: string | null;
  priority: string;
  pinned: boolean;
  tags: string[];
  start_at: string | null;
  due_at: string | null;
  all_day: boolean;
  timezone: string | null;
  repeat_rrule: string | null;
  reminders: string[];
  focus_sessions: number;
  sort_order: string | null;
  created_at: string | null;
  updated_at: string | null;
  completed_at: string | null;
  checklist: ChecklistItem[];
  attachments: AttachmentRef[];
  subtasks: ItemSummaryDto[];
  parent_chain?: ItemParentCrumbDto[];
  ai_protected?: boolean;
  ai_session_id?: string | null;
  jedi_box?: "must_today" | "can_week" | "later" | string | null;
  is_green?: boolean;
  is_project?: boolean;
  defer_until?: number | null;
  last_rephrased_at?: number | null;
  repeat_mode?: "calendar" | "after_completion" | string;
  folder_uid?: string | null;
}

export interface SidebarCountsDto {
  inbox: number;
  today: number;
  tomorrow: number;
  next_7_days: number;
  all_open: number;
  notes: number;
  later?: number;
  completed: number;
  cancelled: number;
  trash: number;
  lists: ListDto[];
  tags: TagDto[];
}

export interface SearchResultItem {
  uid: string;
  title: string;
  snippet: string;
  status: string;
  kind: string;
  list_uid: string;
  list_name: string | null;
  due_at: string | null;
  priority: string;
  pinned?: boolean;
  tags?: string[];
  parent_uid?: string | null;
  all_day?: boolean;
  completed_at?: string | null;
  created_at?: string | null;
  checklist_total?: number;
  checklist_done?: number;
  subtask_total?: number;
  subtask_done?: number;
  attachment_count?: number;
}

export interface FullBackupSummaryDto {
  format: string;
  db_size_bytes: number;
  blob_count: number;
  total_blob_bytes: number;
  archive_bytes: number;
  created_at: string;
}

export interface SearchResponseDto {
  items: SearchResultItem[];
  elapsed_ms: number;
}

export interface SearchHistoryEntryDto {
  id: number;
  query: string;
  used_at: string;
}

export interface ParsedQuickAdd {
  clean_title: string;
  due_at: string | null;
  all_day: boolean;
  priority: string;
  tags: string[];
  list_hint: string | null;
  repeat_rrule: string | null;
  matched_text: string | null;
}

export interface FocusConfig {
  pomo_minutes: number;
  short_break_minutes: number;
  long_break_minutes: number;
  long_break_interval: number;
  daily_goal: number;
  sounds_on: boolean;
  pomo_sound: string;
  break_sound?: string;
  mini_style?: "orb" | "bar" | "compact";
  auto_break: boolean;
  auto_pomo: boolean;
  sync_across_devices: boolean;
  pink_noise_auto?: boolean;
  pink_noise_pause_on_break?: boolean;
  pink_noise_volume?: number;
  pause_external_media_on_noise?: boolean;
  resume_external_media_on_break?: boolean;
}

export interface FocusSnapshot {
  mode: "pomodoro" | "stopwatch";
  phase: "idle" | "focus" | "short_break" | "long_break" | "stopwatch";
  running: boolean;
  elapsed_secs: number;
  target_secs: number;
  remaining_secs: number;
  completed_in_cycle: number;
  linked_item_uid: string | null;
  linked_item_title: string | null;
  segment_elapsed_secs?: number;
  session_uid?: string;
  segment_seq?: number;
  origin_device_id?: string | null;
  origin_device_name?: string | null;
  config: FocusConfig;
  total_sessions_all_time: number;
  total_minutes_all_time: number;
  today_sessions: number;
  today_minutes: number;
}

export interface FocusLogEntryDto {
  id: string;
  item_uid: string | null;
  item_title: string | null;
  started_at: string;
  ended_at: string;
  duration_sec: number;
  mode: string;
}

export interface HabitDayDto {
  date: string;
  stamp: number;
  done: boolean;
}

export interface HabitViewDto {
  uid: string;
  name: string;
  section_uid: string | null;
  section_name: string | null;
  goal: number;
  unit: string | null;
  repeat_rrule: string | null;
  total_checkins: number;
  status: string;
  checked_today: boolean;
  today_value: number;
  current_streak: number;
  last_7_days: HabitDayDto[];
  icon?: string | null;
  color?: string | null;
  start_date?: string | null;
  target_days?: number | null;
  encouragement?: string | null;
  auto_journal?: boolean;
  jedi_kind?: "practice" | "vaccine" | "indicator" | string;
  input_mode?: "boolean" | "scale_1_10" | "number" | string;
}

export interface HabitSaveInputDto {
  uid?: string | null;
  name: string;
  icon?: string | null;
  color?: string | null;
  section_name?: string | null;
  habit_type?: string | null;
  goal: number;
  step: number;
  unit?: string | null;
  repeat_rrule?: string | null;
  start_date?: string | null;
  target_days?: number | null;
  reminders: string[];
  encouragement?: string | null;
  auto_journal: boolean;
  jedi_kind?: "practice" | "vaccine" | "indicator" | string;
  input_mode?: "boolean" | "scale_1_10" | "number" | string;
}

export interface HabitJournalEntryDto {
  uid: string;
  habit_uid: string;
  stamp: number;
  mood: string | null;
  note: string;
  created_at: string;
  updated_at: string;
}

export interface HabitMonthDayDto {
  stamp: number;
  date: string;
  day: number;
  value: number;
  goal: number;
  done: boolean;
}

export interface HabitMonthDetailDto {
  habit: HabitViewDto;
  year: number;
  month: number;
  monthly_checkins: number;
  monthly_rate_pct: number;
  best_streak: number;
  monthly_volume: number;
  total_volume: number;
  days: HabitMonthDayDto[];
  journal: HabitJournalEntryDto[];
}

export interface FocusImportSummaryDto {
  imported: number;
  skipped_duplicates: number;
  total_minutes_imported: number;
}

export interface StatsReportDto {
  id: string;
  period_key: string;
  scope: string;
  title: string;
  summary_json: string;
  markdown: string;
  created_at: string;
}

export interface StatsTrendPoint {
  key: string;
  label: string;
  completed: number;
  created: number;
  rate_pct: number;
  pomo_count: number;
  focus_minutes: number;
}

export interface StatsBreakdownRow {
  uid: string;
  label: string;
  color: string | null;
  value: number;
  share_pct: number;
}

export interface StatsHourlyBucket {
  hour: number;
  label: string;
  focus_minutes: number;
  pomo_count: number;
  tasks_completed: number;
}

export interface StatsHeatmapCell {
  date: string;
  focus_minutes: number;
  pomo_count: number;
  tasks_completed: number;
  habits_done: number;
  level: number;
}

export interface StatsOverdueTaskRow {
  uid: string;
  title: string;
  list_name: string | null;
  due_at: string;
  days_overdue: number;
  priority: string;
}

export interface StatsOverviewDto {
  total_items_all_time: number;
  total_completed_all_time: number;
  lists_count: number;
  days_active: number;
  achievement_score: number;
  period_completed: number;
  prev_period_completed: number;
  period_completion_rate_pct: number;
  prev_period_completion_rate_pct: number;
  period_pomo_count: number;
  prev_period_pomo_count: number;
  period_focus_minutes: number;
  prev_period_focus_minutes: number;
  today_completed: number;
  yesterday_completed: number;
  today_pomo: number;
  yesterday_pomo: number;
  today_focus_minutes: number;
  yesterday_focus_minutes: number;
  total_pomo_all_time: number;
  total_focus_minutes_all_time: number;
  trends: StatsTrendPoint[];
}

export interface StatsTaskSectionDto {
  completed: number;
  completed_delta: number;
  completion_rate_pct: number;
  rate_delta_pct: number;
  open_total: number;
  cancelled: number;
  on_time: number;
  overdue_completed: number;
  undated_completed: number;
  current_overdue_open: number;
  median_lead_hours: number;
  by_list: StatsBreakdownRow[];
  by_tag: StatsBreakdownRow[];
  by_priority: StatsBreakdownRow[];
  by_weekday: StatsBreakdownRow[];
  longest_overdue: StatsOverdueTaskRow[];
}

export interface StatsFocusSectionDto {
  daily_goal_pomo: number;
  today_pomo: number;
  today_minutes: number;
  period_pomo: number;
  period_minutes: number;
  avg_daily_minutes: number;
  has_session_logs: boolean;
  filtered_anomalies_count: number;
  filtered_anomalies_minutes: number;
  by_list: StatsBreakdownRow[];
  by_task: StatsBreakdownRow[];
  by_tag: StatsBreakdownRow[];
  hourly_profile: StatsHourlyBucket[];
  yearly_heatmap: StatsHeatmapCell[];
  recent_logs: FocusLogEntryDto[];
}

export interface StatsHabitRowDto {
  uid: string;
  name: string;
  icon: string | null;
  color: string | null;
  status: string;
  current_streak: number;
  best_streak: number;
  period_checkins: number;
  total_checkins: number;
  completion_rate_pct: number;
}

export interface StatsHabitSectionDto {
  active_count: number;
  period_total_checkins: number;
  overall_rate_pct: number;
  habits: StatsHabitRowDto[];
}

export interface StatsDayTaskDto {
  uid: string;
  title: string;
  list_uid: string;
  list_name: string | null;
  list_color: string | null;
  priority: string;
  status: string;
  completed_at: string | null;
  due_at: string | null;
  time_label: string | null;
}

export interface StatsDaySessionDto {
  id: string;
  item_uid: string | null;
  item_title: string | null;
  list_name: string | null;
  list_color: string | null;
  started_at: string;
  ended_at: string;
  start_label: string;
  end_label: string;
  duration_min: number;
  mode: string;
}

export interface StatsDayHabitDto {
  uid: string;
  name: string;
  icon: string | null;
  color: string | null;
  value: number;
  goal: number;
  unit: string | null;
  done: boolean;
  current_streak: number;
}

export interface StatsDayHourDto {
  hour: number;
  label: string;
  focus_minutes: number;
  pomo_count: number;
  tasks_completed: number;
}

export interface StatsDayDetailDto {
  date: string;
  completed_count: number;
  planned_open_count: number;
  overdue_count: number;
  focus_minutes: number;
  pomo_count: number;
  daily_goal_pomo: number;
  avg_7d_completed: number;
  avg_7d_focus_minutes: number;
  prev_day_completed: number;
  prev_day_focus_minutes: number;
  habits_done: number;
  habits_total: number;
  day_score: number;
  peak_hour: number | null;
  peak_hour_minutes: number;
  hourly: StatsDayHourDto[];
  completed_tasks: StatsDayTaskDto[];
  planned_tasks: StatsDayTaskDto[];
  focus_sessions: StatsDaySessionDto[];
  habits: StatsDayHabitDto[];
  by_list_focus: StatsBreakdownRow[];
  by_list_tasks: StatsBreakdownRow[];
  by_priority_tasks: StatsBreakdownRow[];
  last_7_days: StatsTrendPoint[];
}

export interface StatsWeekDayDto {
  date: string;
  label: string;
  weekday_idx: number;
  completed: number;
  planned: number;
  focus_minutes: number;
  pomo_count: number;
  habits_done: number;
  habits_total: number;
}

export interface StatsWeekHabitRowDto {
  uid: string;
  name: string;
  icon: string | null;
  color: string | null;
  days: boolean[];
  done_count: number;
}

export interface StatsWeekDetailDto {
  days: StatsWeekDayDto[];
  best_day_label: string | null;
  best_day_completed: number;
  worst_day_label: string | null;
  worst_day_completed: number;
  prev_week_completed: number;
  prev_week_focus_minutes: number;
  habits_grid: StatsWeekHabitRowDto[];
}

export interface StatsMonthWeekBucketDto {
  label: string;
  from_date: string;
  to_date: string;
  completed: number;
  focus_minutes: number;
  pomo_count: number;
}

export interface StatsMonthDetailDto {
  weeks: StatsMonthWeekBucketDto[];
  calendar_cells: StatsHeatmapCell[];
  prev_month_completed: number;
  prev_month_focus_minutes: number;
  active_days: number;
  total_days: number;
}

export interface StatsYearMonthBucketDto {
  month_key: string;
  label: string;
  completed: number;
  focus_minutes: number;
  pomo_count: number;
}

export interface StatsYearDetailDto {
  months: StatsYearMonthBucketDto[];
  best_month_label: string | null;
  best_month_completed: number;
  best_streak_days: number;
  active_days: number;
  top_lists: StatsBreakdownRow[];
}

export interface AppUpdateInfoDto {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  release_name: string;
  release_notes: string;
  published_at: string;
  asset_name: string | null;
  asset_url: string | null;
  asset_size_bytes: number;
  expected_sha256: string | null;
  platform_variant: string;
  checked_at: string;
  error: string | null;
}

export interface DemoModeStatusDto {
  active: boolean;
  db_path: string;
}

export interface StatisticsBundleDto {
  period: string;
  from_date: string;
  to_date: string;
  generated_at: string;
  overview: StatsOverviewDto;
  tasks: StatsTaskSectionDto;
  focus: StatsFocusSectionDto;
  habits: StatsHabitSectionDto;
  day_detail?: StatsDayDetailDto | null;
  week_detail?: StatsWeekDetailDto | null;
  month_detail?: StatsMonthDetailDto | null;
  year_detail?: StatsYearDetailDto | null;
}

export interface DueReminderDto {
  id: number;
  item_uid: string;
  title: string;
  trigger_at: string;
  desc_preview?: string | null;
  list_name?: string | null;
  priority?: string;
  due_at?: string | null;
  checklist?: ChecklistItem[];
  subtasks?: ItemSummaryDto[];
}

export interface ViewPrefsDto {
  view_mode: "list" | "kanban";
  group_by: "none" | "list" | "date" | "priority" | "tag" | "section";
  sort_by: "default" | "date" | "priority" | "title" | "tag" | "created_at";
  sort_dir: "asc" | "desc";
  show_completed: boolean;
  show_details: boolean;
  show_subtasks: boolean;
  sort_subtasks?: boolean;
}

export interface DatePresetDto {
  id: string;
  label: string;
  kind: "day_offset" | "day_time" | "minute_offset";
  offset_days?: number | null;
  offset_minutes?: number | null;
  hour?: number | null;
  minute?: number | null;
  enabled: boolean;
}

export interface ImportSummary {
  lists: number;
  sections: number;
  tags: number;
  open_items: number;
  completed_items: number;
  trash_items: number;
  habit_sections: number;
  habits: number;
  habit_checkins: number;
  habit_journal?: number;
  focus_sessions?: number;
  task_templates?: number;
  custom_filters?: number;
  search_history?: number;
  total_entities: number;
  baseline_pomo_count: number;
  baseline_pomo_minutes: number;
  elapsed_ms: number;
  skipped_duplicates?: number;
  source_format?: string;
}

export interface SyncConfigDto {
  endpoint_url: string;
  device_id: string;
  has_token: boolean;
  last_pulled_seq: number;
  pending_ops: number;
  account_username?: string | null;
  account_label?: string | null;
  tenant_id?: string | null;
}

export interface AccountLoginResponseDto {
  token: string;
  tenant_id: string;
  username: string;
  label: string;
  quota_bytes: number;
}

export interface AccountMeResponseDto {
  tenant_id: string;
  username: string;
  label: string;
  quota_bytes: number;
  auth_kind: string;
}

export interface SyncRunReport {
  pushed_ops: number;
  pulled_ops: number;
  applied_ops: number;
  server_seq: number;
}

export interface SyncSnapshotStats {
  lists: number;
  sections: number;
  tags: number;
  items: number;
  checklist_items: number;
  habits: number;
  habit_checkins: number;
  focus_sessions: number;
  compressed_bytes: number;
  server_seq: number;
}

export type NotifQuickActionId =
  | "complete"
  | "snooze_15m"
  | "snooze_1h"
  | "snooze_3h"
  | "snooze_tomorrow"
  | "start_focus"
  | "wont_do";

export interface NotificationPrefsDto {
  mode: "smart" | "in_app" | "system" | "both" | "off";
  show_details: "always" | "unlocked" | "hide";
  ringtone: string;
  completion_sound: string;
  completion_sound_enabled?: boolean;
  volume: number;
  snooze_presets: number[];
  show_description?: boolean;
  show_checklist?: boolean;
  show_subtasks?: boolean;
  quick_actions?: NotifQuickActionId[];
  toast_auto_hide_secs?: number;
}

export type MobileSwipeActionId =
  | "none"
  | "due"
  | "tags"
  | "move"
  | "priority"
  | "complete"
  | "pin"
  | "focus"
  | "subtask"
  | "cancel"
  | "duplicate"
  | "delete";

export interface MobileSwipePrefsDto {
  left: MobileSwipeActionId[];
  right: MobileSwipeActionId[];
}

export type MobileShortcutId =
  | "quick_add"
  | "today"
  | "tomorrow"
  | "next7"
  | "inbox"
  | "all"
  | "focus"
  | "search";

export type MobileBottomTabId =
  | "tasks"
  | "calendar"
  | "pomodoro"
  | "habits"
  | "search"
  | "statistics";

export interface DefaultTaskPrefsDto {
  default_date: "none" | "today" | "tomorrow";
  date_format: "date" | "relative";
  duration_min: number;
  timed_reminder: "at_time" | "none" | "min_10" | "min_30";
  all_day_reminder: "none" | "morning_9";
  priority: "none" | "low" | "medium" | "high";
  default_tag: string | null;
  default_list_uid: string | null;
  insert_position: "top" | "bottom";
  overdue_position: "top" | "bottom" | "tails_collapsed";
  reminder_presets: string[];
  recent_custom_reminders?: string[];
  auto_complete_on_checklist_done?: "prompt" | "auto" | "off";
}

export interface ModulePrefsDto {
  calendar: boolean;
  pomodoro: boolean;
  habits: boolean;
  notes: boolean;
  ai_agent: boolean;
  statistics?: boolean;
}

export interface DateTimePrefsDto {
  time_format: "system" | "24h" | "12h";
  date_format: "dd.mm.yyyy" | "dd/mm/yyyy" | "mm/dd/yyyy" | "yyyy-mm-dd" | "system";
  start_of_week: "mon" | "sun";
  extra_calendar: "none" | "lunar";
  show_week_numbers: boolean;
  enable_timezone: boolean;
}

export interface McpPrefsDto {
  enabled: boolean;
  port: number;
  allow_write: boolean;
  bearer_token: string;
}

export type SyncIntervalMode = "manual_only" | "on_change" | "1m" | "5m" | "15m" | "30m";
export type DetailSectionId = "notes" | "checklist" | "subtasks";

export interface SmartRecogPrefsDto {
  parse_date: boolean;
  strip_date_text: boolean;
  parse_tags: boolean;
  strip_tag_text: boolean;
  parse_url_title: boolean;
}

export type AppIconId =
  | "plum-glow"
  | "cobalt-gold"
  | "minimal-white"
  | "circle-classic"
  | "soft-glass"
  | "monochrome-ink";

export const APP_ICONS: { id: AppIconId; labelRu: string; labelEn: string; path: string }[] = [
  { id: "plum-glow", labelRu: "Неон Обсидиан", labelEn: "Obsidian Neon", path: "/app-icons/plum-glow.png" },
  { id: "cobalt-gold", labelRu: "Кобальт и Золото", labelEn: "Cobalt & Gold", path: "/app-icons/cobalt-gold.png" },
  { id: "minimal-white", labelRu: "Светлый Минимал", labelEn: "Minimal Light", path: "/app-icons/minimal-white.png" },
  { id: "circle-classic", labelRu: "Классический Круг", labelEn: "Classic Circle", path: "/app-icons/circle-classic.png" },
  { id: "soft-glass", labelRu: "Мягкое Стекло", labelEn: "Soft Glass", path: "/app-icons/soft-glass.png" },
  { id: "monochrome-ink", labelRu: "Монохром", labelEn: "Monochrome Ink", path: "/app-icons/monochrome-ink.png" },
];

export type SmartListVisibility = "show" | "hide" | "show_if_nonempty";

export type SidebarSectionId = "smart" | "lists" | "filters" | "tags" | "window_groups";

export type AiProviderKind =
  | "agy_cli"
  | "claude_code"
  | "desktop_relay"
  | "openai_compat"
  | "anthropic"
  | "gemini"
  | "ollama"
  | "custom_cli";

export interface RemoteAiWorkerStatusDto {
  online: boolean;
  device_id: string | null;
  device_name: string | null;
  provider_kind: string | null;
  model_id: string | null;
  models_json: string | null;
  last_seen_ms: number | null;
}

export interface AiSkillDto {
  id: string;
  name: string;
  scope: string;
  prompt: string;
  icon?: string | null;
  sort_order: number;
}

export interface AiPrefsDto {
  provider_kind: AiProviderKind;
  model_id: string;
  effort: "low" | "medium" | "high" | "xhigh" | "max";
  api_base_url: string;
  api_key: string;
  custom_cli_path: string;
  custom_cli_args: string;
  cli_proxy_url?: string | null;
  exclude_protected: boolean;
  auto_approve_low_risk: boolean;
  sandbox_mode: boolean;
  preferred_window_group_id: string | null;
  custom_system_prompt?: string;
  remote_relay_enabled?: boolean;
  show_reasoning?: boolean;
  history_limit?: number;
  custom_skills?: AiSkillDto[];
}

export interface AiModelDto {
  id: string;
  label: string;
  provider: string;
  supports_effort: boolean;
}

function modelFamilyTier(modelId: string): number {
  const id = (modelId || "").trim().toLowerCase();
  const tokens = id.split(/[^a-z0-9]+/).filter(Boolean);
  const has = (w: string) => tokens.includes(w);
  if (id.includes("flash-lite") || id.includes("flash_lite") || has("nano") || (has("flash") && has("lite"))) return 10;
  if (has("flash") || has("mini") || has("haiku") || has("hydrogen")) return 20;
  if (has("helium")) return 30;
  if (has("carbon")) return 40;
  if (has("neon")) return 50;
  if (has("orchestrator")) return 90;
  if (has("opus")) return 80;
  if (has("sonnet") || has("pro") || id.includes("gpt-4o") || id.includes("gpt-4.1") || id.includes("gpt-5") || has("o3") || has("o4")) return 60;
  return 55;
}

function modelEffortTier(modelId: string): number {
  const id = (modelId || "").trim().toLowerCase();
  if (id.endsWith("-none")) return 0;
  if (id.endsWith("-low")) return 1;
  if (id.endsWith("-medium") || id.endsWith("-med")) return 2;
  if (id.endsWith("-xhigh")) return 4;
  if (id.endsWith("-high")) return 3;
  if (id.endsWith("-max")) return 5;
  return 2;
}

export function sortAiModels(models: AiModelDto[]): AiModelDto[] {
  return [...models].sort((a, b) => {
    const fa = modelFamilyTier(a.id) - modelFamilyTier(b.id);
    if (fa !== 0) return fa;
    const ea = modelEffortTier(a.id) - modelEffortTier(b.id);
    if (ea !== 0) return ea;
    return a.id.toLowerCase().localeCompare(b.id.toLowerCase());
  });
}

export interface AiModelsDiscoveryDto {
  agy_detected: boolean;
  agy_path: string | null;
  claude_detected?: boolean;
  claude_path?: string | null;
  provider_kind: string;
  models: AiModelDto[];
  warning: string | null;
}

export interface AiProposalOpDto {
  op: string;
  uid?: string | null;
  habit_uid?: string | null;
  item_uids?: string[];
  kind?: string | null;
  title?: string | null;
  name?: string | null;
  content?: string | null;
  desc?: string | null;
  description?: string | null;
  note?: string | null;
  list_uid?: string | null;
  list_name?: string | null;
  section_uid?: string | null;
  section_name?: string | null;
  parent_uid?: string | null;
  priority?: string | null;
  pinned?: boolean | null;
  start_at?: string | null;
  due_at?: string | null;
  clear_due?: boolean | null;
  all_day?: boolean | null;
  repeat_rrule?: string | null;
  clear_repeat?: boolean | null;
  reminders?: string[] | null;
  reminder_times?: string[] | null;
  tags: string[];
  checklist: string[];
  checklist_mode?: string | null;
  color?: string | null;
  goal?: number | null;
  goal_value?: number | null;
  unit?: string | null;
  goal_unit?: string | null;
  target_days?: number | null;
  archived?: boolean | null;
  day_key?: string | null;
  status?: string | null;
  value?: number | null;
  pomo_minutes?: number | null;
  short_break_minutes?: number | null;
  long_break_minutes?: number | null;
  long_break_interval?: number | null;
  daily_goal?: number | null;
  auto_start_break?: boolean | null;
  auto_start_pomo?: boolean | null;
  pink_noise_enabled?: boolean | null;
  reason?: string | null;
  jedi_box?: string | null;
  is_green?: boolean | null;
  is_project?: boolean | null;
  defer_until?: number | null;
  mark_rephrased?: boolean | null;
  list_role?: string | null;
  smart_list_visibility?: string | null;
  is_work_scope?: boolean | null;
  date_scope?: string | null;
}

export interface AiChangeSetDto {
  summary: string;
  reasoning?: string | null;
  advisory_markdown?: string | null;
  insights?: string[];
  follow_ups?: string[];
  ops: AiProposalOpDto[];
}

export interface AiDiffOpDto {
  index: number;
  op: string;
  target_uid: string | null;
  target_title: string;
  risk: "low" | "medium" | "blocked";
  allowed: boolean;
  block_reason: string | null;
  before: string;
  after: string;
  changed_fields: string[];
  detail_lines?: string[];
}

export interface AiDiffPreviewDto {
  summary: string;
  reasoning: string | null;
  advisory_markdown?: string | null;
  insights?: string[];
  follow_ups?: string[];
  ops: AiDiffOpDto[];
  allowed_count: number;
  blocked_count: number;
}

export interface AiProposalResponseDto {
  run_id: string;
  provider: string;
  model_id: string;
  session_id: string | null;
  changeset: AiChangeSetDto;
  diff: AiDiffPreviewDto;
  raw_output: string;
  est_input_tokens?: number;
}

export interface AiRunRecordDto {
  id: string;
  provider: string;
  model_id: string;
  session_id: string | null;
  prompt: string;
  summary: string;
  status: string;
  ops_applied: number;
  ops_blocked: number;
  can_rollback: boolean;
  created_at: string;
  rolled_back_at: string | null;
  diff?: AiDiffPreviewDto | null;
  scope?: string;
  scope_id?: string | null;
  changeset?: AiChangeSetDto | null;
  est_input_tokens?: number;
  source_device?: string | null;
}

export interface AiApplyResultDto {
  run_id: string;
  status: string;
  applied_count: number;
  blocked_count: number;
  affected_uids: string[];
  can_rollback: boolean;
}

export interface ObsidianSyncPrefsDto {
  vault_dir: string;
  default_md_export_dir: string;
  bidirectional_enabled: boolean;
  auto_sync_enabled: boolean;
  include_completed: boolean;
  preserve_folder_hierarchy: boolean;
  copy_attachments: boolean;
}

export interface ObsidianSyncReportDto {
  pushed: number;
  pulled: number;
  created_from_obsidian: number;
  moved: number;
  removed: number;
  conflicts: number;
  unchanged: number;
  attachments_copied: number;
  vault_dir: string;
}

export interface VpsBlobQuotaDto {
  used_bytes: number;
  quota_bytes: number;
  blob_count: number;
  free_bytes: number;
  percent_used: number;
}

export interface CloudShareDto {
  token: string;
  item_uid: string;
  title: string;
  url: string;
  md_url: string;
  created_at: string;
  updated_at: string;
  expires_at: string | null;
}

export interface WindowPinResultDto {
  pinned: boolean;
  group_name: string | null;
  affected_count: number;
}

export interface PlatformCapabilitiesDto {
  platform: string;
  is_desktop: boolean;
  is_mobile: boolean;
  multi_window: boolean;
  window_groups: boolean;
  system_media_control: boolean;
  global_hotkeys: boolean;
  tray_daemon: boolean;
  local_cli_ai: boolean;
  local_mcp_server: boolean;
  cloud_http_ai: boolean;
  local_obsidian_fs: boolean;
  vps_sync: boolean;
  native_notifications: boolean;
  telegram_bot: boolean;
}

export interface SystemMediaSessionDto {
  app_id: string;
  app_label: string;
  title: string;
  artist: string;
  album: string;
  status: string;
  can_play: boolean;
  can_pause: boolean;
  can_next: boolean;
  can_previous: boolean;
  can_seek: boolean;
  position_secs: number;
  duration_secs: number;
  playback_rate?: number;
  snapshot_epoch_ms?: number;
  thumbnail_data_url: string | null;
  is_current: boolean;
}

export interface SystemMediaSnapshotDto {
  sessions: SystemMediaSessionDto[];
}

export interface ToastOverlayPayload {
  id: string;
  kind: "reminder" | "pomo_focus_done" | "pomo_break_done" | "pomo" | "info" | string;
  title: string;
  body: string;
  item_uid: string | null;
  reminder_id: number | null;
  created_at: string;
  sound_kind?: string | null;
  sound_volume?: number;
  play_sound?: boolean;
  desc_preview?: string | null;
  list_name?: string | null;
  priority?: string | null;
  due_at?: string | null;
  checklist?: ChecklistItem[];
  subtasks?: ItemSummaryDto[];
}

export interface CustomThemeProfileDto {
  id: string;
  name: string;
  base_theme: "plum" | "obsidian-neon" | string;
  accent?: string | null;
  background?: string | null;
  foreground?: string | null;
  created_at: string;
  updated_at: string;
}

export interface AppPrefsDto {
  theme: "plum" | "obsidian-neon";
  custom_accent?: string | null;
  custom_background?: string | null;
  custom_foreground?: string | null;
  language: "ru" | "en";
  app_icon: AppIconId;
  display_density: "compact" | "comfortable";
  font_scale: "normal" | "large";
  pinned_quick_actions: string[];
  smart_list_visibility: Record<string, SmartListVisibility>;
  sidebar_section_order: SidebarSectionId[];
  detail_section_order: DetailSectionId[];
  detail_view_mode: "edit" | "read";
  editor_show_line_numbers: boolean;
  show_window_dock: boolean;
  window_dock_orientation?: "vertical" | "horizontal";
  show_activity_log?: boolean;
  editor_toolbar_open?: boolean;
  sync_interval_mode: SyncIntervalMode;
  launch_at_startup: boolean;
  start_minimized_to_tray: boolean;
  app_lock_enabled: boolean;
  mcp: McpPrefsDto;
  ai: AiPrefsDto;
  obsidian: ObsidianSyncPrefsDto;
  notifications: NotificationPrefsDto;
  defaults: DefaultTaskPrefsDto;
  enabled_modules: ModulePrefsDto;
  date_time: DateTimePrefsDto;
  smart_recognition: SmartRecogPrefsDto;
  auto_sync: boolean;
  mobile_detail_style?: "page" | "dialog";
  mobile_swipes?: MobileSwipePrefsDto;
  mobile_shortcuts?: MobileShortcutId[];
  mobile_bottom_tabs?: MobileBottomTabId[];
  mobile_quick_add_bar?: boolean;
  mobile_quick_ball?: boolean;
  mobile_process_text?: boolean;
  mobile_ongoing_notif?: boolean;
  mobile_bottom_nav_labels?: boolean;
  onboarding_completed?: boolean;
  custom_theme_profiles?: CustomThemeProfileDto[];
  active_custom_profile_id?: string | null;
  mobile_quick_ball_opacity?: number;
  calendar_hour_height?: number;
  show_title_links?: boolean;
  ui_font?: "default" | "system" | "inter" | "google-sans";
  cascade_parent_changes?: boolean;
  haptic_enabled?: boolean;
  haptic_intensity?: "off" | "light" | "medium" | "strong";
  auto_check_updates?: boolean;
  popout_hide_top_bar?: boolean;
  popout_toolbar_actions?: string[];
  window_dock_actions?: string[];
  show_completed_global?: boolean;
  jedi_mode?: "off" | "calm_start" | "full" | "custom" | string;
  jedi_must_today_limit?: number;
  jedi_hide_parents_in_monkey_view?: boolean;
  jedi_hide_sidebar_counts?: boolean;
  jedi_vacation_mode?: boolean;
  jedi_quiet_alarms?: boolean;
  jedi_hide_achievement_score?: boolean;
  jedi_migration_prompt_dismissed?: boolean;
  jedi_calendar_meetings_only?: boolean;
  jedi_ritual_morning_ping_enabled?: boolean;
  jedi_ritual_morning_time?: string;
  jedi_ritual_evening_ping_enabled?: boolean;
  jedi_ritual_evening_time?: string;
  jedi_ritual_weekly_ping_enabled?: boolean;
  jedi_ritual_weekly_day?: number;
  jedi_ritual_weekly_time?: string;
  show_empty_section_counters?: boolean;
  quick_add_presets_enabled?: boolean;
  quick_add_date_presets?: string[];
}

export const DEFAULT_POPOUT_TOOLBAR_ACTIONS: string[] = [
  "create_group",
  "groups_menu",
  "detach_group",
  "minimize_group",
  "close_group",
  "pick_window",
  "group_editor",
  "toggle_dock",
  "pin",
];

export const DEFAULT_WINDOW_DOCK_ACTIONS: string[] = [
  "create_group",
  "pin_group",
  "pick_window",
  "group_editor",
  "minimize_all",
  "close_except_main",
  "collapse",
];

export interface TaskTemplateDto {
  id: string;
  title: string;
  content: string | null;
  priority: string;
  tags: string[];
  checklist: string[];
  created_at: string;
  updated_at: string;
}

export interface CustomFilterDto {
  id: string;
  name: string;
  color: string | null;
  list_uids: string[];
  tags: string[];
  priorities: string[];
  date_scope: "any" | "today" | "overdue" | "next7" | "nodate";
  only_with_attachments: boolean;
  kind: "all" | "task" | "note";
}

export interface ItemActivityDto {
  id: number;
  item_uid: string;
  action: string;
  detail: string | null;
  created_at: string;
}

export interface AdvancedSearchQuery {
  query: string;
  include_completed: boolean;
  list_uid: string | null;
  tag: string | null;
  priority: string | null;
  has_attachments: boolean;
  date_scope: string | null;
  limit: number;
}

export type IntegrationProvider =
  | "google_calendar"
  | "outlook_calendar"
  | "google_two_way"
  | "gmail";

export interface IntegrationConnectionDto {
  id: string;
  provider: IntegrationProvider;
  account_label: string;
  mode: "ics" | "oauth";
  ics_url: string | null;
  client_id: string | null;
  has_secret: boolean;
  has_tokens: boolean;
  sync_list_uid: string | null;
  default_tags: string[];
  gmail_label: string | null;
  enabled: boolean;
  last_sync_at: string | null;
  last_error: string | null;
}

export interface SaveIntegrationInput {
  id?: string | null;
  provider: IntegrationProvider;
  account_label: string;
  mode: "ics" | "oauth";
  ics_url?: string | null;
  client_id?: string | null;
  client_secret?: string | null;
  sync_list_uid?: string | null;
  default_tags?: string[];
  gmail_label?: string | null;
  enabled: boolean;
}

export interface ExternalCalendarEventDto {
  id: string;
  connection_id: string;
  provider: string;
  external_uid: string;
  title: string;
  start_at: string;
  end_at: string | null;
  all_day: boolean;
  location: string | null;
  color: string | null;
}

export interface WindowGroupMemberDto {
  kind: "ticklite" | "external";
  target_kind: string | null;
  target_id: string | null;
  title: string;
  hwnd: number | null;
  exe_name: string | null;
  exe_path: string | null;
  class_name: string | null;
  explorer_path?: string | null;
  x: number;
  y: number;
  width: number;
  height: number;
  maximized: boolean;
  is_minimized?: boolean;
  always_on_top: boolean;
}

export interface WindowGroupDto {
  id: string;
  name: string;
  hotkey: string;
  sort_order: number;
  windows: WindowGroupMemberDto[];
  created_at: string;
  updated_at: string;
}

export interface WindowGroupStatusDto {
  id: string;
  state: "empty" | "active" | "hidden" | "closed";
  open_count: number;
  total_count: number;
}

export interface DesktopWindowInfoDto {
  kind: "ticklite" | "external";
  label: string | null;
  target_kind: string | null;
  target_id: string | null;
  hwnd: number;
  exe_name: string;
  exe_path: string;
  class_name: string;
  explorer_path?: string | null;
  title: string;
  x: number;
  y: number;
  width: number;
  height: number;
  maximized: boolean;
  is_minimized?: boolean;
  always_on_top: boolean;
}

export interface TelegramEventsDto {
  pomo_start: boolean;
  pomo_end: boolean;
  break_start: boolean;
  break_end: boolean;
  pomo_stop: boolean;
  stopwatch_end: boolean;
  task_reminder: boolean;
}

export interface TelegramPrefsDto {
  enabled: boolean;
  bot_token: string;
  chat_id: string;
  proxy_fallback_url: string;
  quiet_hours_enabled: boolean;
  quiet_start: string;
  quiet_end: string;
  events: TelegramEventsDto;
  format_preset: "concise" | "detailed" | "minimal" | "custom";
  per_event_templates: boolean;
  template: string;
  event_templates: Record<string, string>;
  jedi_morning_anchor_enabled?: boolean;
  jedi_morning_time?: string;
  jedi_evening_crowbar_enabled?: boolean;
  jedi_evening_time?: string;
  jedi_inbound_polling_enabled?: boolean;
}

export interface TelegramSendResultDto {
  ok: boolean;
  route: string;
  error: string | null;
}

export interface BulkItemActionDto {
  uids: string[];
  action: "set_due" | "move_list" | "set_priority" | "add_tag" | "remove_tag" | "complete" | "reopen" | "cancel" | "trash";
  due_at?: string | null;
  all_day?: boolean | null;
  list_uid?: string | null;
  priority?: string | null;
  tag?: string | null;
}

export interface SettingsBundleDto {
  format: string;
  schema_version: number;
  app_version: string;
  exported_at: string;
  includes_secrets: boolean;
  sections: Record<string, unknown>;
}

export interface SettingsImportReportDto {
  schema_version: number;
  app_version: string | null;
  applied_sections: string[];
  ignored_sections: string[];
  ignored_keys: string[];
  secrets_detected: boolean;
  secrets_applied: boolean;
  counts: Record<string, number>;
}

export interface McpStatusDto {
  running: boolean;
  endpoint_url: string;
  allow_write: boolean;
  require_auth: boolean;
  last_error: string | null;
}

export interface RuntimePathsDto {
  db_path: string;
  cli_exe_path: string;
  data_dir: string;
}

export type SmartView =
  | { kind: "inbox" }
  | { kind: "today" }
  | { kind: "tomorrow" }
  | { kind: "next7_days" }
  | { kind: "all_open" }
  | { kind: "projects" }
  | { kind: "later" }
  | { kind: "notes" }
  | { kind: "completed" }
  | { kind: "cancelled" }
  | { kind: "trash" }
  | { kind: "list"; uid: string }
  | { kind: "tag"; uid: string }
  | { kind: "filter"; id: string };

export const isTauriRuntime = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function smartViewKey(v: SmartView): string {
  if (v.kind === "list" || v.kind === "tag") return `${v.kind}:${v.uid}`;
  if (v.kind === "filter") return `filter:${v.id}`;
  return v.kind;
}

export function defaultAppPrefs(): AppPrefsDto {
  return {
    theme: "obsidian-neon",
    custom_accent: null,
    custom_background: null,
    custom_foreground: null,
    language: "ru",
    app_icon: "plum-glow",
    display_density: "compact",
    font_scale: "normal",
    pinned_quick_actions: ["due_today", "priority_high", "pin", "move", "focus"],
    smart_list_visibility: {
      all_open: "hide",
      today: "show",
      tomorrow: "show",
      next7_days: "hide",
      inbox: "show",
      notes: "show",
      tags: "show",
      completed: "hide",
      cancelled: "show_if_nonempty",
      trash: "show",
    },
    sidebar_section_order: ["smart", "lists", "filters", "tags", "window_groups"],
    detail_section_order: ["notes", "checklist", "subtasks"],
    detail_view_mode: "edit",
    editor_show_line_numbers: true,
    show_window_dock: true,
    window_dock_orientation: "vertical",
    show_activity_log: true,
    editor_toolbar_open: true,
    sync_interval_mode: "on_change",
    launch_at_startup: false,
    start_minimized_to_tray: false,
    app_lock_enabled: false,
    mcp: {
      enabled: false,
      port: 38451,
      allow_write: false,
      bearer_token: "",
    },
    ai: {
      provider_kind: "agy_cli",
      model_id: "gemini-4-neon-high",
      effort: "medium",
      api_base_url: "",
      api_key: "",
      custom_cli_path: "",
      custom_cli_args: "",
      cli_proxy_url: null,
      exclude_protected: true,
      auto_approve_low_risk: false,
      sandbox_mode: true,
      preferred_window_group_id: null,
      custom_system_prompt: "",
      remote_relay_enabled: true,
      show_reasoning: true,
      history_limit: 20,
      custom_skills: [],
    },
    obsidian: {
      vault_dir: "",
      default_md_export_dir: "",
      bidirectional_enabled: true,
      auto_sync_enabled: false,
      include_completed: false,
      preserve_folder_hierarchy: true,
      copy_attachments: true,
    },
    notifications: {
      mode: "smart",
      show_details: "unlocked",
      ringtone: "default",
      completion_sound: "soft-bell",
      completion_sound_enabled: true,
      volume: 85,
      snooze_presets: [5, 15, 60, 180],
      show_description: true,
      show_checklist: true,
      show_subtasks: true,
      quick_actions: ["complete", "snooze_15m", "snooze_1h"],
      toast_auto_hide_secs: 0,
    },
    defaults: {
      default_date: "none",
      date_format: "date",
      duration_min: 10,
      timed_reminder: "at_time",
      all_day_reminder: "none",
      priority: "none",
      default_tag: null,
      default_list_uid: null,
      insert_position: "top",
      overdue_position: "top",
      reminder_presets: ["PT0S", "-PT10M", "-PT30M", "-PT1H", "-P1D", "-P2D", "-P7D"],
      recent_custom_reminders: [],
      auto_complete_on_checklist_done: "prompt",
    },
    enabled_modules: {
      calendar: true,
      pomodoro: true,
      habits: true,
      notes: true,
      ai_agent: true,
      statistics: true,
    },
    date_time: {
      time_format: "system",
      date_format: "dd.mm.yyyy",
      start_of_week: "mon",
      extra_calendar: "none",
      show_week_numbers: false,
      enable_timezone: false,
    },
    smart_recognition: {
      parse_date: true,
      strip_date_text: false,
      parse_tags: true,
      strip_tag_text: true,
      parse_url_title: true,
    },
    auto_sync: true,
    mobile_detail_style: "page",
    mobile_swipes: {
      left: ["tags", "none", "move"],
      right: ["due", "delete"],
    },
    mobile_shortcuts: ["quick_add", "today", "focus", "search"],
    mobile_bottom_tabs: ["tasks", "calendar", "pomodoro", "habits", "search"],
    mobile_quick_add_bar: true,
    mobile_quick_ball: false,
    mobile_process_text: true,
    mobile_ongoing_notif: false,
    mobile_bottom_nav_labels: true,
    onboarding_completed: false,
    custom_theme_profiles: [],
    active_custom_profile_id: null,
    mobile_quick_ball_opacity: 85,
    calendar_hour_height: 56,
    show_title_links: false,
    ui_font: "default",
    cascade_parent_changes: true,
    haptic_enabled: true,
    haptic_intensity: "medium",
    auto_check_updates: true,
    popout_hide_top_bar: false,
    popout_toolbar_actions: [...DEFAULT_POPOUT_TOOLBAR_ACTIONS],
    window_dock_actions: [...DEFAULT_WINDOW_DOCK_ACTIONS],
    show_completed_global: false,
    jedi_mode: "off",
    jedi_must_today_limit: 3,
    jedi_hide_parents_in_monkey_view: true,
    jedi_hide_sidebar_counts: true,
    jedi_vacation_mode: false,
    jedi_quiet_alarms: true,
    jedi_hide_achievement_score: true,
    jedi_migration_prompt_dismissed: false,
    jedi_calendar_meetings_only: false,
    jedi_ritual_morning_ping_enabled: false,
    jedi_ritual_morning_time: "09:00",
    jedi_ritual_evening_ping_enabled: false,
    jedi_ritual_evening_time: "20:30",
    jedi_ritual_weekly_ping_enabled: false,
    jedi_ritual_weekly_day: 0,
    jedi_ritual_weekly_time: "19:00",
    show_empty_section_counters: false,
    quick_add_presets_enabled: true,
    quick_add_date_presets: ["today", "evening", "tomorrow", "plus_7d"],
  };
}

// Realistic dirty-data fixture for browser Visual QA preview outside Tauri runtime
const todayIso = (() => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
})();
const last7Preview: HabitDayDto[] = Array.from({ length: 7 }, (_, i) => {
  const d = new Date();
  d.setDate(d.getDate() - (6 - i));
  const ymd = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const stamp = Number(ymd.replace(/-/g, ""));
  return { date: ymd, stamp, done: i === 4 || i === 6 };
});

const previewSidebar: SidebarCountsDto = {
  inbox: 12,
  today: 8,
  tomorrow: 3,
  next_7_days: 19,
  all_open: 48,
  notes: 14,
  completed: 342,
  cancelled: 2,
  trash: 6,
  lists: [
    { uid: "inbox-demo", name: "Входящие", kind: "task", color: null, view_mode: "list", archived: false, sort_order: "-9000", open_count: 12 },
    { uid: "list-work", name: "Работа и проекты", kind: "task", color: "#8A04ED", view_mode: "list", archived: false, sort_order: "-4000", open_count: 16 },
    { uid: "list-dev", name: "Разработка", kind: "task", color: "#38BDF8", view_mode: "list", archived: false, sort_order: "-3000", open_count: 11 },
    { uid: "list-health", name: "Здоровье и спорт", kind: "task", color: "#22C55E", view_mode: "list", archived: false, sort_order: "-2000", open_count: 9 },
    { uid: "list-notes", name: "Заметки", kind: "note", color: "#F59E0B", view_mode: "list", archived: false, sort_order: "-1000", open_count: 14 },
  ],
  tags: [
    { uid: "проект", name: "проект", label: "Проект", parent_uid: null, color: "#9B7ED9", sort_order: "50", open_count: 12, pinned: true },
    { uid: "неделя", name: "неделя", label: "Неделя", parent_uid: null, color: "#E06C75", sort_order: "52", open_count: 7, pinned: true },
    { uid: "фокус", name: "фокус", label: "Фокус", parent_uid: null, color: "#2EC4B6", sort_order: "55", open_count: 9, pinned: false },
    { uid: "релиз", name: "релиз", label: "Релиз", parent_uid: "проект", color: "#38BDF8", sort_order: "56", open_count: 5, pinned: false },
    { uid: "спорт", name: "спорт", label: "Спорт", parent_uid: null, color: "#22C55E", sort_order: "60", open_count: 6, pinned: false },
    { uid: "чтение", name: "чтение", label: "Чтение", parent_uid: null, color: "#F59E0B", sort_order: "62", open_count: 4, pinned: false },
  ],
};

const previewItems: ItemSummaryDto[] = [
  {
    uid: "demo-task-1",
    kind: "task",
    status: "open",
    title: "Подготовить квартальную дорожную карту продукта",
    list_uid: "list-work",
    list_name: "Работа и проекты",
    section_uid: null,
    section_name: null,
    parent_uid: null,
    priority: "high",
    pinned: true,
    tags: ["Проект", "Релиз"],
    start_at: `${todayIso}T09:00:00Z`,
    due_at: `${todayIso}T17:00:00Z`,
    all_day: false,
    timezone: "Europe/Moscow",
    repeat_rrule: null,
    checklist_total: 4,
    checklist_done: 2,
    subtask_total: 2,
    subtask_done: 1,
    attachment_count: 0,
    focus_sessions: 3,
    sort_order: "100",
    created_at: "2026-12-10T09:00:00Z",
    completed_at: null,
  },
  {
    uid: "demo-task-2",
    kind: "task",
    status: "open",
    title: "Утренняя пробежка 5 км и растяжка",
    list_uid: "list-health",
    list_name: "Здоровье и спорт",
    section_uid: null,
    section_name: null,
    parent_uid: null,
    priority: "medium",
    pinned: false,
    tags: ["Спорт"],
    start_at: `${todayIso}T06:00:00Z`,
    due_at: `${todayIso}T06:00:00Z`,
    all_day: true,
    timezone: "Europe/Moscow",
    repeat_rrule: "RRULE:FREQ=DAILY;INTERVAL=1",
    checklist_total: 2,
    checklist_done: 1,
    subtask_total: 0,
    subtask_done: 0,
    attachment_count: 0,
    focus_sessions: 1,
    sort_order: "200",
    created_at: "2026-12-12T09:00:00Z",
    completed_at: null,
  },
  {
    uid: "demo-task-3",
    kind: "task",
    status: "open",
    title: "Сверить макеты мобильной навигации и иконок",
    list_uid: "list-dev",
    list_name: "Разработка",
    section_uid: null,
    section_name: null,
    parent_uid: null,
    priority: "low",
    pinned: false,
    tags: ["Фокус"],
    start_at: `${todayIso}T14:00:00Z`,
    due_at: `${todayIso}T14:00:00Z`,
    all_day: false,
    timezone: "Europe/Moscow",
    repeat_rrule: null,
    checklist_total: 0,
    checklist_done: 0,
    subtask_total: 0,
    subtask_done: 0,
    attachment_count: 0,
    focus_sessions: 2,
    sort_order: "300",
    created_at: "2026-12-14T09:00:00Z",
    completed_at: null,
  },
];

const previewDetail: ItemDetailDto = {
  ...previewItems[0],
  desc: null,
  content: "## План на спринт\n\n- Согласовать приоритеты на ближайший квартал\n- Проверить готовность релизных чек-листов\n- Обновить документацию и презентацию команды",
  reminders: ["TRIGGER:PT0S", "TRIGGER:-PT30M"],
  created_at: "2026-12-10T09:00:00Z",
  updated_at: "2026-12-17T07:00:00Z",
  checklist: [
    { id: "c1", title: "Собрать предложения от команды", completed: true, sort_order: 0, completed_at: "2026-12-17T06:00:00Z", reminder_at: null },
    { id: "c2", title: "Оценить трудоёмкость ключевых задач", completed: true, sort_order: 512, completed_at: "2026-12-17T07:00:00Z", reminder_at: null },
    { id: "c3", title: "Согласовать сроки с руководством", completed: false, sort_order: 1024, completed_at: null, reminder_at: `${todayIso}T16:00:00Z` },
    { id: "c4", title: "Опубликовать итоговый план", completed: false, sort_order: 1536, completed_at: null, reminder_at: null },
  ],
  attachments: [],
  subtasks: [
    { ...previewItems[1], uid: "sub-1", title: "Подготовить сводку метрик", parent_uid: previewItems[0].uid, status: "completed", priority: "none" },
    { ...previewItems[1], uid: "sub-2", title: "Назначить ревью в календаре", parent_uid: previewItems[0].uid, status: "open", priority: "low" },
  ],
};

const defaultPresets: DatePresetDto[] = [
  { id: "today", label: "Сегодня", kind: "day_offset", offset_days: 0, hour: 0, minute: 0, enabled: true },
  { id: "tonight", label: "Сегодня на вечер (19:00)", kind: "day_time", offset_days: 0, hour: 19, minute: 0, enabled: true },
  { id: "tomorrow", label: "Завтра", kind: "day_offset", offset_days: 1, hour: 0, minute: 0, enabled: true },
  { id: "next_week", label: "На неделю вперёд (+7д)", kind: "day_offset", offset_days: 7, hour: 0, minute: 0, enabled: true },
  { id: "snooze_2h", label: "Отложить (+2 ч)", kind: "minute_offset", offset_minutes: 120, enabled: true },
];

function previewNlpParse(text: string): ParsedQuickAdd {
  const lower = text.toLowerCase();
  let due_at: string | null = null;
  let all_day = true;
  let matched_text: string | null = null;
  const now = new Date();
  if (/18\s+декабр[яь].*20:00/.test(lower)) {
    due_at = new Date(now.getFullYear(), 11, 18, 20, 0, 0).toISOString();
    all_day = false;
    matched_text = "18 декабря В 20:00";
  } else if (/\bсегодня\b/.test(lower)) {
    due_at = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 0, 0, 0).toISOString();
    matched_text = "сегодня";
  } else if (/\bзавтра\b/.test(lower)) {
    const t = new Date(now);
    t.setDate(t.getDate() + 1);
    t.setHours(0, 0, 0, 0);
    due_at = t.toISOString();
    matched_text = "завтра";
  }
  const prio = /!(high|3)/.test(lower) ? "high" : /!(med|medium|2)/.test(lower) ? "medium" : /!(low|1)/.test(lower) ? "low" : "none";
  const tags = Array.from(text.matchAll(/#([^\s.,;!?]+)/g)).map((m) => m[1]);
  return {
    clean_title: text,
    due_at,
    all_day,
    priority: prio,
    tags,
    list_hint: null,
    repeat_rrule: /ежедневно/.test(lower) ? "RRULE:FREQ=DAILY;INTERVAL=1" : null,
    matched_text,
  };
}

let previewPrefsCache: AppPrefsDto = {
  ...defaultAppPrefs(),
  onboarding_completed:
    typeof window !== "undefined" ? !window.location.search.includes("onboarding=1") : true,
};

let previewTemplatesCache: TaskTemplateDto[] = [
  {
    id: "tpl-weekly-review",
    title: "Еженедельный обзор",
    content: "## Итоги недели\n- Закрыть входящие\n- Сверить календарь на 7 дней",
    priority: "medium",
    tags: ["Недельный_бэклог"],
    checklist: ["Разобрать Входящие", "Обновить приоритеты", "Наметить 3 главные цели"],
    created_at: `${todayIso}T08:00:00Z`,
    updated_at: `${todayIso}T08:00:00Z`,
  },
  {
    id: "tpl-health-checkup",
    title: "Чек-лист анализов",
    content: "Контрольные показатели крови и витаминов",
    priority: "high",
    tags: ["БАДы", "Health"],
    checklist: ["Ферритин и ОАК", "Витамин D", "Загрузить PDF в вложения"],
    created_at: `${todayIso}T08:00:00Z`,
    updated_at: `${todayIso}T08:00:00Z`,
  },
];

let previewFiltersCache: CustomFilterDto[] = [
  {
    id: "flt-high-focus",
    name: "Высокий фокус",
    color: "#9A7CE0",
    list_uids: [],
    tags: [],
    priorities: ["high"],
    date_scope: "any",
    only_with_attachments: false,
    kind: "task",
  },
];

let previewAiRunsCache: AiRunRecordDto[] = [];

let previewIntegrationsCache: IntegrationConnectionDto[] = [
  {
    id: "int-gcal-demo",
    provider: "google_calendar",
    account_label: "Личный Google (ICS)",
    mode: "ics",
    ics_url: "https://calendar.google.com/calendar/ical/example/basic.ics",
    client_id: null,
    has_secret: false,
    has_tokens: false,
    sync_list_uid: null,
    default_tags: ["Календарь"],
    gmail_label: null,
    enabled: true,
    last_sync_at: `${todayIso}T09:15:00Z`,
    last_error: null,
  },
];

const previewExternalEvents: ExternalCalendarEventDto[] = [
  {
    id: "ext-1",
    connection_id: "int-gcal-demo",
    provider: "google_calendar",
    external_uid: "gcal-sync-1",
    title: "Google Cal · Архитектурное ревью",
    start_at: `${todayIso}T11:00:00Z`,
    end_at: `${todayIso}T12:00:00Z`,
    all_day: false,
    location: "Google Meet",
    color: "#9A7CE0",
  },
];

const previewDiagLogs: string[] = [
  JSON.stringify({
    ts: `${todayIso}T10:00:01Z`,
    level: "info",
    source: "rust",
    event: "startup",
    message: "TickLite desktop backend starting",
    pid: 4812,
    detail: { version: "0.7.1", custom_protocol: true, data_dir: "%LOCALAPPDATA%\\TickLite" },
  }),
  JSON.stringify({
    ts: `${todayIso}T10:00:02Z`,
    level: "info",
    source: "ui",
    event: "ui_mounted",
    message: "Frontend mounted cleanly",
    pid: 4812,
    detail: { href: "http://tauri.localhost/", tauri: true },
  }),
];

export interface QuickAddOptions {
  listUid?: string;
  sectionUid?: string | null;
  kind?: "task" | "note";
  dueAt?: string | null;
  allDay?: boolean;
  fallbackDueAt?: string | null;
  fallbackAllDay?: boolean;
  priority?: string;
  tags?: string[];
  repeatRrule?: string | null;
  reminders?: string[] | null;
  ignoreViewContext?: boolean;
  parentUid?: string | null;
  existingCreatedUid?: string | null;
}

let previewFocusCache: FocusSnapshot | null = null;

export const api = {
  async getSidebarCounts(): Promise<SidebarCountsDto> {
    if (!isTauriRuntime()) return previewSidebar;
    return invoke("get_sidebar_counts");
  },
  async querySmartView(
    view: SmartView,
    limit = 150,
    offset = 0,
    opts?: { includeCompleted?: boolean; sortBy?: string; sortDir?: string },
  ): Promise<ItemSummaryDto[]> {
    if (!isTauriRuntime()) return previewItems;
    return invoke("query_smart_view", {
      view,
      limit,
      offset,
      includeCompleted: opts?.includeCompleted ?? false,
      sortBy: opts?.sortBy ?? null,
      sortDir: opts?.sortDir ?? null,
    });
  },
  async getItemDetail(uid: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) {
      return uid === previewDetail.uid
        ? previewDetail
        : { ...previewDetail, ...(previewItems.find((i) => i.uid === uid) || {}), checklist: [], attachments: [], subtasks: [] };
    }
    return invoke("get_item_detail", { uid });
  },
  async quickAdd(text: string, opts: QuickAddOptions = {}): Promise<ItemDetailDto> {
    if (!isTauriRuntime()) {
      const p = previewNlpParse(text);
      return {
        ...previewDetail,
        uid: `prev-${Date.now()}`,
        title: p.clean_title,
        due_at: opts.dueAt ?? p.due_at,
        all_day: opts.allDay ?? p.all_day,
        priority: opts.priority ?? p.priority,
        tags: opts.tags ?? p.tags,
      };
    }
    return invoke("quick_add_item", {
      text,
      listUid: opts.listUid ?? null,
      sectionUid: opts.sectionUid ?? null,
      kind: opts.kind ?? null,
      dueAt: opts.dueAt ?? null,
      allDay: opts.allDay ?? null,
      fallbackDueAt: opts.fallbackDueAt ?? null,
      fallbackAllDay: opts.fallbackAllDay ?? null,
      priority: opts.priority ?? null,
      tags: opts.tags ?? null,
      repeatRrule: opts.repeatRrule ?? null,
      reminders: opts.reminders ?? null,
    });
  },
  async previewQuickAdd(text: string): Promise<ParsedQuickAdd> {
    if (!isTauriRuntime()) {
      return previewNlpParse(text);
    }
    return invoke("preview_quick_add", { text });
  },
  async upsertItem(input: Record<string, unknown>): Promise<ItemDetailDto> {
    if (!isTauriRuntime()) return { ...previewDetail, ...(input as Partial<ItemDetailDto>) };
    return invoke("upsert_item", { input });
  },
  async toggleComplete(uid: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("toggle_complete", { uid });
  },
  async toggleCompleteWithCascade(uid: string): Promise<[ItemDetailDto | null, string[]]> {
    if (!isTauriRuntime()) return [previewDetail, []];
    return invoke("toggle_complete_with_cascade", { uid });
  },
  async reopenItemsBatch(uids: string[]): Promise<number> {
    if (!isTauriRuntime()) return uids.length;
    return invoke("reopen_items_batch", { uids });
  },
  async getDemoModeStatus(): Promise<DemoModeStatusDto> {
    if (!isTauriRuntime()) return { active: false, db_path: "" };
    return invoke("get_demo_mode_status");
  },
  async toggleDemoMode(enable: boolean): Promise<DemoModeStatusDto> {
    if (!isTauriRuntime()) return { active: enable, db_path: enable ? "ticklite-demo.db" : "ticklite.db" };
    return invoke("toggle_demo_mode", { enable });
  },
  async resetDemoMode(): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("reset_demo_mode");
  },
  async checkAppUpdate(): Promise<AppUpdateInfoDto> {
    if (!isTauriRuntime()) {
      return {
        current_version: "0.7.1",
        latest_version: "0.7.1",
        update_available: false,
        release_url: "https://github.com/0xAgentive/TickLite/releases",
        release_name: "v0.7.1",
        release_notes: "",
        published_at: "",
        asset_name: null,
        asset_url: null,
        asset_size_bytes: 0,
        expected_sha256: null,
        platform_variant: "windows-portable",
        checked_at: new Date().toISOString(),
        error: null,
      };
    }
    return invoke("check_app_update");
  },
  async downloadAndInstallUpdate(info: AppUpdateInfoDto): Promise<string> {
    if (!isTauriRuntime()) return "preview";
    return invoke("download_and_install_update", { info });
  },
  async moveToTrash(uid: string): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("move_to_trash", { uid });
  },
  async setItemStatus(uid: string, status: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, status };
    return invoke("set_item_status", { uid, status });
  },
  async setItemDue(uid: string, dueAt: string | null, allDay?: boolean): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, due_at: dueAt };
    return invoke("set_item_due", { uid, dueAt, allDay });
  },
  async toggleItemPin(uid: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, pinned: !previewDetail.pinned };
    return invoke("toggle_item_pin", { uid });
  },
  async moveItemToList(uid: string, listUid: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, list_uid: listUid };
    return invoke("move_item_to_list", { uid, listUid });
  },
  async reorderItem(
    uid: string,
    sortOrder: number,
    listUid?: string | null,
    parentUid?: string | null,
    updateParent = false,
  ): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("reorder_item", {
      uid,
      sortOrder: Math.round(sortOrder),
      listUid: listUid ?? null,
      parentUid: parentUid ?? null,
      updateParent,
    });
  },
  async setItemTags(uid: string, tags: string[]): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, tags };
    return invoke("set_item_tags", { uid, tags });
  },
  async convertItemKind(uid: string, kind: "task" | "note"): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, kind };
    return invoke("convert_item_kind", { uid, kind });
  },
  async createSubtask(parentUid: string, title: string): Promise<ItemDetailDto> {
    if (!isTauriRuntime()) return { ...previewDetail, uid: `sub-${Date.now()}`, title, parent_uid: parentUid };
    return invoke("create_subtask", { parentUid, title });
  },
  async linkParentItem(uid: string, parentUid: string | null): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, parent_uid: parentUid };
    return invoke("link_parent_item", { uid, parentUid });
  },
  async duplicateItem(uid: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return { ...previewDetail, uid: `dup-${Date.now()}`, title: `${previewDetail.title} (копия)` };
    return invoke("duplicate_item", { uid });
  },
  async attachFileToItem(itemUid: string, sourcePath: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("attach_file_to_item", { itemUid, sourcePath });
  },
  async attachClipboardImage(itemUid: string, fileName: string | null, base64Data: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("attach_clipboard_image", { itemUid, fileName, base64Data });
  },
  async attachClipboardFromOs(itemUid: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return null;
    return invoke("attach_clipboard_from_os", { itemUid });
  },
  async deleteAttachment(itemUid: string, attId: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("delete_attachment", { itemUid, attId });
  },
  async getAttachmentPreview(itemUid: string, attId: string): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    return invoke("get_attachment_preview", { itemUid, attId });
  },
  async toggleTagPin(uid: string): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("toggle_tag_pin", { uid });
  },
  async getViewPrefs(viewKey: string): Promise<ViewPrefsDto> {
    if (!isTauriRuntime()) {
      return {
        view_mode: "list",
        group_by: viewKey === "today" ? "list" : "none",
        sort_by: "default",
        sort_dir: "asc",
        show_completed: false,
        show_details: true,
        show_subtasks: true,
      };
    }
    return invoke("get_view_prefs", { viewKey });
  },
  async setViewPrefs(viewKey: string, prefs: ViewPrefsDto): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("set_view_prefs", { viewKey, prefs });
  },
  async getDatePresets(): Promise<DatePresetDto[]> {
    if (!isTauriRuntime()) return defaultPresets;
    return invoke("get_date_presets");
  },
  async saveDatePresets(presets: DatePresetDto[]): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("save_date_presets", { presets });
  },
  async getAppPrefs(): Promise<AppPrefsDto> {
    if (!isTauriRuntime()) return previewPrefsCache;
    return invoke("get_app_prefs");
  },
  async saveAppPrefs(prefs: AppPrefsDto): Promise<AppPrefsDto> {
    if (!isTauriRuntime()) {
      previewPrefsCache = prefs;
      return prefs;
    }
    return invoke("save_app_prefs", { prefs });
  },
  async snoozeReminder(reminderId: number, minutes: number): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("snooze_reminder", { reminderId, minutes });
  },
  async exportItemMarkdown(uid: string, outPath?: string): Promise<string> {
    if (!isTauriRuntime()) return `# ${previewDetail.title}\n\n${previewDetail.content ?? ""}`;
    return invoke("export_item_markdown", { uid, outPath: outPath ?? null });
  },
  async exportViewMarkdown(view: SmartView, title: string, outPath?: string): Promise<string> {
    if (!isTauriRuntime()) return `# ${title}\n\n- [ ] ${previewItems[0].title}\n`;
    return invoke("export_view_markdown", { view, title, outPath: outPath ?? null });
  },
  async toggleChecklistItem(itemUid: string, checklistId: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("toggle_checklist_item", { itemUid, checklistId });
  },
  async addChecklistItem(itemUid: string, title: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("add_checklist_item", { itemUid, title });
  },
  async deleteChecklistItem(itemUid: string, checklistId: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("delete_checklist_item", { itemUid, checklistId });
  },
  async updateChecklistItemTitle(itemUid: string, checklistId: string, title: string): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) {
      previewDetail.checklist = previewDetail.checklist.map((c) => (c.id === checklistId ? { ...c, title } : c));
      return { ...previewDetail };
    }
    return invoke("update_checklist_item_title", { itemUid, checklistId, title });
  },
  async reorderChecklistItems(itemUid: string, orderedIds: string[]): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) {
      const map = new Map(previewDetail.checklist.map((c) => [c.id, c]));
      const next = orderedIds.map((id, idx) => {
        const row = map.get(id);
        return row ? { ...row, sort_order: idx * 512 } : null;
      }).filter((x): x is ChecklistItem => Boolean(x));
      if (next.length > 0) previewDetail.checklist = next;
      return { ...previewDetail };
    }
    return invoke("reorder_checklist_items", { itemUid, orderedIds });
  },
  async searchFts(query: string, includeCompleted = true, limit = 40): Promise<SearchResponseDto> {
    if (!isTauriRuntime()) {
      return {
        items: previewItems
          .filter((i) => i.title.toLowerCase().includes(query.toLowerCase()))
          .map((i) => ({ ...i, snippet: "" })),
        elapsed_ms: 1.2,
      };
    }
    return invoke("search_fts", { query, includeCompleted, limit });
  },
  async getSearchHistory(limit = 15): Promise<SearchHistoryEntryDto[]> {
    if (!isTauriRuntime()) {
      return [
        { id: 1, query: "план недели", used_at: "2026-12-17T08:00:00Z" },
        { id: 2, query: "обзор", used_at: "2026-12-16T18:00:00Z" },
        { id: 3, query: "макеты", used_at: "2026-12-16T12:00:00Z" },
        { id: 4, query: "спорт", used_at: "2026-12-15T10:00:00Z" },
      ];
    }
    return invoke("get_search_history", { limit });
  },
  async addSearchHistory(query: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("add_search_history", { query });
  },
  async clearSearchHistory(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("clear_search_history");
  },
  async getFocusSnapshot(): Promise<FocusSnapshot> {
    if (!isTauriRuntime()) {
      if (!previewFocusCache) {
        previewFocusCache = {
          mode: "pomodoro",
          phase: "idle",
          running: false,
          elapsed_secs: 0,
          target_secs: 1500,
          remaining_secs: 1500,
          completed_in_cycle: 0,
          linked_item_uid: previewItems[0].uid,
          linked_item_title: previewItems[0].title,
          config: {
            pomo_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 10,
            long_break_interval: 10,
            daily_goal: 4,
            sounds_on: true,
            pomo_sound: "chime",
            break_sound: "bell",
            mini_style: "orb",
            auto_break: false,
            auto_pomo: false,
            sync_across_devices: false,
            pink_noise_auto: false,
            pink_noise_pause_on_break: true,
            pink_noise_volume: 45,
            pause_external_media_on_noise: true,
            resume_external_media_on_break: false,
          },
          total_sessions_all_time: 16373,
          total_minutes_all_time: 410691,
          today_sessions: 2,
          today_minutes: 50,
        };
      }
      return { ...previewFocusCache, config: { ...previewFocusCache.config } };
    }
    return invoke("get_focus_snapshot");
  },
  async focusAction(action: string, itemUid?: string, itemTitle?: string, deltaSecs?: number): Promise<FocusSnapshot> {
    if (!isTauriRuntime()) {
      const base = await this.getFocusSnapshot();
      if (action === "start_focus" && deltaSecs && deltaSecs >= 60) {
        previewFocusCache = {
          ...base,
          phase: "focus",
          running: true,
          target_secs: deltaSecs,
          remaining_secs: deltaSecs,
          elapsed_secs: 0,
          linked_item_uid: itemUid ?? base.linked_item_uid,
          linked_item_title: itemTitle ?? base.linked_item_title,
        };
        return { ...previewFocusCache, config: { ...previewFocusCache.config } };
      }
      return base;
    }
    return invoke("focus_action", { action, itemUid: itemUid ?? null, itemTitle: itemTitle ?? null, deltaSecs: deltaSecs ?? null });
  },
  async listFocusLog(limit = 100): Promise<FocusLogEntryDto[]> {
    if (!isTauriRuntime()) {
      return [
        { id: "fl1", item_uid: previewItems[0].uid, item_title: previewItems[0].title, started_at: `${todayIso}T15:02:00Z`, ended_at: `${todayIso}T15:27:00Z`, duration_sec: 1500, mode: "pomo" },
        { id: "fl2", item_uid: previewItems[1].uid, item_title: previewItems[1].title, started_at: `${todayIso}T12:10:00Z`, ended_at: `${todayIso}T12:25:00Z`, duration_sec: 900, mode: "pomo" },
      ];
    }
    return invoke("list_focus_log", { limit });
  },
  async addManualFocusRecord(itemUid: string | null, startedAt: string, endedAt: string, mode = "pomo"): Promise<FocusLogEntryDto> {
    if (!isTauriRuntime()) {
      return { id: "fl_new", item_uid: itemUid, item_title: "Ручная запись", started_at: startedAt, ended_at: endedAt, duration_sec: 1500, mode };
    }
    return invoke("add_manual_focus_record", { itemUid, startedAt, endedAt, mode });
  },
  async deleteFocusRecord(id: string): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("delete_focus_record", { id });
  },
  async updateFocusConfig(config: FocusConfig): Promise<FocusSnapshot> {
    if (!isTauriRuntime()) {
      const base = await this.getFocusSnapshot();
      const targetSecs = Math.max(1, config.pomo_minutes) * 60;
      previewFocusCache = {
        ...base,
        config,
        target_secs: base.phase === "idle" ? targetSecs : base.target_secs,
        remaining_secs: base.phase === "idle" ? targetSecs : base.remaining_secs,
      };
      return { ...previewFocusCache, config: { ...previewFocusCache.config } };
    }
    return invoke("update_focus_config", { config });
  },
  async queryCalendarRange(startEpochMs: number, endEpochMs: number, includeCompleted = true): Promise<ItemSummaryDto[]> {
    if (!isTauriRuntime()) return previewItems;
    return invoke("query_calendar_range", { startEpochMs, endEpochMs, includeCompleted });
  },
  async openPopoutWindow(
    targetKind: "item" | "view" | "pomo-mini" | "calendar" | "pomodoro" | "habits" | "window-group-editor",
    targetId: string,
    title: string,
    alwaysOnTop = false,
    spacious = false,
  ): Promise<string> {
    if (!isTauriRuntime()) return "preview";
    return invoke("open_popout_window", { targetKind, targetId, title, alwaysOnTop, spacious });
  },
  async updatePopoutTarget(label: string, targetKind: string, targetId: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("update_popout_target", { label, targetKind, targetId });
  },
  async windowControlAction(
    label: string,
    action: "minimize" | "toggle_maximize" | "close" | "focus",
  ): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    return invoke("window_control_action", { label, action });
  },
  async isWindowMaximized(label: string): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    return invoke("is_window_maximized", { label });
  },
  async getPlatformCapabilities(): Promise<PlatformCapabilitiesDto> {
    if (!isTauriRuntime()) {
      const isTouchMobile =
        typeof navigator !== "undefined" && /android|iphone|ipad|ipod/i.test(navigator.userAgent);
      return {
        platform: isTouchMobile ? "mobile-preview" : "windows",
        is_desktop: !isTouchMobile,
        is_mobile: isTouchMobile,
        multi_window: !isTouchMobile,
        window_groups: !isTouchMobile,
        system_media_control: !isTouchMobile,
        global_hotkeys: !isTouchMobile,
        tray_daemon: !isTouchMobile,
        local_cli_ai: !isTouchMobile,
        local_mcp_server: !isTouchMobile,
        cloud_http_ai: true,
        local_obsidian_fs: !isTouchMobile,
        vps_sync: true,
        native_notifications: true,
        telegram_bot: true,
      };
    }
    return invoke("get_platform_capabilities");
  },
  async toggleWindowPin(label: string, pinned: boolean): Promise<boolean> {
    if (!isTauriRuntime()) return pinned;
    return invoke("toggle_window_pin", { label, pinned });
  },
  async toggleWindowPinSmart(label: string, pinned: boolean): Promise<WindowPinResultDto> {
    if (!isTauriRuntime()) return { pinned, group_name: null, affected_count: 1 };
    return invoke("toggle_window_pin_smart", { label, pinned });
  },
  async pinWindowGroup(groupId: string, pinned: boolean): Promise<WindowPinResultDto> {
    if (!isTauriRuntime()) return { pinned, group_name: "Группа", affected_count: 1 };
    return invoke("pin_window_group", { groupId, pinned });
  },
  async showAndRecenterWindowDock(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("show_and_recenter_window_dock");
  },
  async exportItemToObsidian(uid: string): Promise<string> {
    if (!isTauriRuntime()) return `ObsidianVault/${uid}.md`;
    return invoke("export_item_to_obsidian", { uid });
  },
  async syncObsidianVaultNow(): Promise<ObsidianSyncReportDto> {
    if (!isTauriRuntime()) {
      return { pushed: 2, pulled: 1, created_from_obsidian: 0, moved: 0, removed: 0, conflicts: 0, unchanged: 4, attachments_copied: 0, vault_dir: "" };
    }
    return invoke("sync_obsidian_vault_now");
  },
  async getVpsBlobQuota(): Promise<VpsBlobQuotaDto> {
    if (!isTauriRuntime()) {
      return { used_bytes: 12 * 1024 * 1024, quota_bytes: 500 * 1024 * 1024, blob_count: 18, free_bytes: 488 * 1024 * 1024, percent_used: 2.4 };
    }
    return invoke("get_vps_blob_quota");
  },
  async shareItemMarkdownCloud(uid: string): Promise<CloudShareDto> {
    if (!isTauriRuntime()) {
      return {
        token: "previewtoken12345678",
        item_uid: uid,
        title: previewDetail.title,
        url: "https://sync.example.com/s/previewtoken12345678",
        md_url: "https://sync.example.com/s/previewtoken12345678.md",
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
        expires_at: null,
      };
    }
    return invoke("share_item_markdown_cloud", { uid });
  },
  async listCloudShares(): Promise<CloudShareDto[]> {
    if (!isTauriRuntime()) return [];
    return invoke("list_cloud_shares");
  },
  async revokeCloudShare(token: string): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("revoke_cloud_share", { token });
  },
  async testNotification(mode?: string): Promise<string> {
    if (!isTauriRuntime()) return "Тест уведомления (preview)";
    return invoke("test_notification", { mode: mode ?? null });
  },
  async takePendingToasts(): Promise<ToastOverlayPayload[]> {
    if (!isTauriRuntime()) return [];
    return invoke("take_pending_toasts");
  },
  async hideToastOverlay(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("hide_toast_overlay");
  },
  async showMainWindow(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("window_control_action", { label: "main", action: "focus" }).then(() => undefined).catch(() => undefined);
  },
  async drainNativePendingActions(): Promise<number> {
    if (!isTauriRuntime()) return 0;
    return invoke("drain_native_pending_actions");
  },
  async pickCustomRingtone(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    return invoke("pick_custom_ringtone");
  },
  async readCustomRingtoneDataUrl(soundId: string): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    return invoke("read_custom_ringtone_data_url", { soundId });
  },
  async getSystemMediaSnapshot(): Promise<SystemMediaSnapshotDto> {
    if (!isTauriRuntime()) {
      return {
        sessions: [
          {
            app_id: "YandexMusic",
            app_label: "Яндекс Музыка",
            title: "Dreamcatcher",
            artist: "Neon Nox",
            album: "Synths",
            status: "paused",
            can_play: true,
            can_pause: true,
            can_next: true,
            can_previous: true,
            can_seek: true,
            position_secs: 64,
            duration_secs: 218,
            thumbnail_data_url: null,
            is_current: true,
          },
        ],
      };
    }
    return invoke("get_system_media_snapshot");
  },
  async controlSystemMedia(appId: string | null, action: string, positionSecs?: number): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("control_system_media", { appId, action, positionSecs: positionSecs ?? null });
  },
  async pauseExternalMedia(): Promise<number> {
    if (!isTauriRuntime()) return 0;
    return invoke("pause_external_media");
  },
  async resumeExternalMedia(): Promise<number> {
    if (!isTauriRuntime()) return 0;
    return invoke("resume_external_media");
  },
  async listHabits(): Promise<HabitViewDto[]> {
    if (!isTauriRuntime()) {
      return previewHabitsCache;
    }
    return invoke("list_habits");
  },
  async toggleHabitToday(habitUid: string): Promise<HabitViewDto[]> {
    if (!isTauriRuntime()) {
      previewHabitsCache = previewHabitsCache.map((h) =>
        h.uid === habitUid ? { ...h, checked_today: !h.checked_today, total_checkins: h.total_checkins + (h.checked_today ? -1 : 1) } : h,
      );
      return previewHabitsCache;
    }
    return invoke("toggle_habit_today", { habitUid });
  },
  async toggleHabitDate(habitUid: string, stamp: number): Promise<HabitViewDto[]> {
    if (!isTauriRuntime()) return previewHabitsCache;
    return invoke("toggle_habit_date", { habitUid, stamp });
  },
  async setHabitCheckinValue(habitUid: string, stamp: number, value: number): Promise<HabitViewDto[]> {
    if (!isTauriRuntime()) {
      previewHabitsCache = previewHabitsCache.map((h) =>
        h.uid === habitUid
          ? {
              ...h,
              today_value: Math.max(0, value),
              checked_today: value >= h.goal,
              total_checkins: h.total_checkins + (value >= h.goal && !h.checked_today ? 1 : value < h.goal && h.checked_today ? -1 : 0),
            }
          : h,
      );
      return previewHabitsCache;
    }
    return invoke("set_habit_checkin_value", { habitUid, stamp, value });
  },
  async saveHabitFull(input: HabitSaveInputDto): Promise<HabitViewDto> {
    if (!isTauriRuntime()) {
      const uid = input.uid || `hab-${Date.now()}`;
      const saved: HabitViewDto = {
        uid,
        name: input.name,
        section_uid: null,
        section_name: input.section_name ?? "День",
        goal: input.goal,
        unit: input.unit ?? "раз",
        repeat_rrule: input.repeat_rrule ?? "RRULE:FREQ=DAILY",
        total_checkins: 0,
        status: "active",
        checked_today: false,
        today_value: 0,
        current_streak: 0,
        last_7_days: last7Preview,
        icon: input.icon ?? "✨",
        color: input.color ?? "#9A7CE0",
        start_date: input.start_date ?? todayIso,
        target_days: input.target_days ?? null,
        encouragement: input.encouragement ?? null,
        auto_journal: input.auto_journal,
      };
      previewHabitsCache = [saved, ...previewHabitsCache.filter((x) => x.uid !== uid)];
      return saved;
    }
    return invoke("save_habit_full", { input });
  },
  async archiveHabit(uid: string, archived: boolean): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewHabitsCache = previewHabitsCache.map((h) =>
        h.uid === uid ? { ...h, status: archived ? "archived" : "active" } : h,
      );
      return true;
    }
    return invoke("archive_habit", { uid, archived });
  },
  async deleteHabit(uid: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewHabitsCache = previewHabitsCache.filter((h) => h.uid !== uid);
      return true;
    }
    return invoke("delete_habit", { uid });
  },
  async getHabitMonthDetail(uid: string, year: number, month: number): Promise<HabitMonthDetailDto | null> {
    if (!isTauriRuntime()) {
      const h = previewHabitsCache.find((x) => x.uid === uid) ?? previewHabitsCache[0];
      if (!h) return null;
      const daysInMonth = new Date(year, month, 0).getDate();
      const days: HabitMonthDayDto[] = Array.from({ length: daysInMonth }, (_, i) => {
        const d = i + 1;
        const mm = String(month).padStart(2, "0");
        const dd = String(d).padStart(2, "0");
        const done = d % 2 === 1 && d <= new Date().getDate();
        return {
          stamp: Number(`${year}${mm}${dd}`),
          date: `${year}-${mm}-${dd}`,
          day: d,
          value: done ? h.goal : 0,
          goal: h.goal,
          done,
        };
      });
      return {
        habit: h,
        year,
        month,
        monthly_checkins: days.filter((d) => d.done).length,
        monthly_rate_pct: 64.5,
        best_streak: Math.max(h.current_streak, 12),
        monthly_volume: days.filter((d) => d.done).length * h.goal,
        total_volume: h.total_checkins * h.goal,
        days,
        journal: [
          {
            uid: "hj-1",
            habit_uid: h.uid,
            stamp: Number(todayIso.replace(/-/g, "")),
            mood: "great",
            note: "Уверенное выполнение в потоке без срывов",
            created_at: `${todayIso}T08:00:00Z`,
            updated_at: `${todayIso}T08:00:00Z`,
          },
        ],
      };
    }
    return invoke("get_habit_month_detail", { uid, year, month });
  },
  async upsertHabitJournal(habitUid: string, stamp: number, mood: string | null, note: string): Promise<HabitJournalEntryDto> {
    if (!isTauriRuntime()) {
      return {
        uid: `hj-${Date.now()}`,
        habit_uid: habitUid,
        stamp,
        mood,
        note,
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
      };
    }
    return invoke("upsert_habit_journal", { habitUid, stamp, mood, note });
  },
  async exportHabitMarkdown(uid: string, year: number, month: number, outPath?: string): Promise<string> {
    if (!isTauriRuntime()) {
      const h = previewHabitsCache.find((x) => x.uid === uid) ?? previewHabitsCache[0];
      return `# ${h?.icon ?? "✨"} ${h?.name ?? "Привычка"} (${year}-${String(month).padStart(2, "0")})\n`;
    }
    return invoke("export_habit_markdown", { uid, year, month, outPath: outPath ?? null });
  },
  async importPortableVault(ndjsonPath: string): Promise<ImportSummary> {
    return invoke("import_portable_vault", { ndjsonPath });
  },
  async exportPortableNdjson(outPath: string): Promise<number> {
    return invoke("export_portable_ndjson", { outPath });
  },
  async exportMarkdownVault(outDir: string): Promise<number> {
    return invoke("export_markdown_vault", { outDir });
  },
  async exportFullBackup(outPath: string): Promise<FullBackupSummaryDto> {
    if (!isTauriRuntime()) {
      return {
        format: "ticklite-full-backup-v1",
        db_size_bytes: 0,
        blob_count: 0,
        total_blob_bytes: 0,
        archive_bytes: 0,
        created_at: new Date().toISOString(),
      };
    }
    return invoke("export_full_backup", { outPath });
  },
  async restoreFullBackup(archivePath: string): Promise<FullBackupSummaryDto> {
    if (!isTauriRuntime()) {
      return {
        format: "ticklite-full-backup-v1",
        db_size_bytes: 0,
        blob_count: 0,
        total_blob_bytes: 0,
        archive_bytes: 0,
        created_at: new Date().toISOString(),
      };
    }
    return invoke("restore_full_backup", { archivePath });
  },
  async getSyncConfig(): Promise<SyncConfigDto> {
    if (!isTauriRuntime()) {
      return { endpoint_url: "https://sync.example.com", device_id: "win-preview", has_token: false, last_pulled_seq: 0, pending_ops: 0 };
    }
    return invoke("get_sync_config");
  },
  async getSyncPairingUri(): Promise<string> {
    if (!isTauriRuntime()) {
      return "ticklite://pair?e=https%3A%2F%2Fsync.example.com&t=demo-preview-token";
    }
    return invoke("get_sync_pairing_uri");
  },
  async saveSyncConfig(endpointUrl: string, bearerToken: string): Promise<SyncConfigDto> {
    if (!isTauriRuntime()) {
      return { endpoint_url: endpointUrl, device_id: "win-preview", has_token: Boolean(bearerToken), last_pulled_seq: 0, pending_ops: 0 };
    }
    return invoke("save_sync_config", { endpointUrl, bearerToken });
  },
  async loginSyncAccount(endpointUrl: string, username: string, password: string): Promise<AccountLoginResponseDto> {
    if (!isTauriRuntime()) {
      return {
        token: "preview-session-token",
        tenant_id: "default",
        username: username.trim() || "owner",
        label: "Preview Account",
        quota_bytes: 500 * 1024 * 1024,
      };
    }
    return invoke("login_sync_account", { endpointUrl, username, password });
  },
  async getSyncAccountMe(): Promise<AccountMeResponseDto | null> {
    if (!isTauriRuntime()) {
      return {
        tenant_id: "default",
        username: "owner",
        label: "Preview Account",
        quota_bytes: 500 * 1024 * 1024,
        auth_kind: "session",
      };
    }
    return invoke("get_sync_account_me");
  },
  async logoutSyncAccount(): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("logout_sync_account");
  },
  async triggerSyncNow(): Promise<SyncRunReport> {
    return invoke("trigger_sync_now");
  },
  async pushFullSnapshot(): Promise<SyncSnapshotStats> {
    return invoke("push_full_snapshot");
  },
  async pullFullSnapshot(): Promise<SyncSnapshotStats | null> {
    return invoke("pull_full_snapshot");
  },
  async openAttachment(itemUid: string, attId: string): Promise<string> {
    if (!isTauriRuntime()) return "preview-attachment";
    return invoke("open_attachment", { itemUid, attId });
  },
  async readAttachmentDataUrl(itemUid: string, attId: string): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    return invoke("read_attachment_data_url", { itemUid, attId });
  },
  async saveAttachmentCopy(itemUid: string, attId: string): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    return invoke("save_attachment_copy", { itemUid, attId });
  },
  async setAppIcon(iconId: AppIconId): Promise<AppPrefsDto> {
    if (!isTauriRuntime()) {
      previewPrefsCache = { ...previewPrefsCache, app_icon: iconId };
      return previewPrefsCache;
    }
    return invoke("set_app_icon", { iconId });
  },
  async logClientEvent(level: string, event: string, message: string, detail?: Record<string, unknown>): Promise<void> {
    if (!isTauriRuntime()) return;
    return tauriInvoke("log_client_event", { level, event, message, detail: detail ?? null });
  },
  async getDiagLog(maxLines = 150): Promise<string[]> {
    if (!isTauriRuntime()) return previewDiagLogs;
    return invoke("get_diag_log", { maxLines });
  },
  async getDiagErrors(maxLines = 150): Promise<string[]> {
    if (!isTauriRuntime()) return [];
    return invoke("get_diag_errors", { maxLines });
  },
  async getDiagLogPath(): Promise<string> {
    if (!isTauriRuntime()) return "%LOCALAPPDATA%\\TickLite\\logs\\ticklite-diag.jsonl";
    return invoke("get_diag_log_path");
  },
  async clearDiagLog(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("clear_diag_log");
  },
  async setChecklistReminder(itemUid: string, checklistId: string, reminderAt: string | null): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("set_checklist_reminder", { itemUid, checklistId, reminderAt });
  },
  async listItemActivity(itemUid: string, limit = 40): Promise<ItemActivityDto[]> {
    if (!isTauriRuntime()) {
      return [
        { id: 1, item_uid: itemUid, action: "created", detail: "Создана задача", created_at: `${todayIso}T08:00:00Z` },
        { id: 2, item_uid: itemUid, action: "updated", detail: "Обновлено описание и срок", created_at: `${todayIso}T09:10:00Z` },
      ];
    }
    return invoke("list_item_activity", { itemUid, limit });
  },
  async listTaskTemplates(): Promise<TaskTemplateDto[]> {
    if (!isTauriRuntime()) return previewTemplatesCache;
    return invoke("list_task_templates");
  },
  async saveTaskTemplate(input: {
    id?: string | null;
    title: string;
    content?: string | null;
    priority: string;
    tags: string[];
    checklist: string[];
  }): Promise<TaskTemplateDto> {
    if (!isTauriRuntime()) {
      const tpl: TaskTemplateDto = {
        id: input.id ?? `tpl-${Date.now()}`,
        title: input.title,
        content: input.content ?? null,
        priority: input.priority,
        tags: input.tags,
        checklist: input.checklist,
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
      };
      previewTemplatesCache = [tpl, ...previewTemplatesCache.filter((t) => t.id !== tpl.id)];
      return tpl;
    }
    return invoke("save_task_template", {
      id: input.id ?? null,
      title: input.title,
      content: input.content ?? null,
      priority: input.priority,
      tags: input.tags,
      checklist: input.checklist,
    });
  },
  async createTemplateFromItem(itemUid: string, templateTitle?: string): Promise<TaskTemplateDto | null> {
    if (!isTauriRuntime()) {
      return this.saveTaskTemplate({
        title: templateTitle ?? previewDetail.title,
        content: previewDetail.content,
        priority: previewDetail.priority,
        tags: previewDetail.tags,
        checklist: previewDetail.checklist.map((c) => c.title),
      });
    }
    return invoke("create_template_from_item", { itemUid, templateTitle: templateTitle ?? null });
  },
  async deleteTaskTemplate(id: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewTemplatesCache = previewTemplatesCache.filter((t) => t.id !== id);
      return true;
    }
    return invoke("delete_task_template", { id });
  },
  async instantiateTemplate(templateId: string, listUid?: string | null): Promise<ItemDetailDto | null> {
    if (!isTauriRuntime()) return previewDetail;
    return invoke("instantiate_template", { templateId, listUid: listUid ?? null });
  },
  async listCustomFilters(): Promise<CustomFilterDto[]> {
    if (!isTauriRuntime()) return previewFiltersCache;
    return invoke("list_custom_filters");
  },
  async saveCustomFilter(filter: CustomFilterDto): Promise<CustomFilterDto> {
    if (!isTauriRuntime()) {
      const saved = { ...filter, id: filter.id || `flt-${Date.now()}` };
      previewFiltersCache = [...previewFiltersCache.filter((f) => f.id !== saved.id), saved];
      return saved;
    }
    return invoke("save_custom_filter", { filter });
  },
  async deleteCustomFilter(id: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewFiltersCache = previewFiltersCache.filter((f) => f.id !== id);
      return true;
    }
    return invoke("delete_custom_filter", { id });
  },
  async searchAdvanced(query: AdvancedSearchQuery): Promise<SearchResponseDto> {
    if (!isTauriRuntime()) {
      const items = previewItems
        .filter((i) => !query.query || i.title.toLowerCase().includes(query.query.toLowerCase()))
        .filter((i) => !query.priority || i.priority === query.priority)
        .filter((i) => !query.list_uid || i.list_uid === query.list_uid)
        .map((i) => ({ ...i, snippet: "" }));
      return { items, elapsed_ms: 1.5 };
    }
    return invoke("search_advanced", { query });
  },
  async listIntegrations(): Promise<IntegrationConnectionDto[]> {
    if (!isTauriRuntime()) return previewIntegrationsCache;
    return invoke("list_integrations");
  },
  async saveIntegrationConnection(input: SaveIntegrationInput): Promise<IntegrationConnectionDto> {
    if (!isTauriRuntime()) {
      const saved: IntegrationConnectionDto = {
        id: input.id ?? `int-${Date.now()}`,
        provider: input.provider,
        account_label: input.account_label,
        mode: input.mode,
        ics_url: input.ics_url ?? null,
        client_id: input.client_id ?? null,
        has_secret: Boolean(input.client_secret),
        has_tokens: false,
        sync_list_uid: input.sync_list_uid ?? null,
        default_tags: input.default_tags ?? [],
        gmail_label: input.gmail_label ?? null,
        enabled: input.enabled,
        last_sync_at: null,
        last_error: null,
      };
      previewIntegrationsCache = [...previewIntegrationsCache.filter((x) => x.id !== saved.id), saved];
      return saved;
    }
    return invoke("save_integration_connection", { input });
  },
  async deleteIntegrationConnection(id: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewIntegrationsCache = previewIntegrationsCache.filter((x) => x.id !== id);
      return true;
    }
    return invoke("delete_integration_connection", { id });
  },
  async listExternalCalendarEvents(startEpochMs?: number, endEpochMs?: number): Promise<ExternalCalendarEventDto[]> {
    if (!isTauriRuntime()) return previewExternalEvents;
    return invoke("list_external_calendar_events", {
      startEpochMs: startEpochMs ?? null,
      endEpochMs: endEpochMs ?? null,
    });
  },
  async startIntegrationOAuth(connectionId: string): Promise<IntegrationConnectionDto> {
    if (!isTauriRuntime()) {
      const ex = previewIntegrationsCache.find((x) => x.id === connectionId) ?? previewIntegrationsCache[0];
      return { ...ex, has_tokens: true };
    }
    return invoke("start_integration_oauth", { connectionId });
  },
  async syncIntegrationNow(connectionId: string): Promise<string> {
    if (!isTauriRuntime()) return "Preview: синхронизировано 1 событие";
    return invoke("sync_integration_now", { connectionId });
  },
  async listDesktopWindows(): Promise<DesktopWindowInfoDto[]> {
    if (!isTauriRuntime()) {
      return [
        {
          kind: "ticklite",
          label: "main",
          target_kind: "main",
          target_id: "main",
          hwnd: 1001,
          exe_name: "ticklite.exe",
          exe_path: "C:\\Program Files\\TickLite\\ticklite.exe",
          class_name: "Window Class",
          title: "TickLite",
          x: 60,
          y: 40,
          width: 1240,
          height: 800,
          maximized: false,
          always_on_top: false,
        },
        {
          kind: "external",
          label: null,
          target_kind: null,
          target_id: null,
          hwnd: 2002,
          exe_name: "Obsidian.exe",
          exe_path: "Obsidian.exe",
          class_name: "Chrome_WidgetWin_1",
          title: "Obsidian — База знаний",
          x: 900,
          y: 80,
          width: 900,
          height: 760,
          maximized: false,
          always_on_top: false,
        },
      ];
    }
    return invoke("list_desktop_windows");
  },
  async listWindowGroups(): Promise<WindowGroupDto[]> {
    if (!isTauriRuntime()) return previewWindowGroups;
    return invoke("list_window_groups");
  },
  async getWindowGroupsStatus(): Promise<WindowGroupStatusDto[]> {
    if (!isTauriRuntime()) {
      return previewWindowGroups.map((g, i) => ({
        id: g.id,
        state: i === 0 ? "active" : "closed",
        open_count: i === 0 ? g.windows.length : 0,
        total_count: g.windows.length,
      }));
    }
    return invoke("get_window_groups_status");
  },
  async saveWindowGroup(group: WindowGroupDto): Promise<WindowGroupDto> {
    if (!isTauriRuntime()) {
      const saved = { ...group, id: group.id || `wg-${Date.now()}` };
      previewWindowGroups = [...previewWindowGroups.filter((x) => x.id !== saved.id), saved];
      return saved;
    }
    return invoke("save_window_group", { group });
  },
  async reorderWindowGroups(orderedIds: string[]): Promise<WindowGroupDto[]> {
    if (!isTauriRuntime()) {
      const byId = new Map(previewWindowGroups.map((g) => [g.id, g]));
      const next: WindowGroupDto[] = [];
      for (const id of orderedIds) {
        const g = byId.get(id);
        if (g) {
          next.push({ ...g, sort_order: (next.length + 1) * 100 });
          byId.delete(id);
        }
      }
      for (const rest of byId.values()) {
        next.push({ ...rest, sort_order: (next.length + 1) * 100 });
      }
      previewWindowGroups = next;
      return next;
    }
    return invoke("reorder_window_groups", { orderedIds });
  },
  async deleteWindowGroup(id: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewWindowGroups = previewWindowGroups.filter((x) => x.id !== id);
      return true;
    }
    return invoke("delete_window_group", { id });
  },
  async captureWindowGroup(
    name: string,
    includeExternal = false,
    includeHwnds?: number[],
    hotkey?: string,
    groupId?: string,
  ): Promise<WindowGroupDto> {
    if (!isTauriRuntime()) {
      return this.saveWindowGroup({
        id: groupId || "",
        name,
        hotkey: hotkey || "",
        sort_order: 0,
        windows: [],
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
      });
    }
    return invoke("capture_window_group", {
      name,
      includeExternal,
      includeHwnds: includeHwnds ?? null,
      hotkey: hotkey ?? null,
      groupId: groupId ?? null,
    });
  },
  async toggleWindowGroup(
    id: string,
    callerLabel?: string,
    forceAction?: "toggle" | "show" | "hide" | "close",
  ): Promise<WindowGroupStatusDto> {
    if (!isTauriRuntime()) {
      return {
        id,
        state: forceAction === "close" ? "closed" : forceAction === "hide" ? "hidden" : "active",
        open_count: forceAction === "close" ? 0 : 1,
        total_count: 1,
      };
    }
    return invoke("toggle_window_group", {
      id,
      callerLabel: callerLabel ?? null,
      forceAction: forceAction ?? null,
    });
  },
  async updateWindowGroupLayout(id: string): Promise<WindowGroupDto> {
    if (!isTauriRuntime()) {
      return previewWindowGroups.find((g) => g.id === id) ?? previewWindowGroups[0];
    }
    return invoke("update_window_group_layout", { id });
  },
  async minimizeAllWindowGroups(): Promise<number> {
    if (!isTauriRuntime()) return previewWindowGroups.length;
    return invoke("minimize_all_window_groups");
  },
  async closeAllWindowsExceptMain(minimizeOnly = false): Promise<number> {
    if (!isTauriRuntime()) return 0;
    return invoke("close_all_windows_except_main", { minimizeOnly });
  },
  async pickWindowForGroup(groupId: string): Promise<WindowGroupMemberDto | null> {
    if (!isTauriRuntime()) return null;
    return invoke("pick_window_for_group", { groupId });
  },
  async openWindowGroupEditor(groupId?: string | null): Promise<string> {
    if (!isTauriRuntime()) return "preview";
    return invoke("open_window_group_editor", { groupId: groupId ?? null });
  },
  async resizeWindowDock(width: number, height: number): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("resize_window_dock", { width, height });
  },
  async saveWindowDockPos(x: number, y: number): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("save_window_dock_pos", { x, y });
  },
  async setWindowDockVisible(visible: boolean): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("set_window_dock_visible", { visible });
  },
  async getTelegramPrefs(): Promise<TelegramPrefsDto> {
    if (!isTauriRuntime()) return previewTelegramPrefs;
    return invoke("get_telegram_prefs");
  },
  async saveTelegramPrefs(prefs: TelegramPrefsDto): Promise<TelegramPrefsDto> {
    if (!isTauriRuntime()) {
      previewTelegramPrefs = prefs;
      return prefs;
    }
    return invoke("save_telegram_prefs", { prefs });
  },
  async testTelegramNotification(prefs?: TelegramPrefsDto): Promise<TelegramSendResultDto> {
    if (!isTauriRuntime()) return { ok: true, route: "direct (preview)", error: null };
    return invoke("test_telegram_notification", { prefs: prefs ?? null });
  },
  async detectLocalTelegramConfig(): Promise<[string, string] | null> {
    if (!isTauriRuntime()) return null;
    return invoke("detect_local_telegram_config");
  },
  async detectTicktickDesktopDb(): Promise<string | null> {
    if (!isTauriRuntime()) return null;
    return invoke("detect_ticktick_desktop_db");
  },
  async importTicktickDesktopDb(dbPath?: string | null): Promise<ImportSummary> {
    return invoke("import_ticktick_desktop_db", { dbPath: dbPath ?? null });
  },
  async importTicktickCsv(csvPath: string, mergePreserveRich = true): Promise<ImportSummary> {
    return invoke("import_ticktick_csv", { csvPath, mergePreserveRich });
  },
  async createList(name: string, color?: string | null, kind?: "task" | "note"): Promise<ListDto> {
    if (!isTauriRuntime()) {
      const created: ListDto = {
        uid: `list-${Date.now()}`,
        name,
        kind: kind ?? "task",
        icon: kind === "note" ? "📝" : "📋",
        color: color ?? "#9A7CE0",
        view_mode: "list",
        folder_name: null,
        smart_list_visibility: "all",
        archived: false,
        sort_order: "99999",
        open_count: 0,
      };
      previewSidebar.lists = [...previewSidebar.lists, created];
      return created;
    }
    return invoke("create_list", { name, color: color ?? null, kind: kind ?? null });
  },
  async saveListFull(input: ListSaveInputDto): Promise<ListDto> {
    if (!isTauriRuntime()) {
      const uid = input.uid || `list-${Date.now()}`;
      const saved: ListDto = {
        uid,
        name: input.name,
        kind: input.kind,
        icon: input.icon ?? null,
        color: input.color ?? "#9A7CE0",
        view_mode: input.view_mode ?? "list",
        folder_name: input.folder_name ?? null,
        smart_list_visibility: input.smart_list_visibility,
        archived: false,
        sort_order: "99999",
        open_count: 0,
      };
      const idx = previewSidebar.lists.findIndex((l) => l.uid === uid);
      if (idx >= 0) {
        previewSidebar.lists = previewSidebar.lists.map((l) => (l.uid === uid ? { ...l, ...saved } : l));
      } else {
        previewSidebar.lists = [...previewSidebar.lists, saved];
      }
      return saved;
    }
    return invoke("save_list_full", { input });
  },
  async deleteList(uid: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewSidebar.lists = previewSidebar.lists.filter((l) => l.uid !== uid);
      return true;
    }
    return invoke("delete_list", { uid });
  },
  async listSubtasksTree(parentUids: string[]): Promise<ItemSummaryDto[]> {
    if (!isTauriRuntime()) {
      return parentUids.includes(previewItems[0].uid) ? previewDetail.subtasks : [];
    }
    return invoke("list_subtasks_tree", { parentUids });
  },
  async getStatisticsBundle(
    period: string,
    customFrom?: string | null,
    customTo?: string | null,
    excludeAnomalies = true,
  ): Promise<StatisticsBundleDto> {
    if (!isTauriRuntime()) {
      return buildPreviewStatistics(period, customFrom, customTo);
    }
    return invoke("get_statistics_bundle", {
      period,
      customFrom: customFrom ?? null,
      customTo: customTo ?? null,
      excludeAnomalies,
    });
  },
  async exportStatisticsMarkdown(
    period: string,
    customFrom?: string | null,
    customTo?: string | null,
    outPath?: string | null,
    excludeAnomalies = true,
  ): Promise<string> {
    if (!isTauriRuntime()) {
      return `# Отчёт продуктивности TickLite (${period})\n\n- Выполнено задач: 42\n- Фокус: 18ч 20м (44 помо)\n`;
    }
    return invoke("export_statistics_markdown", {
      period,
      customFrom: customFrom ?? null,
      customTo: customTo ?? null,
      outPath: outPath ?? null,
      excludeAnomalies,
    });
  },
  async saveAndSyncStatisticsReport(
    period: string,
    customFrom?: string | null,
    customTo?: string | null,
    scope?: string | null,
    title?: string | null,
    excludeAnomalies = true,
  ): Promise<StatsReportDto> {
    if (!isTauriRuntime()) {
      const rep: StatsReportDto = {
        id: `rep-${Date.now()}`,
        period_key: period,
        scope: scope ?? "all",
        title: title || `Отчёт (${period})`,
        summary_json: "{}",
        markdown: `# Отчёт (${period})\n`,
        created_at: new Date().toISOString(),
      };
      previewStatsReports = [rep, ...previewStatsReports];
      return rep;
    }
    return invoke("save_and_sync_statistics_report", {
      period,
      customFrom: customFrom ?? null,
      customTo: customTo ?? null,
      scope: scope ?? null,
      title: title ?? null,
      excludeAnomalies,
    });
  },
  async listStatisticsReports(limit = 50): Promise<StatsReportDto[]> {
    if (!isTauriRuntime()) return previewStatsReports.slice(0, limit);
    return invoke("list_statistics_reports", { limit });
  },
  async importFocusHistoryFile(jsonPath: string): Promise<FocusImportSummaryDto> {
    if (!isTauriRuntime()) {
      return { imported: 120, skipped_duplicates: 0, total_minutes_imported: 3000 };
    }
    return invoke("import_focus_history_file", { jsonPath });
  },
  async createTag(label: string, color?: string | null, parentUid?: string | null): Promise<TagDto> {
    if (!isTauriRuntime()) {
      const created: TagDto = {
        uid: label.trim().toLowerCase(),
        name: label.trim().toLowerCase(),
        label: label.trim(),
        parent_uid: parentUid ?? null,
        color: color ?? "#9A7CE0",
        sort_order: "-1024",
        open_count: 0,
        pinned: false,
      };
      previewSidebar.tags = [created, ...previewSidebar.tags.filter((t) => t.uid !== created.uid)];
      return created;
    }
    return invoke("create_tag", { label, color: color ?? null, parentUid: parentUid ?? null });
  },
  async reorderTags(orderedUids: string[], parentUid?: string | null): Promise<void> {
    if (!isTauriRuntime()) {
      const rank = new Map(orderedUids.map((u, i) => [u, i]));
      previewSidebar.tags = [...previewSidebar.tags].sort((a, b) => {
        const ra = rank.get(a.uid);
        const rb = rank.get(b.uid);
        if (ra !== undefined && rb !== undefined) return ra - rb;
        return 0;
      });
      return;
    }
    return invoke("reorder_tags", { orderedUids, parentUid: parentUid ?? null });
  },
  async bulkUpdateItems(req: BulkItemActionDto): Promise<number> {
    if (!isTauriRuntime()) return req.uids.length;
    return invoke("bulk_update_items", { req });
  },
  async openExternalUrl(url: string): Promise<void> {
    if (!isTauriRuntime()) {
      window.open(url, "_blank", "noopener,noreferrer");
      return;
    }
    return invoke("open_external_url", { url });
  },
  async openLocalPath(rawPath: string): Promise<string> {
    if (!isTauriRuntime()) return rawPath;
    return invoke("open_local_path", { rawPath });
  },
  async openFileDirectly(rawPath: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("open_file_directly", { rawPath });
  },
  async toggleWindowInGroup(groupId: string, windowLabel: string): Promise<WindowGroupDto[]> {
    if (!isTauriRuntime()) return previewWindowGroups;
    return invoke("toggle_window_in_group", { groupId, windowLabel });
  },
  async quickCreateGroupForWindow(name: string, windowLabel: string): Promise<WindowGroupDto> {
    if (!isTauriRuntime()) return this.saveWindowGroup({ id: "", name, hotkey: "", sort_order: 0, windows: [], created_at: "", updated_at: "" });
    return invoke("quick_create_group_for_window", { name, windowLabel });
  },
  async exportSettingsBundle(includeSecrets: boolean): Promise<SettingsBundleDto> {
    if (!isTauriRuntime()) {
      return {
        format: "ticklite-settings",
        schema_version: 1,
        app_version: "0.7.1",
        exported_at: new Date().toISOString(),
        includes_secrets: includeSecrets,
        sections: { app_prefs: previewPrefsCache },
      };
    }
    return invoke("export_settings_bundle", { includeSecrets });
  },
  async previewSettingsBundle(rawJson: string): Promise<SettingsImportReportDto> {
    if (!isTauriRuntime()) {
      return {
        schema_version: 1,
        app_version: "0.7.1",
        applied_sections: ["app_prefs"],
        ignored_sections: [],
        ignored_keys: [],
        secrets_detected: false,
        secrets_applied: false,
        counts: {},
      };
    }
    return invoke("preview_settings_bundle", { rawJson });
  },
  async importSettingsBundle(rawJson: string, applySecrets: boolean): Promise<SettingsImportReportDto> {
    if (!isTauriRuntime()) {
      return {
        schema_version: 1,
        app_version: "0.7.1",
        applied_sections: ["app_prefs"],
        ignored_sections: [],
        ignored_keys: [],
        secrets_detected: false,
        secrets_applied: applySecrets,
        counts: {},
      };
    }
    return invoke("import_settings_bundle", { rawJson, applySecrets });
  },
  async getMcpStatus(): Promise<McpStatusDto> {
    if (!isTauriRuntime()) {
      return {
        running: previewPrefsCache.mcp.enabled,
        endpoint_url: `http://127.0.0.1:${previewPrefsCache.mcp.port}/mcp`,
        allow_write: previewPrefsCache.mcp.allow_write,
        require_auth: Boolean(previewPrefsCache.mcp.bearer_token),
        last_error: null,
      };
    }
    return invoke("get_mcp_status");
  },
  async getRuntimePaths(): Promise<RuntimePathsDto> {
    if (!isTauriRuntime()) {
      return {
        db_path: "%LOCALAPPDATA%\\app.ticklite.client\\ticklite.db",
        cli_exe_path: "ticklite-cli.exe",
        data_dir: "%LOCALAPPDATA%\\app.ticklite.client",
      };
    }
    return invoke("get_runtime_paths");
  },
  async setEntityAiProtected(entityType: "item" | "list" | "tag", uid: string, isProtected: boolean): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("set_entity_ai_protected", { entityType, uid, protected: isProtected });
  },
  async setAppLockPin(pin: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      previewPrefsCache = { ...previewPrefsCache, app_lock_enabled: Boolean(pin.trim()) };
      return previewPrefsCache.app_lock_enabled;
    }
    return invoke("set_app_lock_pin", { pin });
  },
  async hasAppLockPin(): Promise<boolean> {
    if (!isTauriRuntime()) return previewPrefsCache.app_lock_enabled;
    return invoke("has_app_lock_pin");
  },
  async verifyAppLockPin(pin: string): Promise<boolean> {
    if (!isTauriRuntime()) return pin.trim().length > 0;
    return invoke("verify_app_lock_pin", { pin });
  },
  async aiRemoteWorkerStatus(): Promise<RemoteAiWorkerStatusDto> {
    if (!isTauriRuntime()) {
      return {
        online: false,
        device_id: null,
        device_name: null,
        provider_kind: null,
        model_id: null,
        models_json: null,
        last_seen_ms: null,
      };
    }
    return invoke("ai_remote_worker_status");
  },
  async aiListModels(providerKind: string, apiBaseUrl?: string, apiKey?: string): Promise<AiModelsDiscoveryDto> {
    if (!isTauriRuntime()) {
      return {
        agy_detected: true,
        agy_path: "agy.exe",
        claude_detected: false,
        claude_path: null,
        provider_kind: providerKind,
        models: sortAiModels([
          { id: "gemini-4-neon-high", label: "Gemini 4 Neon (High)", provider: providerKind, supports_effort: true },
          { id: "gemini-4-hydrogen-low", label: "Gemini 4 Hydrogen (Low)", provider: providerKind, supports_effort: true },
          { id: "gemini-4-carbon-low", label: "Gemini 4 Carbon (Low)", provider: providerKind, supports_effort: true },
          { id: "claude-sonnet-5-5-low", label: "Claude Sonnet 5.5 (Low)", provider: providerKind, supports_effort: true },
          { id: "claude-sonnet-5-5-high", label: "Claude Sonnet 5.5 (High)", provider: providerKind, supports_effort: true },
          { id: "claude-opus-5-5-high", label: "Claude Opus 5.5 (High)", provider: providerKind, supports_effort: true },
        ]),
        warning: null,
      };
    }
    const res = await invoke<AiModelsDiscoveryDto>("ai_list_models", {
      providerKind,
      apiBaseUrl: apiBaseUrl ?? null,
      apiKey: apiKey ?? null,
    });
    return { ...res, models: sortAiModels(res.models ?? []) };
  },
  async aiRegisterMcp(): Promise<string> {
    if (!isTauriRuntime()) return "MCP зарегистрирован в agy (preview)";
    return invoke("ai_register_mcp");
  },
  async aiRegisterClaudeMcp(): Promise<string> {
    if (!isTauriRuntime()) return "MCP зарегистрирован в Claude Code CLI (preview)";
    return invoke("ai_register_claude_mcp");
  },
  async aiProposeChanges(
    scope: string,
    scopeId: string | null,
    prompt: string,
    sessionId?: string | null,
    overrideModel?: string | null,
    overrideEffort?: string | null,
    runId?: string,
  ): Promise<AiProposalResponseDto> {
    if (!isTauriRuntime()) {
      const targetUid = scopeId ?? previewItems[0].uid;
      const changeset: AiChangeSetDto = {
        summary: "Демо-план декомпозиции задачи (Proposal-First Diff)",
        reasoning: "Выполнена проверка границ безопасности: операции удаления запрещены ядром.",
        advisory_markdown: "### Ключевой совет\nНачните с самого короткого проверяемого шага (10–15 минут), чтобы снизить сопротивление старту.",
        insights: [
          "Крупные задачи без чек-листа переносятся в среднем в 2.4× чаще.",
          "Оптимальный первый спринт: 25 минут фокуса + 5 минут паузы.",
        ],
        follow_ups: [
          "Сделать оценку длительности в Помодоро",
          "Подобрать свободный слот на сегодня",
        ],
        ops: [
          {
            op: "split_checklist",
            uid: targetUid,
            checklist: ["Проверить требования", "Подготовить черновик", "Финальный ревью"],
            tags: [],
            checklist_mode: "append",
          },
        ],
      };
      const respObj: AiProposalResponseDto = {
        run_id: runId || `ai_prev_${Date.now()}`,
        provider: previewPrefsCache.ai.provider_kind,
        model_id: overrideModel || previewPrefsCache.ai.model_id,
        session_id: sessionId ?? null,
        changeset,
        diff: {
          summary: changeset.summary,
          reasoning: changeset.reasoning ?? null,
          advisory_markdown: changeset.advisory_markdown ?? null,
          insights: changeset.insights ?? [],
          follow_ups: changeset.follow_ups ?? [],
          allowed_count: 1,
          blocked_count: 0,
          ops: [
            {
              index: 0,
              op: "split_checklist",
              target_uid: targetUid,
              target_title: previewItems[0].title,
              risk: "low",
              allowed: true,
              block_reason: null,
              before: "Чек-лист: 15",
              after: "+3 подпунктов чек-листа",
              changed_fields: ["checklist"],
              detail_lines: ["☐ Проверить требования", "☐ Подготовить черновик", "☐ Финальный ревью"],
            },
          ],
        },
        raw_output: JSON.stringify(changeset, null, 2),
        est_input_tokens: 312,
      };
      const maxKeep = Math.min(200, Math.max(5, previewPrefsCache.ai.history_limit ?? 20));
      previewAiRunsCache = [
        {
          id: respObj.run_id,
          provider: respObj.provider,
          model_id: respObj.model_id,
          session_id: respObj.session_id,
          prompt,
          summary: respObj.diff.summary,
          status: "proposed",
          ops_applied: 0,
          ops_blocked: 0,
          can_rollback: false,
          created_at: new Date().toISOString(),
          rolled_back_at: null,
          diff: respObj.diff,
          scope,
          scope_id: scopeId,
          changeset: respObj.changeset,
          est_input_tokens: respObj.est_input_tokens,
        },
        ...previewAiRunsCache.filter((r) => r.id !== respObj.run_id),
      ].slice(0, maxKeep);
      return respObj;
    }
    return invoke("ai_propose_changes", {
      scope,
      scopeId,
      prompt,
      sessionId: sessionId ?? null,
      overrideModel: overrideModel ?? null,
      overrideEffort: overrideEffort ?? null,
      runId: runId ?? null,
    });
  },
  async aiApplyProposal(
    runId: string | null,
    provider: string,
    modelId: string,
    sessionId: string | null,
    prompt: string,
    changeset: AiChangeSetDto,
  ): Promise<AiApplyResultDto> {
    if (!isTauriRuntime()) {
      const rid = runId ?? `ai_prev_${Date.now()}`;
      previewAiRunsCache = previewAiRunsCache.map((r) =>
        r.id === rid
          ? { ...r, status: "applied", ops_applied: changeset.ops.length, can_rollback: true }
          : r,
      );
      return {
        run_id: rid,
        status: "applied",
        applied_count: changeset.ops.length,
        blocked_count: 0,
        affected_uids: [],
        can_rollback: true,
      };
    }
    return invoke("ai_apply_proposal", {
      runId,
      provider,
      modelId,
      sessionId,
      prompt,
      changeset,
    });
  },
  async aiRollbackRun(runId: string): Promise<AiApplyResultDto> {
    if (!isTauriRuntime()) {
      previewAiRunsCache = previewAiRunsCache.map((r) =>
        r.id === runId ? { ...r, status: "rolled_back", can_rollback: false, rolled_back_at: new Date().toISOString() } : r,
      );
      return {
        run_id: runId,
        status: "rolled_back",
        applied_count: 1,
        blocked_count: 0,
        affected_uids: [],
        can_rollback: false,
      };
    }
    return invoke("ai_rollback_run", { runId });
  },
  async aiListRuns(limit?: number): Promise<AiRunRecordDto[]> {
    if (!isTauriRuntime()) {
      const lim = limit ?? (previewPrefsCache.ai.history_limit ?? 20);
      return previewAiRunsCache.slice(0, lim);
    }
    return invoke("ai_list_runs", { limit: limit ?? null });
  },
  async aiDismissRun(runId: string): Promise<boolean> {
    if (!isTauriRuntime()) {
      const before = previewAiRunsCache.length;
      previewAiRunsCache = previewAiRunsCache.filter(
        (r) => !(r.id === runId && (r.status === "proposed" || r.status === "failed" || r.status === "blocked")),
      );
      return previewAiRunsCache.length < before;
    }
    return invoke("ai_dismiss_run", { runId });
  },
  async aiCancelRun(runId: string): Promise<boolean> {
    if (!isTauriRuntime()) return true;
    return invoke("ai_cancel_run", { runId });
  },
  async aiLaunchTui(itemUid?: string | null, initialPrompt?: string | null, workingDir?: string | null): Promise<string> {
    if (!isTauriRuntime()) return `TUI сессия запущена (preview${workingDir ? `, папка: ${workingDir}` : ""})`;
    return invoke("ai_launch_tui", {
      itemUid: itemUid ?? null,
      initialPrompt: initialPrompt ?? null,
      workingDir: workingDir ?? null,
    });
  },
  moveItemJediBox,
  setItemJediFlags,
  getJediMetrics,
  getJediReflection,
  listJediReflections,
  saveJediReflection,
  getJediLibrary,
  installJediTemplates,
  detectJediMigrationHint,
  applyJediMigrationHint,
  getJediTodayAnchor,
  createWaitingFollowupTask,
  startJediTimer,
  stopJediTimer,
  getJediTimer,
  getPendingPomodoroSummary,
  dismissPendingPomodoroSummary,
  applyJediReview2Windows,
  getJediGmailMailDays,
  moveTag,
  listNoteFolders,
  createNoteFolder,
  renameNoteFolder,
  moveNoteFolder,
  deleteNoteFolder,
  setItemFolder,
  previewNoteFolderImport,
  importNoteFiles,
  importNoteFolder,
  importNoteText,
  readAttachmentBytes,
  writeBinaryFile,
  resizeToastOverlay,
};

let previewHabitsCache: HabitViewDto[] = [
  {
    uid: "h1",
    name: "Зарядка и разминка 15 минут",
    section_uid: "hs1",
    section_name: "Утро",
    goal: 1,
    unit: "раз",
    repeat_rrule: "RRULE:FREQ=DAILY",
    total_checkins: 24,
    status: "active",
    checked_today: true,
    today_value: 1,
    current_streak: 6,
    last_7_days: last7Preview,
    icon: "🏃",
    color: "#9A7CE0",
    start_date: todayIso,
    target_days: 30,
    encouragement: "Бодрое начало дня",
    auto_journal: true,
  },
  {
    uid: "h2",
    name: "Чтение технической литературы",
    section_uid: "hs1",
    section_name: "День",
    goal: 30,
    unit: "мин",
    repeat_rrule: "RRULE:FREQ=DAILY",
    total_checkins: 48,
    status: "active",
    checked_today: false,
    today_value: 0,
    current_streak: 4,
    last_7_days: last7Preview,
    icon: "📚",
    color: "#38BDF8",
    start_date: "2026-06-01",
    target_days: null,
    encouragement: "Стабильный рост каждый день",
    auto_journal: false,
  },
  {
    uid: "h3",
    name: "Итоги дня и план на завтра",
    section_uid: "hs2",
    section_name: "Вечер",
    goal: 1,
    unit: "раз",
    repeat_rrule: "RRULE:FREQ=DAILY",
    total_checkins: 16,
    status: "active",
    checked_today: false,
    today_value: 0,
    current_streak: 0,
    last_7_days: last7Preview.map((d) => ({ ...d, done: false })),
    icon: "📓",
    color: "#22C55E",
    start_date: "2026-12-01",
    target_days: 21,
    encouragement: null,
    auto_journal: true,
  },
];

let previewStatsReports: StatsReportDto[] = [];

function buildPreviewStatistics(
  period: string,
  customFrom?: string | null,
  customTo?: string | null,
): StatisticsBundleDto {
  const from_date = customFrom || "2026-11-18";
  const to_date = customTo || todayIso;
  const trends: StatsTrendPoint[] = Array.from({ length: 14 }, (_, i) => {
    const d = new Date();
    d.setDate(d.getDate() - (13 - i));
    const key = d.toISOString().slice(0, 10);
    return {
      key,
      label: `${key.slice(8, 10)}.${key.slice(5, 7)}`,
      completed: 4 + (i % 5),
      created: 5 + ((i + 2) % 4),
      rate_pct: 68 + (i % 22),
      pomo_count: 2 + (i % 6),
      focus_minutes: (2 + (i % 6)) * 25,
    };
  });
  const hourly_profile: StatsHourlyBucket[] = Array.from({ length: 24 }, (_, h) => {
    const focus_minutes = h >= 8 && h <= 22 ? ((h * 17) % 120) + 15 : 0;
    return {
      hour: h,
      label: String(h).padStart(2, "0"),
      focus_minutes,
      pomo_count: Math.ceil(focus_minutes / 25),
      tasks_completed: h >= 9 && h <= 21 ? ((h * 7) % 9) + 1 : 0,
    };
  });
  const yearly_heatmap: StatsHeatmapCell[] = Array.from({ length: 365 }, (_, i) => {
    const d = new Date();
    d.setDate(d.getDate() - (364 - i));
    const lvl = (i * 13 + 7) % 5;
    return {
      date: d.toISOString().slice(0, 10),
      focus_minutes: lvl * 45,
      pomo_count: lvl * 2,
      tasks_completed: lvl * 3,
      habits_done: lvl > 0 ? 2 : 0,
      level: lvl,
    };
  });
  return {
    period,
    from_date,
    to_date,
    generated_at: new Date().toISOString(),
    overview: {
      total_items_all_time: 1450,
      total_completed_all_time: 29383,
      lists_count: 10,
      days_active: 720,
      achievement_score: 120895,
      period_completed: 68,
      prev_period_completed: 54,
      period_completion_rate_pct: 78.5,
      prev_period_completion_rate_pct: 71.2,
      period_pomo_count: 48,
      prev_period_pomo_count: 39,
      period_focus_minutes: 1200,
      prev_period_focus_minutes: 975,
      today_completed: 5,
      yesterday_completed: 7,
      today_pomo: 2,
      yesterday_pomo: 4,
      today_focus_minutes: 50,
      yesterday_focus_minutes: 100,
      total_pomo_all_time: 16373,
      total_focus_minutes_all_time: 410691,
      trends,
    },
    tasks: {
      completed: 68,
      completed_delta: 14,
      completion_rate_pct: 78.5,
      rate_delta_pct: 7.3,
      open_total: 957,
      cancelled: 4,
      on_time: 44,
      overdue_completed: 9,
      undated_completed: 15,
      current_overdue_open: 12,
      median_lead_hours: 14.5,
      by_list: [
        { uid: "w", label: "Работа и проекты", color: "#8A04ED", value: 28, share_pct: 41.2 },
        { uid: "t", label: "Разработка", color: "#38BDF8", value: 22, share_pct: 32.4 },
        { uid: "h", label: "Здоровье и спорт", color: "#22C55E", value: 18, share_pct: 26.4 },
      ],
      by_tag: [
        { uid: "проект", label: "#Проект", color: "#9A7CE0", value: 24, share_pct: 35.3 },
        { uid: "спорт", label: "#Спорт", color: "#2EC4B6", value: 16, share_pct: 23.5 },
      ],
      by_priority: [
        { uid: "Высокий", label: "Высокий", color: "#FF4D6D", value: 19, share_pct: 27.9 },
        { uid: "Средний", label: "Средний", color: "#F59E0B", value: 26, share_pct: 38.2 },
        { uid: "Низкий", label: "Низкий", color: "#3B82F6", value: 14, share_pct: 20.6 },
        { uid: "Без приоритета", label: "Без приоритета", color: "#6B7280", value: 9, share_pct: 13.3 },
      ],
      by_weekday: [
        { uid: "0", label: "Пн", color: "#9A7CE0", value: 12, share_pct: 17.6 },
        { uid: "1", label: "Вт", color: "#9A7CE0", value: 14, share_pct: 20.6 },
        { uid: "2", label: "Ср", color: "#9A7CE0", value: 11, share_pct: 16.2 },
        { uid: "3", label: "Чт", color: "#9A7CE0", value: 13, share_pct: 19.1 },
        { uid: "4", label: "Пт", color: "#9A7CE0", value: 9, share_pct: 13.2 },
        { uid: "5", label: "Сб", color: "#9A7CE0", value: 5, share_pct: 7.4 },
        { uid: "6", label: "Вс", color: "#9A7CE0", value: 4, share_pct: 5.9 },
      ],
      longest_overdue: [
        { uid: previewItems[0].uid, title: previewItems[0].title, list_name: previewItems[0].list_name, due_at: previewItems[0].due_at!, days_overdue: 2, priority: "high" },
      ],
    },
    focus: {
      daily_goal_pomo: 4,
      today_pomo: 2,
      today_minutes: 50,
      period_pomo: 48,
      period_minutes: 1200,
      avg_daily_minutes: 40,
      has_session_logs: true,
      filtered_anomalies_count: 0,
      filtered_anomalies_minutes: 0,
      by_list: [
        { uid: "w", label: "Работа и проекты", color: "#8A04ED", value: 620, share_pct: 51.7 },
        { uid: "t", label: "Разработка", color: "#38BDF8", value: 380, share_pct: 31.7 },
        { uid: "_unlinked", label: "Без списка", color: "#6B7280", value: 200, share_pct: 16.6 },
      ],
      by_task: [
        { uid: previewItems[0].uid, label: previewItems[0].title, color: "#9A7CE0", value: 340, share_pct: 28.3 },
      ],
      by_tag: [
        { uid: "проект", label: "#Проект", color: "#9A7CE0", value: 420, share_pct: 35.0 },
      ],
      hourly_profile,
      yearly_heatmap,
      recent_logs: [],
    },
    habits: {
      active_count: previewHabitsCache.length,
      period_total_checkins: 42,
      overall_rate_pct: 66.7,
      habits: previewHabitsCache.map((h) => ({
        uid: h.uid,
        name: h.name,
        icon: h.icon ?? "✨",
        color: h.color ?? "#9A7CE0",
        status: h.status,
        current_streak: h.current_streak,
        best_streak: Math.max(h.current_streak, 12),
        period_checkins: 14,
        total_checkins: h.total_checkins,
        completion_rate_pct: 68.0,
      })),
    },
    day_detail:
      period === "day" || (Boolean(customFrom) && customFrom === customTo)
        ? {
            date: customFrom || todayIso,
            completed_count: 5,
            planned_open_count: 3,
            overdue_count: 1,
            focus_minutes: 100,
            pomo_count: 4,
            daily_goal_pomo: 6,
            avg_7d_completed: 4.4,
            avg_7d_focus_minutes: 85,
            prev_day_completed: 4,
            prev_day_focus_minutes: 75,
            habits_done: 2,
            habits_total: Math.max(2, previewHabitsCache.length),
            day_score: 27,
            peak_hour: 11,
            peak_hour_minutes: 50,
            hourly: Array.from({ length: 24 }, (_, h) => ({
              hour: h,
              label: String(h).padStart(2, "0"),
              focus_minutes: h === 10 ? 25 : h === 11 ? 50 : h === 15 ? 25 : 0,
              pomo_count: h === 10 ? 1 : h === 11 ? 2 : h === 15 ? 1 : 0,
              tasks_completed: h === 10 ? 1 : h === 12 ? 2 : h === 16 ? 2 : 0,
            })),
            completed_tasks: previewItems.slice(0, 2).map((it, idx) => ({
              uid: it.uid,
              title: it.title,
              list_uid: it.list_uid,
              list_name: it.list_name,
              list_color: idx === 0 ? "#8A04ED" : "#22C55E",
              priority: it.priority,
              status: "completed",
              completed_at: `${todayIso}T${idx === 0 ? "12:10" : "16:30"}:00Z`,
              due_at: it.due_at,
              time_label: idx === 0 ? "12:10" : "16:30",
            })),
            planned_tasks: previewItems.slice(1, 3).map((it) => ({
              uid: it.uid,
              title: it.title,
              list_uid: it.list_uid,
              list_name: it.list_name,
              list_color: "#38BDF8",
              priority: it.priority,
              status: "open",
              completed_at: null,
              due_at: it.due_at,
              time_label: "14:00",
            })),
            focus_sessions: [
              {
                id: "fs-1",
                item_uid: previewItems[0].uid,
                item_title: previewItems[0].title,
                list_name: previewItems[0].list_name,
                list_color: "#8A04ED",
                started_at: `${todayIso}T10:00:00Z`,
                ended_at: `${todayIso}T10:25:00Z`,
                start_label: "10:00",
                end_label: "10:25",
                duration_min: 25,
                mode: "pomo",
              },
              {
                id: "fs-2",
                item_uid: previewItems[0].uid,
                item_title: previewItems[0].title,
                list_name: previewItems[0].list_name,
                list_color: "#8A04ED",
                started_at: `${todayIso}T11:00:00Z`,
                ended_at: `${todayIso}T11:50:00Z`,
                start_label: "11:00",
                end_label: "11:50",
                duration_min: 50,
                mode: "pomo",
              },
            ],
            habits: previewHabitsCache.map((h, idx) => ({
              uid: h.uid,
              name: h.name,
              icon: h.icon ?? "✨",
              color: h.color ?? "#9A7CE0",
              value: idx < 2 ? h.goal : 0,
              goal: h.goal,
              unit: h.unit,
              done: idx < 2,
              current_streak: h.current_streak,
            })),
            by_list_focus: [
              { uid: "w", label: "Работа и проекты", color: "#8A04ED", value: 75, share_pct: 75 },
              { uid: "t", label: "Разработка", color: "#38BDF8", value: 25, share_pct: 25 },
            ],
            by_list_tasks: [
              { uid: "w", label: "Работа и проекты", color: "#8A04ED", value: 3, share_pct: 60 },
              { uid: "h", label: "Здоровье и спорт", color: "#22C55E", value: 2, share_pct: 40 },
            ],
            by_priority_tasks: [
              { uid: "Высокий", label: "Высокий", color: "#FF4D6D", value: 2, share_pct: 40 },
              { uid: "Средний", label: "Средний", color: "#F59E0B", value: 2, share_pct: 40 },
              { uid: "Низкий", label: "Низкий", color: "#3B82F6", value: 1, share_pct: 20 },
            ],
            last_7_days: trends.slice(-7),
          }
        : null,
  };
}

let previewWindowGroups: WindowGroupDto[] = [
  {
    id: "wg-demo-focus",
    name: "Фокус и задачи",
    hotkey: "Alt+1",
    sort_order: 100,
    windows: [
      {
        kind: "ticklite",
        target_kind: "main",
        target_id: "main",
        title: "TickLite",
        hwnd: null,
        exe_name: null,
        exe_path: null,
        class_name: null,
        x: 60,
        y: 40,
        width: 1240,
        height: 800,
        maximized: false,
        always_on_top: false,
      },
    ],
    created_at: new Date().toISOString(),
    updated_at: new Date().toISOString(),
  },
];

let previewTelegramPrefs: TelegramPrefsDto = {
  enabled: false,
  bot_token: "",
  chat_id: "",
  proxy_fallback_url: "",
  quiet_hours_enabled: false,
  quiet_start: "23:00",
  quiet_end: "08:00",
  events: {
    pomo_start: true,
    pomo_end: true,
    break_start: true,
    break_end: true,
    pomo_stop: false,
    stopwatch_end: false,
    task_reminder: false,
  },
  format_preset: "concise",
  per_event_templates: false,
  template: "{emoji} TickLite: {event} ({duration})\n📌 {task}",
  event_templates: {},
  jedi_morning_anchor_enabled: false,
  jedi_morning_time: "08:30",
  jedi_evening_crowbar_enabled: false,
  jedi_evening_time: "21:00",
  jedi_inbound_polling_enabled: false,
};

// ---------------------------------------------------------------------------
// Jedi Edition DTOs & API Wrappers
// ---------------------------------------------------------------------------

export interface JediDailyReflectionDto {
  day_key: string;
  gratitude_yesterday: string;
  morning_freshness: number | null;
  subjective_minute_sec: number | null;
  inbox_zero_reached: boolean;
  no_list_day: boolean;
  created_at: number;
  updated_at: number;
}

export interface JediPruneCandidateDto {
  uid: string;
  title: string;
  list_name: string | null;
  parent_uid?: string | null;
  age_days: number;
  is_green: boolean;
  priority: string;
  jedi_box: string | null;
}

export interface JediCompletedTodayItemDto {
  uid: string;
  title: string;
  completed_at: string | null;
  is_green: boolean;
}

export interface JediMetricsDto {
  median_30d: number;
  active_days_count: number;
  task_days: number;
  must_today_count: number;
  can_week_count: number;
  tails_count: number;
  later_count: number;
  active_projects_count: number;
  completed_today_count: number;
  green_completed_today_count: number;
  completed_today_items: JediCompletedTodayItemDto[];
  backlog_age_profile: { d0_3: number; d4_7: number; d8_30: number; d30_plus: number };
  inbox_days: { count: number; linear: number; taguchi: number; last_inbox_zero_day: string | null };
  net_delta_7d: { created_7d: number; completed_7d: number; cancelled_7d: number; net_delta: number };
  oldest_prune_candidates: JediPruneCandidateDto[];
}

export interface JediPracticeItemDto {
  id: string;
  level: number;
  kind: "vaccine" | "indicator" | "practice" | string;
  input_mode: "boolean" | "scale_1_10" | "number" | string;
  title: string;
  why: string;
}

export interface JediLibraryDto {
  practices: JediPracticeItemDto[];
  daily_thoughts: string[];
}

export interface JediMigrationHintDto {
  has_suggestions: boolean;
  incubator_list_uids: string[];
  waiting_list_uids: string[];
  people_list_uids: string[];
  green_tag_count: number;
}

export interface JediMigrationApplyResultDto {
  updated_lists: number;
  updated_items: number;
}

export interface JediTodayAnchorDto {
  is_no_list_day: boolean;
  must_today_count: number;
  historical_median: number;
  tasks: Array<{ id: string; title: string; is_green: boolean; priority: string; age_days: number }>;
  formatted_anchor: string;
}

export async function moveItemJediBox(
  uid: string,
  targetBox: "must_today" | "can_week" | "later" | "auto",
  deferUntilMs: number | null = null
): Promise<ItemDetailDto | null> {
  if (!isTauriRuntime()) return null;
  return await invoke<ItemDetailDto | null>("move_item_jedi_box", {
    uid,
    targetBox,
    deferUntilMs,
  });
}

export async function setItemJediFlags(args: {
  uid: string;
  jediBox?: string | null;
  clearJediBox?: boolean;
  isGreen?: boolean;
  isProject?: boolean;
  deferUntilMs?: number | null;
  clearDeferUntil?: boolean;
  repeatMode?: "calendar" | "after_completion";
  markRephrased?: boolean;
}): Promise<ItemDetailDto | null> {
  if (!isTauriRuntime()) return null;
  return await invoke<ItemDetailDto | null>("set_item_jedi_flags", args);
}

export async function getJediMetrics(): Promise<JediMetricsDto> {
  if (!isTauriRuntime()) {
    return {
      median_30d: 4,
      active_days_count: 18,
      task_days: 42,
      must_today_count: 2,
      can_week_count: 3,
      tails_count: 1,
      later_count: 4,
      active_projects_count: 2,
      completed_today_count: 1,
      green_completed_today_count: 0,
      completed_today_items: [
        {
          uid: "preview-done-1",
          title: "Закрыть обзор дня",
          completed_at: new Date().toISOString(),
          is_green: true,
        },
      ],
      backlog_age_profile: { d0_3: 3, d4_7: 2, d8_30: 3, d30_plus: 2 },
      inbox_days: { count: 2, linear: 5, taguchi: 13, last_inbox_zero_day: null },
      net_delta_7d: { created_7d: 8, completed_7d: 6, cancelled_7d: 1, net_delta: 1 },
      oldest_prune_candidates: [],
    };
  }
  return await invoke<JediMetricsDto>("get_jedi_metrics_cmd");
}

const previewJediReflections = new Map<string, JediDailyReflectionDto>();

export async function getJediReflection(dayKey?: string): Promise<JediDailyReflectionDto> {
  if (!isTauriRuntime()) {
    const dk = dayKey || new Date().toISOString().slice(0, 10);
    return (
      previewJediReflections.get(dk) ?? {
        day_key: dk,
        gratitude_yesterday: "",
        morning_freshness: null,
        subjective_minute_sec: null,
        inbox_zero_reached: false,
        no_list_day: false,
        created_at: 0,
        updated_at: 0,
      }
    );
  }
  return await invoke<JediDailyReflectionDto>("get_jedi_reflection_cmd", { dayKey: dayKey ?? null });
}

export async function listJediReflections(limit = 14): Promise<JediDailyReflectionDto[]> {
  if (!isTauriRuntime()) return Array.from(previewJediReflections.values()).slice(0, limit);
  return await invoke<JediDailyReflectionDto[]>("list_jedi_reflections_cmd", { limit });
}

export async function saveJediReflection(input: JediDailyReflectionDto): Promise<JediDailyReflectionDto> {
  if (!isTauriRuntime()) {
    const dk = input.day_key || new Date().toISOString().slice(0, 10);
    const saved = { ...input, day_key: dk };
    previewJediReflections.set(dk, saved);
    return saved;
  }
  return await invoke<JediDailyReflectionDto>("save_jedi_reflection_cmd", { input });
}

export async function getJediLibrary(lang: "ru" | "en" = "ru"): Promise<JediLibraryDto> {
  if (!isTauriRuntime()) return { practices: [], daily_thoughts: [] };
  return await invoke<JediLibraryDto>("get_jedi_library_cmd", { lang });
}

export async function installJediTemplates(lang?: "ru" | "en"): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return await invoke<number>("install_jedi_templates_cmd", { lang: lang ?? null });
}

export async function detectJediMigrationHint(): Promise<JediMigrationHintDto> {
  if (!isTauriRuntime()) {
    return { has_suggestions: false, incubator_list_uids: [], waiting_list_uids: [], people_list_uids: [], green_tag_count: 0 };
  }
  return await invoke<JediMigrationHintDto>("detect_jedi_migration_hint_cmd");
}

export async function applyJediMigrationHint(
  applyLists: boolean,
  migrateGreenTag: boolean
): Promise<JediMigrationApplyResultDto> {
  if (!isTauriRuntime()) return { updated_lists: 0, updated_items: 0 };
  return await invoke<JediMigrationApplyResultDto>("apply_jedi_migration_hint_cmd", {
    applyLists,
    migrateGreenTag,
  });
}

export async function getJediTodayAnchor(limit = 3): Promise<JediTodayAnchorDto> {
  if (!isTauriRuntime()) {
    const today = new Date().toISOString().slice(0, 10);
    const ref = previewJediReflections.get(today);
    return {
      is_no_list_day: Boolean(ref?.no_list_day),
      must_today_count: 0,
      historical_median: 3,
      tasks: [],
      formatted_anchor: "",
    };
  }
  return await invoke<JediTodayAnchorDto>("get_jedi_today_anchor_cmd", { limit });
}

export async function createWaitingFollowupTask(sourceUid: string): Promise<ItemDetailDto | null> {
  if (!isTauriRuntime()) return null;
  return await invoke<ItemDetailDto | null>("create_waiting_followup_task_cmd", { sourceUid });
}

export interface JediTimerSnapshotDto {
  kind: "review_5m" | "review_15m" | "crowbar_90s" | "brake_15m" | "silence_2m" | "silence_4m" | string;
  item_uid: string | null;
  item_title: string | null;
  running: boolean;
  remaining_secs: number;
  total_secs: number;
  started_at_ms: number;
}

export interface PendingPomodoroSummaryDto {
  id: string;
  kind: "pomo_focus" | "review_5m" | "review_15m" | "brake_15m" | "silence_2m" | "silence_4m" | string;
  item_uid: string | null;
  item_title: string | null;
  duration_secs: number;
  completed_at_ms: number;
}

export interface GmailMailDaysDto {
  count: number;
  linear_days: number;
  taguchi_days: number;
  fetched_at_ms: number;
  truncated: boolean;
  connected: boolean;
  account_label: string | null;
  error: string | null;
}

export async function startJediTimer(
  kind: string,
  durationSecs: number,
  itemUid: string | null = null,
  itemTitle: string | null = null,
): Promise<JediTimerSnapshotDto> {
  if (!isTauriRuntime()) {
    return {
      kind,
      item_uid: itemUid,
      item_title: itemTitle,
      running: true,
      remaining_secs: durationSecs,
      total_secs: durationSecs,
      started_at_ms: Date.now(),
    };
  }
  return await invoke<JediTimerSnapshotDto>("start_jedi_timer_cmd", {
    kind,
    itemUid,
    itemTitle,
    durationSecs,
  });
}

export async function stopJediTimer(): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return await invoke<boolean>("stop_jedi_timer_cmd");
}

export async function getJediTimer(): Promise<JediTimerSnapshotDto | null> {
  if (!isTauriRuntime()) return null;
  return await invoke<JediTimerSnapshotDto | null>("get_jedi_timer_cmd");
}

export async function getPendingPomodoroSummary(): Promise<PendingPomodoroSummaryDto | null> {
  if (!isTauriRuntime()) return null;
  return await invoke<PendingPomodoroSummaryDto | null>("get_pending_pomodoro_summary_cmd");
}

export async function dismissPendingPomodoroSummary(): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return await invoke<boolean>("dismiss_pending_pomodoro_summary_cmd");
}

export async function applyJediReview2Windows(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return await invoke<boolean>("apply_jedi_review_2windows_cmd");
}

export async function getJediGmailMailDays(forceRefresh = false): Promise<GmailMailDaysDto> {
  if (!isTauriRuntime()) {
    return {
      count: 0,
      linear_days: 0,
      taguchi_days: 0,
      fetched_at_ms: Date.now(),
      truncated: false,
      connected: false,
      account_label: null,
      error: null,
    };
  }
  return await invoke<GmailMailDaysDto>("get_jedi_gmail_mail_days_cmd", { forceRefresh });
}

export async function moveTag(
  uid: string,
  newParentUid: string | null,
  orderedSiblingUids: string[],
): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  return await invoke<boolean>("move_tag", {
    uid,
    newParentUid,
    orderedSiblingUids,
  });
}

let previewNoteFolders: NoteFolderDto[] = [];

export async function listNoteFolders(listUid?: string | null): Promise<NoteFolderDto[]> {
  if (!isTauriRuntime()) {
    return listUid
      ? previewNoteFolders.filter((f) => f.list_uid === listUid && !f.deleted_at)
      : previewNoteFolders.filter((f) => !f.deleted_at);
  }
  return await invoke<NoteFolderDto[]>("list_note_folders", { listUid: listUid ?? null });
}

export async function createNoteFolder(
  listUid: string,
  parentUid: string | null,
  name: string,
): Promise<NoteFolderDto> {
  if (!isTauriRuntime()) {
    const now = new Date().toISOString();
    const created: NoteFolderDto = {
      uid: `nf-${Date.now()}-${Math.floor(Math.random() * 1000)}`,
      list_uid: listUid,
      parent_uid: parentUid ?? null,
      name: name.trim(),
      sort_order: String(previewNoteFolders.length * 1024),
      created_at: now,
      updated_at: now,
      deleted_at: null,
    };
    previewNoteFolders = [...previewNoteFolders, created];
    return created;
  }
  return await invoke<NoteFolderDto>("create_note_folder", { listUid, parentUid, name });
}

export async function renameNoteFolder(uid: string, name: string): Promise<NoteFolderDto | null> {
  if (!isTauriRuntime()) {
    let found: NoteFolderDto | null = null;
    previewNoteFolders = previewNoteFolders.map((f) => {
      if (f.uid === uid) {
        found = { ...f, name: name.trim(), updated_at: new Date().toISOString() };
        return found;
      }
      return f;
    });
    return found;
  }
  return await invoke<NoteFolderDto | null>("rename_note_folder", { uid, name });
}

export async function moveNoteFolder(
  uid: string,
  newParentUid: string | null,
  sortOrder?: number | null,
): Promise<NoteFolderDto | null> {
  if (!isTauriRuntime()) {
    let found: NoteFolderDto | null = null;
    previewNoteFolders = previewNoteFolders.map((f) => {
      if (f.uid === uid) {
        found = {
          ...f,
          parent_uid: newParentUid ?? null,
          sort_order: sortOrder != null ? String(sortOrder) : f.sort_order,
          updated_at: new Date().toISOString(),
        };
        return found;
      }
      return f;
    });
    return found;
  }
  return await invoke<NoteFolderDto | null>("move_note_folder", {
    uid,
    newParentUid,
    sortOrder: sortOrder ?? null,
  });
}

export async function deleteNoteFolder(uid: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    const target = previewNoteFolders.find((f) => f.uid === uid);
    const parent = target?.parent_uid ?? null;
    previewNoteFolders = previewNoteFolders
      .filter((f) => f.uid !== uid)
      .map((f) => (f.parent_uid === uid ? { ...f, parent_uid: parent } : f));
    return true;
  }
  return await invoke<boolean>("delete_note_folder", { uid });
}

export async function setItemFolder(
  itemUid: string,
  folderUid: string | null,
): Promise<ItemDetailDto | null> {
  if (!isTauriRuntime()) {
    const it = previewItems.find((x) => x.uid === itemUid);
    if (it) it.folder_uid = folderUid ?? null;
    return null;
  }
  return await invoke<ItemDetailDto | null>("set_item_folder", { itemUid, folderUid });
}

export async function previewNoteFolderImport(dirPath: string): Promise<NoteFolderPreviewDto> {
  return await invoke<NoteFolderPreviewDto>("preview_note_folder_import_cmd", { dirPath });
}

export async function importNoteFiles(args: {
  filePaths: string[];
  listUid?: string | null;
  folderUid?: string | null;
  extraTags?: string[];
  dupPolicy?: "skip" | "overwrite" | "copy";
}): Promise<NoteImportSummaryDto> {
  return await invoke<NoteImportSummaryDto>("import_note_files_cmd", {
    filePaths: args.filePaths,
    listUid: args.listUid ?? null,
    folderUid: args.folderUid ?? null,
    extraTags: args.extraTags ?? [],
    dupPolicy: args.dupPolicy ?? "skip",
  });
}

export async function importNoteFolder(args: {
  dirPath: string;
  listUid?: string | null;
  parentFolderUid?: string | null;
  extraTags?: string[];
  dupPolicy?: "skip" | "overwrite" | "copy";
}): Promise<NoteImportSummaryDto> {
  return await invoke<NoteImportSummaryDto>("import_note_folder_cmd", {
    dirPath: args.dirPath,
    listUid: args.listUid ?? null,
    parentFolderUid: args.parentFolderUid ?? null,
    extraTags: args.extraTags ?? [],
    dupPolicy: args.dupPolicy ?? "skip",
  });
}

export async function importNoteText(args: {
  title?: string | null;
  rawText: string;
  listUid?: string | null;
  folderUid?: string | null;
  extraTags?: string[];
}): Promise<ItemDetailDto> {
  return await invoke<ItemDetailDto>("import_note_text_cmd", {
    title: args.title ?? null,
    rawText: args.rawText,
    listUid: args.listUid ?? null,
    folderUid: args.folderUid ?? null,
    extraTags: args.extraTags ?? [],
  });
}

export async function readAttachmentBytes(itemUid: string, attId: string): Promise<Uint8Array> {
  const arr = await invoke<number[]>("read_attachment_bytes_cmd", { itemUid, attId });
  return new Uint8Array(arr);
}

export async function writeBinaryFile(path: string, bytes: Uint8Array): Promise<void> {
  await invoke<void>("write_binary_file_cmd", { path, bytes: Array.from(bytes) });
}

export async function resizeToastOverlay(heightLogical: number): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("resize_toast_overlay", { heightLogical });
}
