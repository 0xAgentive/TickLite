use serde::{Deserialize, Serialize};

fn default_pomo_sound() -> String {
    "chime".into()
}

fn default_break_sound() -> String {
    "bell".into()
}

fn default_mini_style() -> String {
    "orb".into()
}

fn default_true() -> bool {
    true
}

fn default_pink_noise_volume() -> u32 {
    45
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusConfig {
    pub pomo_minutes: u32,
    pub short_break_minutes: u32,
    pub long_break_minutes: u32,
    pub long_break_interval: u32,
    pub daily_goal: u32,
    pub sounds_on: bool,
    #[serde(default = "default_pomo_sound")]
    pub pomo_sound: String, // "bell" | "chime" | "soft" | "digital" | "mute"
    #[serde(default = "default_break_sound")]
    pub break_sound: String, // "bell" | "chime" | "soft" | "digital" | "mute"
    #[serde(default = "default_mini_style")]
    pub mini_style: String, // "orb" | "bar" | "compact"
    pub auto_break: bool,
    pub auto_pomo: bool,
    #[serde(default)]
    pub sync_across_devices: bool,
    #[serde(default)]
    pub pink_noise_auto: bool,
    #[serde(default = "default_true")]
    pub pink_noise_pause_on_break: bool,
    #[serde(default = "default_pink_noise_volume")]
    pub pink_noise_volume: u32,
    #[serde(default = "default_true")]
    pub pause_external_media_on_noise: bool,
    #[serde(default)]
    pub resume_external_media_on_break: bool,
}

impl Default for FocusConfig {
    fn default() -> Self {
        Self {
            pomo_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            long_break_interval: 4,
            daily_goal: 4,
            sounds_on: true,
            pomo_sound: default_pomo_sound(),
            break_sound: default_break_sound(),
            mini_style: default_mini_style(),
            auto_break: false,
            auto_pomo: false,
            sync_across_devices: false,
            pink_noise_auto: false,
            pink_noise_pause_on_break: true,
            pink_noise_volume: default_pink_noise_volume(),
            pause_external_media_on_noise: true,
            resume_external_media_on_break: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusMode {
    Pomodoro,
    Stopwatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusPhase {
    Idle,
    Focus,
    ShortBreak,
    LongBreak,
    Stopwatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusSnapshot {
    pub mode: FocusMode,
    pub phase: FocusPhase,
    pub running: bool,
    pub elapsed_secs: u32,
    pub target_secs: u32,
    pub remaining_secs: u32,
    pub completed_in_cycle: u32,
    pub linked_item_uid: Option<String>,
    pub linked_item_title: Option<String>,
    #[serde(default)]
    pub segment_elapsed_secs: u32,
    #[serde(default)]
    pub session_uid: String,
    #[serde(default)]
    pub segment_seq: u32,
    #[serde(default)]
    pub origin_device_id: Option<String>,
    #[serde(default)]
    pub origin_device_name: Option<String>,
    pub config: FocusConfig,
    pub total_sessions_all_time: i64,
    pub total_minutes_all_time: i64,
    pub today_sessions: i64,
    pub today_minutes: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusSignal {
    PomoStart,
    PomoEnd,
    BreakStart { is_long: bool },
    BreakEnd { is_long: bool },
    PomoStop,
    StopwatchEnd,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusTransition {
    pub signal: FocusSignal,
    pub item_uid: Option<String>,
    pub item_title: Option<String>,
    pub duration_secs: u32,
    pub completed_in_cycle: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedFocusState {
    pub mode: FocusMode,
    pub phase: FocusPhase,
    pub running: bool,
    pub elapsed_secs: u32,
    pub target_secs: u32,
    pub completed_in_cycle: u32,
    pub linked_item_uid: Option<String>,
    pub linked_item_title: Option<String>,
    pub saved_at_epoch_secs: i64,
    #[serde(default)]
    pub session_uid: String,
    #[serde(default)]
    pub segment_seq: u32,
    #[serde(default)]
    pub segment_elapsed_secs: u32,
    #[serde(default)]
    pub origin_device_id: Option<String>,
    #[serde(default)]
    pub origin_device_name: Option<String>,
}

/// Transition-only cross-device Focus runtime sync payload (BL-186).
/// Emitted into `op_log` ONLY on user/phase transitions (never on 1s/5s ticks).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FocusRuntimeSyncPayload {
    pub session_uid: String,
    #[serde(default)]
    pub segment_seq: u32,
    pub mode: FocusMode,
    pub phase: FocusPhase,
    pub running: bool,
    pub target_secs: u32,
    pub elapsed_at_anchor_secs: u32,
    #[serde(default)]
    pub segment_elapsed_at_anchor_secs: u32,
    pub anchor_epoch_ms: i64,
    #[serde(default)]
    pub completed_in_cycle: u32,
    #[serde(default)]
    pub linked_item_uid: Option<String>,
    #[serde(default)]
    pub linked_item_title: Option<String>,
    #[serde(default)]
    pub origin_device_id: String,
    #[serde(default)]
    pub origin_device_name: String,
    #[serde(default)]
    pub transition_kind: String,
}

#[derive(Debug, Clone)]
pub struct FocusCompletionEvent {
    pub item_uid: Option<String>,
    pub mode: FocusMode,
    pub duration_secs: u32,
    pub phase_finished: FocusPhase,
    pub transitions: Vec<FocusTransition>,
    pub session_id: Option<String>,
}

fn gen_focus_session_uid() -> String {
    uuid::Uuid::now_v7().simple().to_string()
}

/// Pure Rust Pomodoro & Stopwatch state machine that runs inside the ~5-12 MB tray daemon
/// even when the WebView2 UI is destroyed.
pub struct FocusStateMachine {
    pub config: FocusConfig,
    pub mode: FocusMode,
    pub phase: FocusPhase,
    pub running: bool,
    pub elapsed_secs: u32,
    pub segment_elapsed_secs: u32,
    pub session_uid: String,
    pub segment_seq: u32,
    pub target_secs: u32,
    pub completed_in_cycle: u32,
    pub linked_item_uid: Option<String>,
    pub linked_item_title: Option<String>,
    pub origin_device_id: Option<String>,
    pub origin_device_name: Option<String>,
}

impl FocusStateMachine {
    pub fn new(config: FocusConfig) -> Self {
        let target = config.pomo_minutes * 60;
        Self {
            config,
            mode: FocusMode::Pomodoro,
            phase: FocusPhase::Idle,
            running: false,
            elapsed_secs: 0,
            segment_elapsed_secs: 0,
            session_uid: String::new(),
            segment_seq: 0,
            target_secs: target,
            completed_in_cycle: 0,
            linked_item_uid: None,
            linked_item_title: None,
            origin_device_id: None,
            origin_device_name: None,
        }
    }

    fn ensure_session_uid(&mut self) {
        if self.session_uid.is_empty() {
            self.session_uid = gen_focus_session_uid();
            self.segment_seq = 0;
        }
    }

    fn current_session_id(&self) -> Option<String> {
        if self.session_uid.is_empty() {
            None
        } else {
            Some(format!("fs_{}_{}", self.session_uid, self.segment_seq))
        }
    }

    fn reset_session_tracking(&mut self) {
        self.segment_elapsed_secs = 0;
        self.session_uid.clear();
        self.segment_seq = 0;
        self.origin_device_id = None;
        self.origin_device_name = None;
    }

    pub fn set_mode(&mut self, mode: FocusMode) -> Vec<FocusTransition> {
        let mut transitions = Vec::new();
        if self.phase != FocusPhase::Idle && self.mode == FocusMode::Pomodoro && self.elapsed_secs > 0 {
            transitions.push(FocusTransition {
                signal: FocusSignal::PomoStop,
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.segment_elapsed_secs.max(self.elapsed_secs),
                completed_in_cycle: self.completed_in_cycle,
            });
        }
        self.mode = mode;
        self.phase = FocusPhase::Idle;
        self.running = false;
        self.elapsed_secs = 0;
        self.reset_session_tracking();
        self.target_secs = if mode == FocusMode::Pomodoro {
            self.config.pomo_minutes.max(1) * 60
        } else {
            0
        };
        transitions
    }

    pub fn set_mode_with_save(
        &mut self,
        mode: FocusMode,
        save: bool,
    ) -> (Option<FocusCompletionEvent>, Vec<FocusTransition>) {
        let seg_dur = self.segment_elapsed_secs;
        let saved_evt = if save
            && matches!(self.phase, FocusPhase::Focus | FocusPhase::Stopwatch)
            && seg_dur > 0
        {
            Some(FocusCompletionEvent {
                item_uid: self.linked_item_uid.clone(),
                mode: self.mode,
                duration_secs: seg_dur,
                phase_finished: self.phase,
                transitions: Vec::new(),
                session_id: self.current_session_id(),
            })
        } else {
            None
        };
        let transitions = self.set_mode(mode);
        (saved_evt, transitions)
    }

    /// Extracts ONLY the current task segment (`segment_elapsed_secs`), preserving
    /// `elapsed_secs`, `remaining_secs`, and `running` so switching tasks never resets the countdown (BL-185).
    pub fn take_segment_if_meaningful(&mut self, min_secs: u32) -> Option<FocusCompletionEvent> {
        let is_work = matches!(self.phase, FocusPhase::Focus | FocusPhase::Stopwatch);
        if !is_work || self.segment_elapsed_secs < min_secs {
            return None;
        }
        let seg_dur = self.segment_elapsed_secs;
        let sid = self.current_session_id();
        let evt = FocusCompletionEvent {
            item_uid: self.linked_item_uid.clone(),
            mode: self.mode,
            duration_secs: seg_dur,
            phase_finished: self.phase,
            transitions: Vec::new(),
            session_id: sid,
        };
        self.segment_elapsed_secs = 0;
        self.segment_seq = self.segment_seq.saturating_add(1);
        Some(evt)
    }

    pub fn stop_with_save(&mut self, save: bool) -> (Option<FocusCompletionEvent>, Vec<FocusTransition>) {
        let seg_dur = self.segment_elapsed_secs;
        let saved_evt = if save && matches!(self.phase, FocusPhase::Focus | FocusPhase::Stopwatch) && seg_dur > 0 {
            Some(FocusCompletionEvent {
                item_uid: self.linked_item_uid.clone(),
                mode: self.mode,
                duration_secs: seg_dur,
                phase_finished: self.phase,
                transitions: Vec::new(),
                session_id: self.current_session_id(),
            })
        } else {
            None
        };
        let transitions = self.stop_series();
        (saved_evt, transitions)
    }

    pub fn switch_task_with_segment(
        &mut self,
        item_uid: Option<String>,
        item_title: Option<String>,
        min_save_secs: u32,
    ) -> Option<FocusCompletionEvent> {
        let changing_task = self.linked_item_uid != item_uid;
        let saved = if changing_task && matches!(self.phase, FocusPhase::Focus | FocusPhase::Stopwatch) {
            if self.segment_elapsed_secs >= min_save_secs {
                self.take_segment_if_meaningful(min_save_secs)
            } else {
                // Switching early (< min_save_secs): do not double-attribute previous tiny fragment to the new task.
                self.segment_elapsed_secs = 0;
                self.segment_seq = self.segment_seq.saturating_add(1);
                None
            }
        } else {
            None
        };
        self.linked_item_uid = item_uid;
        self.linked_item_title = item_title;
        saved
    }

    pub fn start_focus_with_segment(
        &mut self,
        item_uid: Option<String>,
        item_title: Option<String>,
        min_save_secs: u32,
    ) -> (Option<FocusCompletionEvent>, Vec<FocusTransition>) {
        self.start_focus_with_duration(item_uid, item_title, min_save_secs, None)
    }

    pub fn start_focus_with_duration(
        &mut self,
        item_uid: Option<String>,
        item_title: Option<String>,
        min_save_secs: u32,
        duration_secs_override: Option<u32>,
    ) -> (Option<FocusCompletionEvent>, Vec<FocusTransition>) {
        let changing_task = item_uid.is_some() && self.linked_item_uid != item_uid;
        let leaving_stopwatch = self.phase == FocusPhase::Stopwatch;
        let saved = if (changing_task || leaving_stopwatch)
            && matches!(self.phase, FocusPhase::Focus | FocusPhase::Stopwatch)
            && (self.running || self.elapsed_secs > 0)
        {
            if self.segment_elapsed_secs >= min_save_secs {
                self.take_segment_if_meaningful(min_save_secs)
            } else {
                self.segment_elapsed_secs = 0;
                self.segment_seq = self.segment_seq.saturating_add(1);
                None
            }
        } else {
            None
        };
        if leaving_stopwatch {
            self.phase = FocusPhase::Idle;
            self.mode = FocusMode::Pomodoro;
            self.elapsed_secs = 0;
            self.segment_elapsed_secs = 0;
            self.running = false;
        }
        let clamped_override = duration_secs_override.map(|s| s.clamp(60, 10_800));
        let transitions = self.start_focus_inner(item_uid, item_title, clamped_override);
        (saved, transitions)
    }

    pub fn start_focus(&mut self, item_uid: Option<String>, item_title: Option<String>) -> Vec<FocusTransition> {
        self.start_focus_inner(item_uid, item_title, None)
    }

    fn start_focus_inner(
        &mut self,
        item_uid: Option<String>,
        item_title: Option<String>,
        duration_override: Option<u32>,
    ) -> Vec<FocusTransition> {
        if item_uid.is_some() {
            self.linked_item_uid = item_uid;
            self.linked_item_title = item_title;
        }
        let mut transitions = Vec::new();
        if matches!(self.phase, FocusPhase::Idle | FocusPhase::ShortBreak | FocusPhase::LongBreak) {
            if matches!(self.phase, FocusPhase::ShortBreak | FocusPhase::LongBreak) && self.elapsed_secs > 0 {
                transitions.push(FocusTransition {
                    signal: FocusSignal::BreakEnd {
                        is_long: self.phase == FocusPhase::LongBreak,
                    },
                    item_uid: self.linked_item_uid.clone(),
                    item_title: self.linked_item_title.clone(),
                    duration_secs: self.elapsed_secs,
                    completed_in_cycle: self.completed_in_cycle,
                });
            }
            self.mode = FocusMode::Pomodoro;
            self.phase = FocusPhase::Focus;
            self.elapsed_secs = 0;
            self.segment_elapsed_secs = 0;
            self.session_uid = gen_focus_session_uid();
            self.segment_seq = 0;
            self.origin_device_id = None;
            self.origin_device_name = None;
            self.target_secs = duration_override.unwrap_or_else(|| self.config.pomo_minutes.max(1) * 60);
            transitions.push(FocusTransition {
                signal: FocusSignal::PomoStart,
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.target_secs,
                completed_in_cycle: self.completed_in_cycle,
            });
        } else {
            self.ensure_session_uid();
            if let Some(secs) = duration_override {
                if matches!(self.phase, FocusPhase::Focus) && self.elapsed_secs == 0 {
                    self.target_secs = secs;
                }
            }
            if !self.running && self.elapsed_secs == 0 {
                self.emit_phase_start_transition(&mut transitions);
            }
        }
        self.running = true;
        transitions
    }

    pub fn start_stopwatch(&mut self, item_uid: Option<String>, item_title: Option<String>) {
        if item_uid.is_some() {
            self.linked_item_uid = item_uid;
            self.linked_item_title = item_title;
        }
        self.mode = FocusMode::Stopwatch;
        self.phase = FocusPhase::Stopwatch;
        self.elapsed_secs = 0;
        self.segment_elapsed_secs = 0;
        self.session_uid = gen_focus_session_uid();
        self.segment_seq = 0;
        self.origin_device_id = None;
        self.origin_device_name = None;
        self.target_secs = 0;
        self.running = true;
    }

    pub fn switch_task(&mut self, item_uid: Option<String>, item_title: Option<String>) {
        self.linked_item_uid = item_uid;
        self.linked_item_title = item_title;
    }

    pub fn adjust_remaining_secs(&mut self, delta_secs: i32) {
        if self.mode == FocusMode::Stopwatch {
            return;
        }
        if self.phase == FocusPhase::Idle {
            let next = (self.target_secs as i64 + delta_secs as i64).clamp(60, 10_800) as u32;
            self.target_secs = next;
            return;
        }
        let remaining = self.target_secs.saturating_sub(self.elapsed_secs) as i64;
        let next_remaining = (remaining + delta_secs as i64).clamp(60, 10_800) as u32;
        self.target_secs = self.elapsed_secs.saturating_add(next_remaining);
    }

    fn emit_phase_start_transition(&self, out: &mut Vec<FocusTransition>) {
        match self.phase {
            FocusPhase::Focus => out.push(FocusTransition {
                signal: FocusSignal::PomoStart,
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.target_secs,
                completed_in_cycle: self.completed_in_cycle,
            }),
            FocusPhase::ShortBreak => out.push(FocusTransition {
                signal: FocusSignal::BreakStart { is_long: false },
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.target_secs,
                completed_in_cycle: self.completed_in_cycle,
            }),
            FocusPhase::LongBreak => out.push(FocusTransition {
                signal: FocusSignal::BreakStart { is_long: true },
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.target_secs,
                completed_in_cycle: self.completed_in_cycle,
            }),
            FocusPhase::Idle | FocusPhase::Stopwatch => {}
        }
    }

    pub fn toggle_pause(&mut self) -> Vec<FocusTransition> {
        if self.phase == FocusPhase::Idle {
            self.start_focus(self.linked_item_uid.clone(), self.linked_item_title.clone())
        } else {
            let mut transitions = Vec::new();
            let starting = !self.running && self.elapsed_secs == 0;
            self.running = !self.running;
            if starting {
                self.emit_phase_start_transition(&mut transitions);
            }
            transitions
        }
    }

    pub fn reset(&mut self) -> Vec<FocusTransition> {
        let mut transitions = Vec::new();
        if self.phase != FocusPhase::Idle && self.mode == FocusMode::Pomodoro {
            transitions.push(FocusTransition {
                signal: FocusSignal::PomoStop,
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.elapsed_secs,
                completed_in_cycle: self.completed_in_cycle,
            });
        }
        self.running = false;
        self.phase = FocusPhase::Idle;
        self.elapsed_secs = 0;
        self.reset_session_tracking();
        self.target_secs = self.config.pomo_minutes.max(1) * 60;
        transitions
    }

    pub fn skip_break(&mut self) -> Vec<FocusTransition> {
        if !matches!(self.phase, FocusPhase::ShortBreak | FocusPhase::LongBreak) {
            return Vec::new();
        }
        let was_long = self.phase == FocusPhase::LongBreak;
        let elapsed = self.elapsed_secs;
        self.mode = FocusMode::Pomodoro;
        self.phase = FocusPhase::Focus;
        self.elapsed_secs = 0;
        self.segment_elapsed_secs = 0;
        self.session_uid = gen_focus_session_uid();
        self.segment_seq = 0;
        self.target_secs = self.config.pomo_minutes.max(1) * 60;
        self.running = true;
        vec![
            FocusTransition {
                signal: FocusSignal::BreakEnd { is_long: was_long },
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: elapsed,
                completed_in_cycle: self.completed_in_cycle,
            },
            FocusTransition {
                signal: FocusSignal::PomoStart,
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.target_secs,
                completed_in_cycle: self.completed_in_cycle,
            },
        ]
    }

    pub fn stop_series(&mut self) -> Vec<FocusTransition> {
        let mut transitions = Vec::new();
        if self.phase != FocusPhase::Idle && self.mode == FocusMode::Pomodoro {
            transitions.push(FocusTransition {
                signal: FocusSignal::PomoStop,
                item_uid: self.linked_item_uid.clone(),
                item_title: self.linked_item_title.clone(),
                duration_secs: self.elapsed_secs,
                completed_in_cycle: self.completed_in_cycle,
            });
        }
        self.running = false;
        self.phase = FocusPhase::Idle;
        self.elapsed_secs = 0;
        self.reset_session_tracking();
        self.completed_in_cycle = 0;
        self.target_secs = self.config.pomo_minutes * 60;
        transitions
    }

    pub fn finish_stopwatch(&mut self) -> Option<FocusCompletionEvent> {
        if self.mode != FocusMode::Stopwatch || self.elapsed_secs == 0 {
            self.reset();
            return None;
        }
        let seg_dur = self.segment_elapsed_secs;
        let sid = self.current_session_id();
        let transitions = vec![FocusTransition {
            signal: FocusSignal::StopwatchEnd,
            item_uid: self.linked_item_uid.clone(),
            item_title: self.linked_item_title.clone(),
            duration_secs: seg_dur,
            completed_in_cycle: self.completed_in_cycle,
        }];
        let evt = FocusCompletionEvent {
            item_uid: self.linked_item_uid.clone(),
            mode: FocusMode::Stopwatch,
            duration_secs: seg_dur,
            phase_finished: FocusPhase::Stopwatch,
            transitions,
            session_id: sid,
        };
        self.running = false;
        self.phase = FocusPhase::Idle;
        self.elapsed_secs = 0;
        self.reset_session_tracking();
        self.target_secs = self.config.pomo_minutes * 60;
        Some(evt)
    }

    /// Advances timer by 1 second. Returns `Some(FocusCompletionEvent)` when a Focus or Break phase completes.
    pub fn tick_one_sec(&mut self) -> Option<FocusCompletionEvent> {
        if !self.running || self.phase == FocusPhase::Idle {
            return None;
        }
        self.elapsed_secs = self.elapsed_secs.saturating_add(1);
        if matches!(self.phase, FocusPhase::Focus | FocusPhase::Stopwatch) {
            self.segment_elapsed_secs = self.segment_elapsed_secs.saturating_add(1);
        }
        if self.mode == FocusMode::Stopwatch {
            return None;
        }
        if self.elapsed_secs < self.target_secs {
            return None;
        }

        let finished = self.phase;
        let duration = self.target_secs;
        let seg_duration = self.segment_elapsed_secs;
        let sid = self.current_session_id();
        match finished {
            FocusPhase::Focus => {
                self.completed_in_cycle = self.completed_in_cycle.saturating_add(1);
                let is_long = self.config.long_break_interval > 0
                    && self.completed_in_cycle % self.config.long_break_interval == 0;
                self.phase = if is_long {
                    FocusPhase::LongBreak
                } else {
                    FocusPhase::ShortBreak
                };
                self.elapsed_secs = 0;
                self.segment_elapsed_secs = 0;
                self.target_secs = if is_long {
                    self.config.long_break_minutes.max(1) * 60
                } else {
                    self.config.short_break_minutes.max(1) * 60
                };
                self.running = self.config.auto_break;
                let mut transitions = vec![FocusTransition {
                    signal: FocusSignal::PomoEnd,
                    item_uid: self.linked_item_uid.clone(),
                    item_title: self.linked_item_title.clone(),
                    duration_secs: duration,
                    completed_in_cycle: self.completed_in_cycle,
                }];
                if self.config.auto_break {
                    transitions.push(FocusTransition {
                        signal: FocusSignal::BreakStart { is_long },
                        item_uid: self.linked_item_uid.clone(),
                        item_title: self.linked_item_title.clone(),
                        duration_secs: self.target_secs,
                        completed_in_cycle: self.completed_in_cycle,
                    });
                }
                Some(FocusCompletionEvent {
                    item_uid: self.linked_item_uid.clone(),
                    mode: FocusMode::Pomodoro,
                    duration_secs: seg_duration,
                    phase_finished: finished,
                    transitions,
                    session_id: sid,
                })
            }
            FocusPhase::ShortBreak | FocusPhase::LongBreak => {
                let was_long = finished == FocusPhase::LongBreak;
                self.phase = FocusPhase::Focus;
                self.elapsed_secs = 0;
                self.segment_elapsed_secs = 0;
                self.session_uid = gen_focus_session_uid();
                self.segment_seq = 0;
                self.target_secs = self.config.pomo_minutes.max(1) * 60;
                self.running = self.config.auto_pomo;
                let mut transitions = vec![FocusTransition {
                    signal: FocusSignal::BreakEnd { is_long: was_long },
                    item_uid: self.linked_item_uid.clone(),
                    item_title: self.linked_item_title.clone(),
                    duration_secs: duration,
                    completed_in_cycle: self.completed_in_cycle,
                }];
                if self.config.auto_pomo {
                    transitions.push(FocusTransition {
                        signal: FocusSignal::PomoStart,
                        item_uid: self.linked_item_uid.clone(),
                        item_title: self.linked_item_title.clone(),
                        duration_secs: self.target_secs,
                        completed_in_cycle: self.completed_in_cycle,
                    });
                }
                Some(FocusCompletionEvent {
                    item_uid: self.linked_item_uid.clone(),
                    mode: FocusMode::Pomodoro,
                    duration_secs: duration,
                    phase_finished: finished,
                    transitions,
                    session_id: None,
                })
            }
            FocusPhase::Idle | FocusPhase::Stopwatch => None,
        }
    }

    pub fn export_runtime_state(&self, now_epoch_secs: i64) -> PersistedFocusState {
        PersistedFocusState {
            mode: self.mode,
            phase: self.phase,
            running: self.running,
            elapsed_secs: self.elapsed_secs,
            target_secs: self.target_secs,
            completed_in_cycle: self.completed_in_cycle,
            linked_item_uid: self.linked_item_uid.clone(),
            linked_item_title: self.linked_item_title.clone(),
            saved_at_epoch_secs: now_epoch_secs,
            session_uid: self.session_uid.clone(),
            segment_seq: self.segment_seq,
            segment_elapsed_secs: self.segment_elapsed_secs,
            origin_device_id: self.origin_device_id.clone(),
            origin_device_name: self.origin_device_name.clone(),
        }
    }

    pub fn export_runtime_sync_payload(
        &self,
        now_epoch_ms: i64,
        origin_device_id: &str,
        origin_device_name: &str,
        transition_kind: &str,
    ) -> FocusRuntimeSyncPayload {
        FocusRuntimeSyncPayload {
            session_uid: self.session_uid.clone(),
            segment_seq: self.segment_seq,
            mode: self.mode,
            phase: self.phase,
            running: self.running,
            target_secs: self.target_secs,
            elapsed_at_anchor_secs: self.elapsed_secs,
            segment_elapsed_at_anchor_secs: self.segment_elapsed_secs,
            anchor_epoch_ms: now_epoch_ms,
            completed_in_cycle: self.completed_in_cycle,
            linked_item_uid: self.linked_item_uid.clone(),
            linked_item_title: self.linked_item_title.clone(),
            origin_device_id: origin_device_id.to_string(),
            origin_device_name: origin_device_name.to_string(),
            transition_kind: transition_kind.to_string(),
        }
    }

    /// Rehydrates timer state from a peer's `focus_runtime` transition op (BL-186).
    /// Returns `true` when transitioning from active Focus to Idle (remote Stop), without
    /// spawning a duplicate Pomodoro Summary.
    pub fn apply_remote_runtime_sync(
        &mut self,
        payload: &FocusRuntimeSyncPayload,
        now_epoch_ms: i64,
    ) -> bool {
        let was_active_focus = self.phase == FocusPhase::Focus && (self.running || self.elapsed_secs > 0);
        let delta_secs = if payload.running {
            ((now_epoch_ms.saturating_sub(payload.anchor_epoch_ms)).max(0) / 1000) as u32
        } else {
            0
        };
        let mut next_elapsed = payload.elapsed_at_anchor_secs.saturating_add(delta_secs);
        let mut next_seg = payload.segment_elapsed_at_anchor_secs.saturating_add(delta_secs);
        if payload.mode == FocusMode::Pomodoro && payload.target_secs > 0 {
            if next_elapsed > payload.target_secs {
                next_elapsed = payload.target_secs;
            }
            if next_seg > payload.target_secs {
                next_seg = payload.target_secs;
            }
        }
        self.mode = payload.mode;
        self.phase = payload.phase;
        self.running = payload.running && !(payload.mode == FocusMode::Pomodoro && payload.target_secs > 0 && next_elapsed >= payload.target_secs);
        self.elapsed_secs = if payload.phase == FocusPhase::Idle { 0 } else { next_elapsed };
        self.segment_elapsed_secs = if payload.phase == FocusPhase::Idle { 0 } else { next_seg };
        self.target_secs = if payload.target_secs > 0 || payload.mode == FocusMode::Stopwatch {
            payload.target_secs
        } else {
            self.config.pomo_minutes.max(1) * 60
        };
        self.completed_in_cycle = payload.completed_in_cycle;
        self.session_uid = payload.session_uid.clone();
        self.segment_seq = payload.segment_seq;
        self.linked_item_uid = payload.linked_item_uid.clone();
        self.linked_item_title = payload.linked_item_title.clone();
        self.origin_device_id = Some(payload.origin_device_id.clone()).filter(|s| !s.is_empty());
        self.origin_device_name = Some(payload.origin_device_name.clone()).filter(|s| !s.is_empty());
        was_active_focus && payload.phase == FocusPhase::Idle
    }

    /// Restores timer state after restart or forced process kill using wall-clock delta.
    /// Returns `Some(FocusCompletionEvent)` if a running Focus phase expired within the 4-hour grace window.
    pub fn restore_runtime_state(
        &mut self,
        state: PersistedFocusState,
        now_epoch_secs: i64,
    ) -> Option<FocusCompletionEvent> {
        if state.phase == FocusPhase::Idle {
            self.running = false;
            self.phase = FocusPhase::Idle;
            self.elapsed_secs = 0;
            self.target_secs = self.config.pomo_minutes * 60;
            return None;
        }

        let delta = (now_epoch_secs - state.saved_at_epoch_secs).max(0) as u64;

        if !state.running {
            if delta <= 24 * 3600 {
                self.mode = state.mode;
                self.phase = state.phase;
                self.running = false;
                self.elapsed_secs = state.elapsed_secs;
                self.target_secs = if state.target_secs > 0 {
                    state.target_secs
                } else {
                    self.config.pomo_minutes * 60
                };
                self.completed_in_cycle = state.completed_in_cycle;
                self.linked_item_uid = state.linked_item_uid;
                self.linked_item_title = state.linked_item_title;
                self.session_uid = state.session_uid;
                self.segment_seq = state.segment_seq;
                self.segment_elapsed_secs = state.segment_elapsed_secs.min(state.elapsed_secs);
                self.origin_device_id = state.origin_device_id;
                self.origin_device_name = state.origin_device_name;
            } else {
                self.running = false;
                self.phase = FocusPhase::Idle;
                self.elapsed_secs = 0;
                self.reset_session_tracking();
                self.target_secs = self.config.pomo_minutes * 60;
            }
            return None;
        }

        if state.mode == FocusMode::Stopwatch {
            self.mode = FocusMode::Stopwatch;
            self.phase = FocusPhase::Stopwatch;
            self.target_secs = 0;
            self.completed_in_cycle = state.completed_in_cycle;
            self.linked_item_uid = state.linked_item_uid;
            self.linked_item_title = state.linked_item_title;
            self.session_uid = state.session_uid;
            self.segment_seq = state.segment_seq;
            self.origin_device_id = state.origin_device_id;
            self.origin_device_name = state.origin_device_name;
            if delta <= 8 * 3600 {
                self.elapsed_secs = state.elapsed_secs.saturating_add(delta as u32);
                self.segment_elapsed_secs = state.segment_elapsed_secs.saturating_add(delta as u32);
                self.running = true;
            } else {
                self.elapsed_secs = state.elapsed_secs;
                self.segment_elapsed_secs = state.segment_elapsed_secs;
                self.running = false;
            }
            return None;
        }

        // Running Pomodoro mode
        if delta > 4 * 3600 {
            self.running = false;
            self.phase = FocusPhase::Idle;
            self.elapsed_secs = 0;
            self.reset_session_tracking();
            self.completed_in_cycle = 0;
            self.target_secs = self.config.pomo_minutes * 60;
            return None;
        }

        let target = if state.target_secs > 0 {
            state.target_secs
        } else {
            self.config.pomo_minutes * 60
        };
        let total_elapsed = state.elapsed_secs as u64 + delta;
        self.mode = FocusMode::Pomodoro;
        self.completed_in_cycle = state.completed_in_cycle;
        self.linked_item_uid = state.linked_item_uid;
        self.linked_item_title = state.linked_item_title;
        self.session_uid = state.session_uid;
        self.segment_seq = state.segment_seq;
        self.origin_device_id = state.origin_device_id;
        self.origin_device_name = state.origin_device_name;

        if total_elapsed < target as u64 {
            self.phase = state.phase;
            self.elapsed_secs = total_elapsed as u32;
            self.segment_elapsed_secs = state.segment_elapsed_secs.saturating_add(delta as u32).min(self.elapsed_secs);
            self.target_secs = target;
            self.running = true;
            return None;
        }

        // Phase expired while the app was closed/killed within the 4h grace window.
        let overflow = total_elapsed.saturating_sub(target as u64);
        match state.phase {
            FocusPhase::Focus => {
                self.completed_in_cycle = self.completed_in_cycle.saturating_add(1);
                let is_long = self.config.long_break_interval > 0
                    && self.completed_in_cycle % self.config.long_break_interval == 0;
                let break_target = if is_long {
                    self.config.long_break_minutes.max(1) * 60
                } else {
                    self.config.short_break_minutes.max(1) * 60
                };
                let mut transitions = vec![FocusTransition {
                    signal: FocusSignal::PomoEnd,
                    item_uid: self.linked_item_uid.clone(),
                    item_title: self.linked_item_title.clone(),
                    duration_secs: target,
                    completed_in_cycle: self.completed_in_cycle,
                }];
                if self.config.auto_break && overflow < break_target as u64 {
                    self.phase = if is_long {
                        FocusPhase::LongBreak
                    } else {
                        FocusPhase::ShortBreak
                    };
                    self.elapsed_secs = overflow as u32;
                    self.target_secs = break_target;
                    self.running = true;
                    transitions.push(FocusTransition {
                        signal: FocusSignal::BreakStart { is_long },
                        item_uid: self.linked_item_uid.clone(),
                        item_title: self.linked_item_title.clone(),
                        duration_secs: break_target,
                        completed_in_cycle: self.completed_in_cycle,
                    });
                } else if self.config.auto_break {
                    // Break also fully elapsed while closed; land cleanly on Focus idle without silent loops.
                    self.phase = FocusPhase::Focus;
                    self.elapsed_secs = 0;
                    self.target_secs = self.config.pomo_minutes.max(1) * 60;
                    self.running = false;
                } else {
                    self.phase = if is_long {
                        FocusPhase::LongBreak
                    } else {
                        FocusPhase::ShortBreak
                    };
                    self.elapsed_secs = 0;
                    self.target_secs = break_target;
                    self.running = false;
                }
                let evt = FocusCompletionEvent {
                    item_uid: self.linked_item_uid.clone(),
                    mode: FocusMode::Pomodoro,
                    duration_secs: if self.segment_elapsed_secs > 0 { self.segment_elapsed_secs } else { target },
                    phase_finished: FocusPhase::Focus,
                    transitions,
                    session_id: self.current_session_id(),
                };
                self.segment_elapsed_secs = 0;
                Some(evt)
            }
            FocusPhase::ShortBreak | FocusPhase::LongBreak => {
                let pomo_target = self.config.pomo_minutes.max(1) * 60;
                self.phase = FocusPhase::Focus;
                self.target_secs = pomo_target;
                if self.config.auto_pomo && overflow < pomo_target as u64 {
                    self.elapsed_secs = overflow as u32;
                    self.running = true;
                } else {
                    self.elapsed_secs = 0;
                    self.running = false;
                }
                None
            }
            FocusPhase::Idle | FocusPhase::Stopwatch => None,
        }
    }

    pub fn snapshot(
        &self,
        total_sessions_all_time: i64,
        total_minutes_all_time: i64,
        today_sessions: i64,
        today_minutes: i64,
    ) -> FocusSnapshot {
        let remaining = if self.mode == FocusMode::Stopwatch {
            0
        } else {
            self.target_secs.saturating_sub(self.elapsed_secs)
        };
        FocusSnapshot {
            mode: self.mode,
            phase: self.phase,
            running: self.running,
            elapsed_secs: self.elapsed_secs,
            target_secs: self.target_secs,
            remaining_secs: remaining,
            completed_in_cycle: self.completed_in_cycle,
            linked_item_uid: self.linked_item_uid.clone(),
            linked_item_title: self.linked_item_title.clone(),
            segment_elapsed_secs: self.segment_elapsed_secs,
            session_uid: self.session_uid.clone(),
            segment_seq: self.segment_seq,
            origin_device_id: self.origin_device_id.clone(),
            origin_device_name: self.origin_device_name.clone(),
            config: self.config.clone(),
            total_sessions_all_time,
            total_minutes_all_time,
            today_sessions,
            today_minutes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pomodoro_transitions_to_short_and_long_break() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 1;
        cfg.short_break_minutes = 1;
        cfg.long_break_minutes = 2;
        cfg.long_break_interval = 2;

        let mut sm = FocusStateMachine::new(cfg);
        let t0 = sm.start_focus(Some("t1".into()), Some("Test".into()));
        assert_eq!(t0.len(), 1);
        assert_eq!(t0[0].signal, FocusSignal::PomoStart);
        for _ in 0..59 {
            assert!(sm.tick_one_sec().is_none());
        }
        let evt = sm.tick_one_sec().expect("focus complete");
        assert_eq!(evt.phase_finished, FocusPhase::Focus);
        assert_eq!(evt.transitions.len(), 1);
        assert_eq!(evt.transitions[0].signal, FocusSignal::PomoEnd);
        assert_eq!(sm.phase, FocusPhase::ShortBreak);
        assert!(!sm.running); // auto_break = false

        // Finish short break -> back to Focus
        let tb = sm.toggle_pause();
        assert_eq!(tb.len(), 1);
        assert_eq!(tb[0].signal, FocusSignal::BreakStart { is_long: false });
        for _ in 0..59 {
            sm.tick_one_sec();
        }
        let evt_b = sm.tick_one_sec().expect("break complete");
        assert_eq!(evt_b.transitions[0].signal, FocusSignal::BreakEnd { is_long: false });
        assert_eq!(sm.phase, FocusPhase::Focus);

        // Second focus -> LongBreak
        let tp2 = sm.toggle_pause();
        assert_eq!(tp2[0].signal, FocusSignal::PomoStart);
        for _ in 0..60 {
            sm.tick_one_sec();
        }
        assert_eq!(sm.phase, FocusPhase::LongBreak);
    }

    #[test]
    fn bl185_multi_switch_preserves_countdown_and_splits_segments_without_double_count() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 25; // 1500s
        let mut sm = FocusStateMachine::new(cfg);

        sm.start_focus_with_segment(Some("task_a".into()), Some("Task A".into()), 60);
        for _ in 0..180 {
            assert!(sm.tick_one_sec().is_none());
        }
        assert_eq!(sm.target_secs - sm.elapsed_secs, 1320); // 22:00 left

        // Click Pomo on Task B -> saves 180s to Task A, keeps 22:00 countdown running!
        let (saved_a, _) = sm.start_focus_with_segment(Some("task_b".into()), Some("Task B".into()), 60);
        let seg_a = saved_a.expect("Task A segment saved");
        assert_eq!(seg_a.item_uid.as_deref(), Some("task_a"));
        assert_eq!(seg_a.duration_secs, 180);
        assert!(sm.running);
        assert_eq!(sm.elapsed_secs, 180);
        assert_eq!(sm.segment_elapsed_secs, 0);
        assert_eq!(sm.linked_item_uid.as_deref(), Some("task_b"));

        // Work 240s on Task B, then switch via switch_task_with_segment to Task C
        for _ in 0..240 {
            assert!(sm.tick_one_sec().is_none());
        }
        let seg_b = sm.switch_task_with_segment(Some("task_c".into()), Some("Task C".into()), 60).expect("Task B segment");
        assert_eq!(seg_b.item_uid.as_deref(), Some("task_b"));
        assert_eq!(seg_b.duration_secs, 240);
        assert_ne!(seg_a.session_id, seg_b.session_id);
        assert_eq!(sm.target_secs - sm.elapsed_secs, 1080); // 18:00 left

        // Finish remaining 1080s on Task C
        let mut final_evt = None;
        for _ in 0..1080 {
            if let Some(e) = sm.tick_one_sec() {
                final_evt = Some(e);
            }
        }
        let seg_c = final_evt.expect("Task C completes block");
        assert_eq!(seg_c.item_uid.as_deref(), Some("task_c"));
        assert_eq!(seg_c.duration_secs, 1080);
        assert_eq!(seg_a.duration_secs + seg_b.duration_secs + seg_c.duration_secs, 1500);
    }

    #[test]
    fn bl186_remote_runtime_sync_extrapolates_and_detects_remote_stop() {
        let cfg = FocusConfig::default();
        let mut peer_a = FocusStateMachine::new(cfg.clone());
        peer_a.start_focus(Some("t1".into()), Some("Remote Task".into()));
        for _ in 0..120 {
            peer_a.tick_one_sec();
        }
        let payload = peer_a.export_runtime_sync_payload(1_000_000, "dev-pc", "Desktop", "start");

        let mut peer_b = FocusStateMachine::new(cfg);
        let stopped = peer_b.apply_remote_runtime_sync(&payload, 1_045_000); // 45s later
        assert!(!stopped);
        assert!(peer_b.running);
        assert_eq!(peer_b.elapsed_secs, 165);
        assert_eq!(peer_b.target_secs - peer_b.elapsed_secs, 1500 - 165);
        assert_eq!(peer_b.origin_device_name.as_deref(), Some("Desktop"));
        assert_eq!(peer_b.session_uid, peer_a.session_uid);

        peer_a.stop_series();
        let stop_payload = peer_a.export_runtime_sync_payload(1_060_000, "dev-pc", "Desktop", "stop");
        let stopped_now = peer_b.apply_remote_runtime_sync(&stop_payload, 1_061_000);
        assert!(stopped_now, "must signal remote Focus -> Idle stop for Focus Tunnel restore");
        assert_eq!(peer_b.phase, FocusPhase::Idle);
        assert!(!peer_b.running);
    }

    #[test]
    fn auto_break_emits_both_pomo_end_and_break_start() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 1;
        cfg.short_break_minutes = 1;
        cfg.auto_break = true;
        cfg.auto_pomo = true;

        let mut sm = FocusStateMachine::new(cfg);
        sm.start_focus(None, None);
        for _ in 0..59 {
            sm.tick_one_sec();
        }
        let evt = sm.tick_one_sec().unwrap();
        assert_eq!(evt.transitions.len(), 2);
        assert_eq!(evt.transitions[0].signal, FocusSignal::PomoEnd);
        assert_eq!(evt.transitions[1].signal, FocusSignal::BreakStart { is_long: false });
    }

    #[test]
    fn switch_task_and_adjust_remaining_preserve_active_timer() {
        let cfg = FocusConfig::default();
        let mut sm = FocusStateMachine::new(cfg);
        sm.start_focus(Some("task-1".into()), Some("Alpha".into()));
        for _ in 0..120 {
            sm.tick_one_sec();
        }
        assert_eq!(sm.elapsed_secs, 120);
        assert_eq!(sm.target_secs, 1500);

        sm.switch_task(Some("task-2".into()), Some("Beta".into()));
        assert!(sm.running);
        assert_eq!(sm.elapsed_secs, 120);
        assert_eq!(sm.linked_item_uid.as_deref(), Some("task-2"));
        assert_eq!(sm.linked_item_title.as_deref(), Some("Beta"));

        sm.adjust_remaining_secs(300);
        assert_eq!(sm.snapshot(0, 0, 0, 0).remaining_secs, 1680);

        sm.adjust_remaining_secs(-5000);
        assert_eq!(sm.snapshot(0, 0, 0, 0).remaining_secs, 60);

        sm.adjust_remaining_secs(20000);
        assert_eq!(sm.snapshot(0, 0, 0, 0).remaining_secs, 10800);
    }

    #[test]
    fn skip_break_and_stop_series_behave_cleanly() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 1;
        cfg.short_break_minutes = 5;
        cfg.long_break_interval = 4;

        let mut sm = FocusStateMachine::new(cfg);
        sm.start_focus(Some("t1".into()), Some("Task".into()));
        for _ in 0..60 {
            sm.tick_one_sec();
        }
        assert_eq!(sm.phase, FocusPhase::ShortBreak);
        assert_eq!(sm.completed_in_cycle, 1);

        // Skip break: immediately enters & starts Focus, preserving cycle + linked task
        let t_skip = sm.skip_break();
        assert_eq!(t_skip.len(), 2);
        assert_eq!(t_skip[0].signal, FocusSignal::BreakEnd { is_long: false });
        assert_eq!(t_skip[1].signal, FocusSignal::PomoStart);
        assert_eq!(sm.phase, FocusPhase::Focus);
        assert!(sm.running);
        assert_eq!(sm.remaining_secs_for_test(), 60);
        assert_eq!(sm.completed_in_cycle, 1);
        assert_eq!(sm.linked_item_uid.as_deref(), Some("t1"));

        // Stop entire series
        let t_stop = sm.stop_series();
        assert_eq!(t_stop.len(), 1);
        assert_eq!(t_stop[0].signal, FocusSignal::PomoStop);
        assert_eq!(sm.phase, FocusPhase::Idle);
        assert!(!sm.running);
        assert_eq!(sm.completed_in_cycle, 0);
        assert_eq!(sm.elapsed_secs, 0);
    }

    #[test]
    fn persisted_focus_state_restores_paused_active_expired_and_stale() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 25;
        cfg.short_break_minutes = 5;
        cfg.long_break_interval = 4;

        // 1) Paused restore within 24h
        let mut sm1 = FocusStateMachine::new(cfg.clone());
        sm1.start_focus(Some("u1".into()), Some("Task 1".into()));
        sm1.elapsed_secs = 300;
        sm1.toggle_pause();
        let saved = sm1.export_runtime_state(1000);
        let mut sm1_r = FocusStateMachine::new(cfg.clone());
        assert!(sm1_r.restore_runtime_state(saved, 4600).is_none());
        assert!(!sm1_r.running);
        assert_eq!(sm1_r.elapsed_secs, 300);
        assert_eq!(sm1_r.linked_item_uid.as_deref(), Some("u1"));

        // 2) Active mid-phase restore (delta < target)
        let mut sm2 = FocusStateMachine::new(cfg.clone());
        sm2.start_focus(Some("u2".into()), Some("Task 2".into()));
        sm2.elapsed_secs = 600;
        let saved2 = sm2.export_runtime_state(10_000);
        let mut sm2_r = FocusStateMachine::new(cfg.clone());
        assert!(sm2_r.restore_runtime_state(saved2, 10_120).is_none());
        assert!(sm2_r.running);
        assert_eq!(sm2_r.elapsed_secs, 720);
        assert_eq!(sm2_r.snapshot(0, 0, 0, 0).remaining_secs, 780);

        // 3) Expired focus within 4h returns completion event and transitions paused to ShortBreak
        let mut sm3 = FocusStateMachine::new(cfg.clone());
        sm3.start_focus(Some("u3".into()), Some("Task 3".into()));
        sm3.elapsed_secs = 1400;
        let saved3 = sm3.export_runtime_state(20_000);
        let mut sm3_r = FocusStateMachine::new(cfg.clone());
        let evt = sm3_r.restore_runtime_state(saved3, 20_300).expect("expired focus event");
        assert_eq!(evt.phase_finished, FocusPhase::Focus);
        assert_eq!(evt.duration_secs, 1500);
        assert_eq!(evt.item_uid.as_deref(), Some("u3"));
        assert_eq!(sm3_r.phase, FocusPhase::ShortBreak);
        assert!(!sm3_r.running);
        assert_eq!(sm3_r.completed_in_cycle, 1);

        // 4) Stale > 4h resets cleanly to Idle
        let mut sm4 = FocusStateMachine::new(cfg.clone());
        sm4.start_focus(Some("u4".into()), None);
        let saved4 = sm4.export_runtime_state(1000);
        let mut sm4_r = FocusStateMachine::new(cfg.clone());
        assert!(sm4_r.restore_runtime_state(saved4, 1000 + 5 * 3600).is_none());
        assert_eq!(sm4_r.phase, FocusPhase::Idle);
        assert!(!sm4_r.running);

        // 5) Stopwatch restore within 8h
        let mut sm5 = FocusStateMachine::new(cfg.clone());
        sm5.start_stopwatch(Some("sw".into()), Some("SW Task".into()));
        sm5.elapsed_secs = 40;
        let saved5 = sm5.export_runtime_state(5000);
        let mut sm5_r = FocusStateMachine::new(cfg);
        assert!(sm5_r.restore_runtime_state(saved5, 5090).is_none());
        assert!(sm5_r.running);
        assert_eq!(sm5_r.phase, FocusPhase::Stopwatch);
        assert_eq!(sm5_r.elapsed_secs, 130);
    }

    #[test]
    fn test_start_focus_from_break_forces_focus_phase() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 1;
        cfg.short_break_minutes = 5;
        cfg.long_break_minutes = 15;
        cfg.long_break_interval = 2;
        cfg.auto_break = false;

        let mut sm = FocusStateMachine::new(cfg);
        // Idle -> Focus -> finish -> paused ShortBreak
        sm.start_focus(Some("t1".into()), Some("Task 1".into()));
        for _ in 0..60 {
            sm.tick_one_sec();
        }
        assert_eq!(sm.phase, FocusPhase::ShortBreak);
        assert!(!sm.running);

        // Starting focus on a new task while in ShortBreak forces Focus immediately
        let tr = sm.start_focus(Some("t2".into()), Some("Task 2".into()));
        assert_eq!(sm.phase, FocusPhase::Focus);
        assert!(sm.running);
        assert_eq!(sm.elapsed_secs, 0);
        assert_eq!(sm.target_secs, 60);
        assert_eq!(sm.linked_item_uid.as_deref(), Some("t2"));
        assert_eq!(tr.len(), 1);
        assert_eq!(tr[0].signal, FocusSignal::PomoStart);

        // Finish 2nd focus -> paused LongBreak
        for _ in 0..60 {
            sm.tick_one_sec();
        }
        assert_eq!(sm.phase, FocusPhase::LongBreak);
        assert!(!sm.running);

        // Start active break, advance 10s, then force-start focus on t3
        sm.toggle_pause();
        for _ in 0..10 {
            sm.tick_one_sec();
        }
        assert!(sm.running);
        let tr2 = sm.start_focus(Some("t3".into()), Some("Task 3".into()));
        assert_eq!(sm.phase, FocusPhase::Focus);
        assert!(sm.running);
        assert_eq!(sm.elapsed_secs, 0);
        assert_eq!(sm.target_secs, 60);
        assert_eq!(sm.linked_item_uid.as_deref(), Some("t3"));
        assert_eq!(tr2.len(), 2);
        assert_eq!(tr2[0].signal, FocusSignal::BreakEnd { is_long: true });
        assert_eq!(tr2[1].signal, FocusSignal::PomoStart);
    }

    #[test]
    fn stopwatch_reset_and_set_mode_allows_return_to_pomodoro() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 25;
        let mut sm = FocusStateMachine::new(cfg);

        sm.start_stopwatch(Some("t1".into()), Some("Task 1".into()));
        for _ in 0..75 {
            sm.tick_one_sec();
        }
        assert_eq!(sm.mode, FocusMode::Stopwatch);
        assert_eq!(sm.phase, FocusPhase::Stopwatch);

        let _ = sm.reset();
        assert_eq!(sm.phase, FocusPhase::Idle);
        assert!(!sm.running);
        assert_eq!(sm.elapsed_secs, 0);

        // Switching back to Pomodoro resets mode, phase, and target cleanly
        let _ = sm.set_mode(FocusMode::Pomodoro);
        assert_eq!(sm.mode, FocusMode::Pomodoro);
        assert_eq!(sm.phase, FocusPhase::Idle);
        assert!(!sm.running);
        assert_eq!(sm.target_secs, 25 * 60);

        let tr = sm.start_focus(Some("t1".into()), Some("Task 1".into()));
        assert_eq!(sm.phase, FocusPhase::Focus);
        assert!(sm.running);
        assert_eq!(tr.len(), 1);
    }

    #[test]
    fn stop_with_save_and_mid_tick_switch_avoid_double_counting() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 25;
        let mut sm = FocusStateMachine::new(cfg);

        sm.start_focus(Some("a".into()), Some("Task A".into()));
        for _ in 0..180 {
            sm.tick_one_sec();
        }
        let seg1 = sm
            .switch_task_with_segment(Some("b".into()), Some("Task B".into()), 60)
            .expect("must save Task A segment >= 60s");
        assert_eq!(seg1.item_uid.as_deref(), Some("a"));
        assert_eq!(seg1.duration_secs, 180);
        // BL-185: Countdown elapsed_secs stays at 180 while segment_elapsed_secs resets to 0
        // so Task B does not double-count Task A's 180s.
        assert_eq!(sm.elapsed_secs, 180);
        assert_eq!(sm.segment_elapsed_secs, 0);
        assert!(sm.running);
        assert_eq!(sm.linked_item_uid.as_deref(), Some("b"));

        // Work 90s on Task B, then Stop & Save
        for _ in 0..90 {
            sm.tick_one_sec();
        }
        let (saved_b, _tr) = sm.stop_with_save(true);
        let seg2 = saved_b.expect("stop_with_save(true) must emit segment");
        assert_eq!(seg2.item_uid.as_deref(), Some("b"));
        assert_eq!(seg2.duration_secs, 90);
        assert_eq!(sm.phase, FocusPhase::Idle);
        assert_eq!(sm.elapsed_secs, 0);

        // Stop & Discard emits None
        sm.start_focus(Some("c".into()), Some("Task C".into()));
        for _ in 0..120 {
            sm.tick_one_sec();
        }
        let (discarded, _) = sm.stop_with_save(false);
        assert!(discarded.is_none());
        assert_eq!(sm.phase, FocusPhase::Idle);
    }

    #[test]
    fn test_skip_break_immediately_starts_next_focus_regardless_of_auto_pomo() {
        for auto_pomo in [false, true] {
            let mut cfg = FocusConfig::default();
            cfg.pomo_minutes = 2;
            cfg.short_break_minutes = 1;
            cfg.auto_pomo = auto_pomo;

            let mut sm = FocusStateMachine::new(cfg);
            sm.start_focus(Some("t1".into()), Some("Task".into()));
            for _ in 0..120 {
                sm.tick_one_sec();
            }
            assert_eq!(sm.phase, FocusPhase::ShortBreak);

            let tr = sm.skip_break();
            assert_eq!(sm.phase, FocusPhase::Focus);
            assert!(sm.running, "auto_pomo={auto_pomo} must still start Focus on skip_break");
            assert_eq!(sm.elapsed_secs, 0);
            assert_eq!(sm.target_secs, 120);
            assert_eq!(tr.len(), 2);
            assert_eq!(tr[0].signal, FocusSignal::BreakEnd { is_long: false });
            assert_eq!(tr[1].signal, FocusSignal::PomoStart);
        }
    }

    #[test]
    fn auto_break_tick_and_restore_runtime_state() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 1;
        cfg.short_break_minutes = 5;
        cfg.long_break_minutes = 15;
        cfg.long_break_interval = 4;
        cfg.auto_break = true;
        cfg.auto_pomo = true;

        // Tick path: auto_break starts ShortBreak running and counts down
        let mut sm = FocusStateMachine::new(cfg.clone());
        sm.start_focus(Some("t1".into()), Some("Focus".into()));
        for _ in 0..59 {
            assert!(sm.tick_one_sec().is_none());
        }
        let evt = sm.tick_one_sec().expect("focus completes");
        assert_eq!(evt.phase_finished, FocusPhase::Focus);
        assert_eq!(sm.phase, FocusPhase::ShortBreak);
        assert!(sm.running, "auto_break=true must keep running into break");
        assert_eq!(sm.remaining_secs_for_test(), 300);
        assert!(sm.tick_one_sec().is_none());
        assert_eq!(sm.remaining_secs_for_test(), 299);

        // Restore partial overflow into break
        let mut sm2 = FocusStateMachine::new(cfg.clone());
        sm2.start_focus(Some("t2".into()), Some("Task 2".into()));
        sm2.elapsed_secs = 50;
        let saved = sm2.export_runtime_state(1000);
        let mut sm2_r = FocusStateMachine::new(cfg.clone());
        let re = sm2_r.restore_runtime_state(saved, 1040).expect("expired focus");
        assert_eq!(sm2_r.phase, FocusPhase::ShortBreak);
        assert!(sm2_r.running);
        assert_eq!(sm2_r.elapsed_secs, 30);
        assert_eq!(re.transitions.len(), 2);
        assert_eq!(re.transitions[1].signal, FocusSignal::BreakStart { is_long: false });

        // Restore full overflow past break lands on Focus idle
        let mut sm3 = FocusStateMachine::new(cfg.clone());
        sm3.start_focus(Some("t3".into()), None);
        sm3.elapsed_secs = 50;
        let saved3 = sm3.export_runtime_state(1000);
        let mut sm3_r = FocusStateMachine::new(cfg.clone());
        let _ = sm3_r.restore_runtime_state(saved3, 1000 + 600);
        assert_eq!(sm3_r.phase, FocusPhase::Focus);
        assert!(!sm3_r.running);
        assert_eq!(sm3_r.elapsed_secs, 0);

        // Restore expired break with auto_pomo=true resumes Focus
        let mut smb = FocusStateMachine::new(cfg.clone());
        smb.phase = FocusPhase::ShortBreak;
        smb.target_secs = 300;
        smb.elapsed_secs = 290;
        smb.running = true;
        let savedb = smb.export_runtime_state(2000);
        let mut smb_r = FocusStateMachine::new(cfg);
        assert!(smb_r.restore_runtime_state(savedb, 2025).is_none());
        assert_eq!(smb_r.phase, FocusPhase::Focus);
        assert!(smb_r.running);
        assert_eq!(smb_r.elapsed_secs, 15);
    }

    #[test]
    fn zero_minute_config_is_clamped_to_one_minute() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 0;
        cfg.short_break_minutes = 0;
        cfg.long_break_minutes = 0;
        cfg.auto_break = true;
        let mut sm = FocusStateMachine::new(cfg);
        sm.start_focus(None, None);
        assert_eq!(sm.target_secs, 60);
        for _ in 0..60 {
            sm.tick_one_sec();
        }
        assert_eq!(sm.phase, FocusPhase::ShortBreak);
        assert_eq!(sm.target_secs, 60);
        assert!(sm.running);
    }

    #[test]
    fn bl162_set_mode_with_save_records_or_discards_segment() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 25;
        let mut sm = FocusStateMachine::new(cfg);

        // Focus -> Stopwatch with save=true emits completed segment and resets cleanly
        sm.start_focus(Some("t-pomo".into()), Some("Deep work".into()));
        for _ in 0..120 {
            sm.tick_one_sec();
        }
        let (saved_pomo, tr_pomo) = sm.set_mode_with_save(FocusMode::Stopwatch, true);
        let seg = saved_pomo.expect("expected saved focus segment");
        assert_eq!(seg.item_uid.as_deref(), Some("t-pomo"));
        assert_eq!(seg.mode, FocusMode::Pomodoro);
        assert_eq!(seg.phase_finished, FocusPhase::Focus);
        assert_eq!(seg.duration_secs, 120);
        assert!(tr_pomo.iter().any(|t| t.signal == FocusSignal::PomoStop));
        assert_eq!(sm.mode, FocusMode::Stopwatch);
        assert_eq!(sm.phase, FocusPhase::Idle);
        assert!(!sm.running);
        assert_eq!(sm.elapsed_secs, 0);

        // Stopwatch -> Pomodoro with save=true emits stopwatch segment
        sm.start_stopwatch(Some("t-sw".into()), Some("Stopwatch work".into()));
        for _ in 0..95 {
            sm.tick_one_sec();
        }
        let (saved_sw, _) = sm.set_mode_with_save(FocusMode::Pomodoro, true);
        let seg2 = saved_sw.expect("expected saved stopwatch segment");
        assert_eq!(seg2.item_uid.as_deref(), Some("t-sw"));
        assert_eq!(seg2.mode, FocusMode::Stopwatch);
        assert_eq!(seg2.phase_finished, FocusPhase::Stopwatch);
        assert_eq!(seg2.duration_secs, 95);
        assert_eq!(sm.mode, FocusMode::Pomodoro);
        assert_eq!(sm.target_secs, 25 * 60);

        // Focus -> Stopwatch with save=false discards elapsed work
        sm.start_focus(Some("t-disc".into()), Some("Discard me".into()));
        for _ in 0..60 {
            sm.tick_one_sec();
        }
        let (discarded, _) = sm.set_mode_with_save(FocusMode::Stopwatch, false);
        assert!(discarded.is_none());
        assert_eq!(sm.mode, FocusMode::Stopwatch);
        assert_eq!(sm.phase, FocusPhase::Idle);
        assert_eq!(sm.elapsed_secs, 0);
    }

    #[test]
    fn start_focus_with_duration_overrides_target_without_mutating_config() {
        let mut cfg = FocusConfig::default();
        cfg.pomo_minutes = 25;
        let mut sm = FocusStateMachine::new(cfg);
        let (_, tr) = sm.start_focus_with_duration(Some("t15".into()), Some("15m sprint".into()), 60, Some(900));
        assert!(sm.running);
        assert_eq!(sm.phase, FocusPhase::Focus);
        assert_eq!(sm.remaining_secs_for_test(), 900);
        assert_eq!(sm.config.pomo_minutes, 25);
        assert!(tr.iter().any(|t| t.signal == FocusSignal::PomoStart && t.duration_secs == 900));

        // Transitioning out of an active Stopwatch into a 15m Focus sprint saves stopwatch segment & honors override
        sm.start_stopwatch(Some("tsw".into()), Some("SW".into()));
        for _ in 0..75 {
            sm.tick_one_sec();
        }
        let (saved_sw, tr_sw) = sm.start_focus_with_duration(Some("t15b".into()), Some("15m sprint 2".into()), 60, Some(900));
        let seg = saved_sw.expect("expected prior stopwatch segment to be saved");
        assert_eq!(seg.phase_finished, FocusPhase::Stopwatch);
        assert_eq!(seg.duration_secs, 75);
        assert_eq!(sm.phase, FocusPhase::Focus);
        assert_eq!(sm.mode, FocusMode::Pomodoro);
        assert!(sm.running);
        assert_eq!(sm.remaining_secs_for_test(), 900);
        assert_eq!(sm.config.pomo_minutes, 25);
        assert!(tr_sw.iter().any(|t| t.signal == FocusSignal::PomoStart && t.duration_secs == 900));
    }
}

#[cfg(test)]
impl FocusStateMachine {
    fn remaining_secs_for_test(&self) -> u32 {
        self.target_secs.saturating_sub(self.elapsed_secs)
    }
}
