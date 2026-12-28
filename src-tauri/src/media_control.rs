use std::sync::{Mutex, OnceLock};
use ticklite_core::{SystemMediaSessionDto, SystemMediaSnapshotDto};

static PAUSED_BY_FOCUS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

#[cfg(target_os = "windows")]
mod win_smtc {
    use super::*;
    use std::collections::HashMap;
    use std::path::Path;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Storage::Streams::DataReader;

    const FILETIME_UNIX_EPOCH_DIFF_MS: i64 = 11_644_473_600_000;
    static THUMB_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

    fn get_cached_thumbnail(
        cache_key: &str,
        thumb_ref: Option<windows::Storage::Streams::IRandomAccessStreamReference>,
    ) -> Option<String> {
        let cache = THUMB_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(guard) = cache.lock() {
            if let Some(hit) = guard.get(cache_key) {
                return hit.clone();
            }
        }
        let fetched = thumb_ref.and_then(|t| read_thumbnail_data_url(&t));
        if let Ok(mut guard) = cache.lock() {
            if guard.len() >= 32 {
                guard.clear();
            }
            guard.insert(cache_key.to_string(), fetched.clone());
        }
        fetched
    }

    fn friendly_app_name(app_id: &str) -> String {
        let trimmed = app_id.trim();
        if trimmed.is_empty() {
            return "Неизвестное приложение".into();
        }
        let low = trimmed.to_ascii_lowercase();
        if low.contains("yandex") {
            return "Яндекс Музыка".into();
        }
        if low.contains("spotify") {
            return "Spotify".into();
        }
        if low.contains("telegram") {
            return "Telegram".into();
        }
        if low.contains("chrome") {
            return "Chrome".into();
        }
        if low.contains("msedge") || low.contains("microsoftedge") {
            return "Microsoft Edge".into();
        }
        if low.contains("firefox") {
            return "Firefox".into();
        }
        if low.contains("vlc") {
            return "VLC".into();
        }
        if low.contains("foobar") {
            return "foobar2000".into();
        }
        if low.contains("aimp") {
            return "AIMP".into();
        }
        if low.contains("zune") || low.contains("mediaplayer") {
            return "Media Player".into();
        }
        // AppUserModelID formats: "Package!App" or full path "C:\...\foo.exe"
        let base = if let Some((_, app)) = trimmed.split_once('!') {
            let pkg = trimmed.split('_').next().unwrap_or(app);
            pkg.rsplit('.').next().unwrap_or(pkg)
        } else {
            Path::new(trimmed)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(trimmed)
        };
        if base.trim().is_empty() {
            trimmed.to_string()
        } else {
            base.to_string()
        }
    }

    fn playback_status_str(status: GlobalSystemMediaTransportControlsSessionPlaybackStatus) -> &'static str {
        match status {
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => "playing",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => "paused",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped => "stopped",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened => "opened",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing => "changing",
            _ => "closed",
        }
    }

    fn is_own_ticklite_session(app_id: &str, title: &str) -> bool {
        let low_id = app_id.to_ascii_lowercase();
        let low_title = title.to_ascii_lowercase();
        if low_id.contains("ticklite") || low_id == "app.ticklite.client" {
            return true;
        }
        let is_webview_or_edge = low_id.contains("msedgewebview2")
            || low_id.contains("msedge")
            || low_id.contains("microsoftedge")
            || low_id.contains("webview");
        if is_webview_or_edge && low_title.contains("ticklite") {
            return true;
        }
        low_title.contains("ticklite —") || low_title.contains("ticklite - задачи")
    }

    type MtaJob = Box<
        dyn FnOnce(&mut Option<GlobalSystemMediaTransportControlsSessionManager>) + Send + 'static,
    >;
    static MTA_TX: OnceLock<Mutex<Option<std::sync::mpsc::Sender<MtaJob>>>> = OnceLock::new();

    fn spawn_mta_worker() -> std::sync::mpsc::Sender<MtaJob> {
        let (tx, rx) = std::sync::mpsc::channel::<MtaJob>();
        let _ = std::thread::Builder::new()
            .name("ticklite-smtc-mta".into())
            .spawn(move || {
                use windows::Win32::System::Com::{
                    CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED,
                };
                let com_hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let mut cached_mgr: Option<GlobalSystemMediaTransportControlsSessionManager> =
                    None;
                while let Ok(job) = rx.recv() {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        job(&mut cached_mgr);
                    }));
                }
                drop(cached_mgr);
                if com_hr.is_ok() {
                    unsafe { CoUninitialize() };
                }
            });
        tx
    }

    fn run_on_mta<T: Send + 'static>(
        f: impl FnOnce(&mut Option<GlobalSystemMediaTransportControlsSessionManager>) -> Result<T, String>
            + Send
            + 'static,
    ) -> Result<T, String> {
        let (resp_tx, resp_rx) = std::sync::mpsc::sync_channel(1);
        let job: MtaJob = Box::new(move |mgr_slot| {
            let _ = resp_tx.send(f(mgr_slot));
        });
        let slot = MTA_TX.get_or_init(|| Mutex::new(None));
        let mut guard = slot.lock().map_err(|_| "SMTC mutex poisoned".to_string())?;
        if guard.is_none() {
            *guard = Some(spawn_mta_worker());
        }
        if let Err(send_err) = guard.as_ref().unwrap().send(job) {
            let tx = spawn_mta_worker();
            tx.send(send_err.0)
                .map_err(|_| "WinRT SMTC worker stopped".to_string())?;
            *guard = Some(tx);
        }
        drop(guard);
        resp_rx
            .recv()
            .map_err(|_| "WinRT SMTC worker panicked".to_string())?
    }

    fn get_or_init_mgr(
        slot: &mut Option<GlobalSystemMediaTransportControlsSessionManager>,
    ) -> Result<GlobalSystemMediaTransportControlsSessionManager, String> {
        if let Some(ref mgr) = slot {
            return Ok(mgr.clone());
        }
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|e| format!("SMTC RequestAsync: {e}"))?
            .get()
            .map_err(|e| format!("SMTC Manager get: {e}"))?;
        *slot = Some(mgr.clone());
        Ok(mgr)
    }

    fn read_thumbnail_data_url(
        thumb_ref: &windows::Storage::Streams::IRandomAccessStreamReference,
    ) -> Option<String> {
        let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
        let raw_size = stream.Size().ok()?;
        if raw_size == 0 || raw_size > 512 * 1024 {
            return None;
        }
        let size = raw_size as u32;
        let input = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input).ok()?;
        let loaded = reader.LoadAsync(size).ok()?.get().ok()?;
        if loaded == 0 {
            return None;
        }
        let mut buf = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut buf).ok()?;
        let mime = stream
            .ContentType()
            .ok()
            .map(|s| s.to_string_lossy())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "image/png".to_string());
        Some(crate::attachments::encode_base64_data_url(&mime, &buf))
    }

    fn session_to_dto(
        sess: &GlobalSystemMediaTransportControlsSession,
        current_id: Option<&str>,
    ) -> Option<SystemMediaSessionDto> {
        let app_id = sess
            .SourceAppUserModelId()
            .ok()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        if is_own_ticklite_session(&app_id, "") {
            return None;
        }
        let pb_info = sess.GetPlaybackInfo().ok();
        let status = pb_info
            .as_ref()
            .and_then(|p| p.PlaybackStatus().ok())
            .map(playback_status_str)
            .unwrap_or("stopped")
            .to_string();
        let controls = pb_info.as_ref().and_then(|p| p.Controls().ok());
        let can_play = controls.as_ref().and_then(|c| c.IsPlayEnabled().ok()).unwrap_or(true);
        let can_pause = controls.as_ref().and_then(|c| c.IsPauseEnabled().ok()).unwrap_or(true);
        let can_next = controls.as_ref().and_then(|c| c.IsNextEnabled().ok()).unwrap_or(false);
        let can_previous = controls
            .as_ref()
            .and_then(|c| c.IsPreviousEnabled().ok())
            .unwrap_or(false);
        let can_seek = controls
            .as_ref()
            .and_then(|c| c.IsPlaybackPositionEnabled().ok())
            .unwrap_or(false);

        let playback_rate = pb_info
            .as_ref()
            .and_then(|p| p.PlaybackRate().ok())
            .and_then(|r| r.Value().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .map(|v| v.clamp(0.25, 4.0))
            .unwrap_or(1.0);

        let (title, artist, album, thumb_ref) = match sess
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.get().ok())
        {
            Some(props) => (
                props.Title().ok().map(|s| s.to_string_lossy()).unwrap_or_default(),
                props.Artist().ok().map(|s| s.to_string_lossy()).unwrap_or_default(),
                props.AlbumTitle().ok().map(|s| s.to_string_lossy()).unwrap_or_default(),
                props.Thumbnail().ok(),
            ),
            None => (String::new(), String::new(), String::new(), None),
        };
        if is_own_ticklite_session(&app_id, &title) {
            return None;
        }
        let thumb_key = format!("{app_id}|{title}|{artist}|{album}");
        let thumbnail_data_url = get_cached_thumbnail(&thumb_key, thumb_ref);

        let now_ms = chrono::Utc::now().timestamp_millis();
        let (position_secs, duration_secs) = match sess.GetTimelineProperties() {
            Ok(tl) => {
                let start = tl.StartTime().map(|d| (d.Duration as f64 / 10_000_000.0).max(0.0)).unwrap_or(0.0);
                let raw_pos = tl.Position().map(|d| (d.Duration as f64 / 10_000_000.0).max(0.0)).unwrap_or(0.0);
                let end = tl.EndTime().map(|d| (d.Duration as f64 / 10_000_000.0).max(0.0)).unwrap_or(0.0);
                let effective_pos = if status == "playing" {
                    let last_updated_ms = tl
                        .LastUpdatedTime()
                        .ok()
                        .map(|dt| (dt.UniversalTime / 10_000) - FILETIME_UNIX_EPOCH_DIFF_MS)
                        .unwrap_or(0);
                    if last_updated_ms > 0 && now_ms >= last_updated_ms {
                        let elapsed = ((now_ms - last_updated_ms) as f64 / 1000.0).min(86_400.0);
                        let extrapolated = raw_pos + elapsed * playback_rate;
                        if end > start {
                            extrapolated.clamp(start, end)
                        } else {
                            extrapolated.max(start)
                        }
                    } else {
                        raw_pos
                    }
                } else {
                    raw_pos
                };
                (effective_pos, end)
            }
            Err(_) => (0.0, 0.0),
        };

        Some(SystemMediaSessionDto {
            app_id: app_id.clone(),
            app_label: friendly_app_name(&app_id),
            title,
            artist,
            album,
            status,
            can_play,
            can_pause,
            can_next,
            can_previous,
            can_seek,
            position_secs,
            duration_secs,
            playback_rate,
            snapshot_epoch_ms: now_ms,
            thumbnail_data_url,
            is_current: current_id.map(|c| c == app_id).unwrap_or(false),
        })
    }

    pub fn get_snapshot() -> Result<SystemMediaSnapshotDto, String> {
        run_on_mta(|mgr_slot| {
            let mut mgr = get_or_init_mgr(mgr_slot)?;
            let list = match mgr.GetSessions() {
                Ok(l) => l,
                Err(_) => {
                    *mgr_slot = None;
                    mgr = get_or_init_mgr(mgr_slot)?;
                    mgr.GetSessions().map_err(|e| {
                        *mgr_slot = None;
                        format!("SMTC GetSessions: {e}")
                    })?
                }
            };
            // Normal idle desktop returns Err from GetCurrentSession(); never invalidate cache for it.
            let current_id = mgr
                .GetCurrentSession()
                .ok()
                .and_then(|s| s.SourceAppUserModelId().ok())
                .map(|s| s.to_string_lossy());
            let count = list.Size().unwrap_or(0);
            let mut sessions = Vec::new();
            for i in 0..count {
                if let Ok(sess) = list.GetAt(i) {
                    if let Some(dto) = session_to_dto(&sess, current_id.as_deref()) {
                        sessions.push(dto);
                    }
                }
            }
            // Prefer playing sessions first, then current session
            sessions.sort_by(|a, b| {
                let pa = if a.status == "playing" { 0 } else if a.is_current { 1 } else { 2 };
                let pb = if b.status == "playing" { 0 } else if b.is_current { 1 } else { 2 };
                pa.cmp(&pb)
            });
            Ok(SystemMediaSnapshotDto { sessions })
        })
    }

    pub fn control(app_id: Option<String>, action: String, position_secs: Option<i64>) -> Result<(), String> {
        run_on_mta(move |mgr_slot| {
            let mgr = get_or_init_mgr(mgr_slot)?;

            let target: Option<GlobalSystemMediaTransportControlsSession> = if let Some(ref want) = app_id {
                let list = mgr.GetSessions().map_err(|e| e.to_string())?;
                let mut matched = None;
                for i in 0..list.Size().unwrap_or(0) {
                    if let Ok(s) = list.GetAt(i) {
                        if s.SourceAppUserModelId()
                            .map(|id| id.to_string_lossy() == *want)
                            .unwrap_or(false)
                        {
                            matched = Some(s);
                            break;
                        }
                    }
                }
                matched
            } else {
                mgr.GetCurrentSession().ok()
            };

            let Some(sess) = target else {
                return Err("Активная медиа-сессия не найдена".into());
            };

            match action.as_str() {
                "play" => {
                    let _ = sess.TryPlayAsync().map_err(|e| e.to_string())?.get();
                }
                "pause" => {
                    let _ = sess.TryPauseAsync().map_err(|e| e.to_string())?.get();
                }
                "toggle" => {
                    let _ = sess.TryTogglePlayPauseAsync().map_err(|e| e.to_string())?.get();
                }
                "next" => {
                    let _ = sess.TrySkipNextAsync().map_err(|e| e.to_string())?.get();
                }
                "previous" => {
                    let _ = sess.TrySkipPreviousAsync().map_err(|e| e.to_string())?.get();
                }
                "stop" => {
                    let _ = sess.TryStopAsync().map_err(|e| e.to_string())?.get();
                }
                "seek" => {
                    let secs = position_secs.unwrap_or(0).max(0);
                    let _ = sess
                        .TryChangePlaybackPositionAsync(secs.saturating_mul(10_000_000))
                        .map_err(|e| e.to_string())?
                        .get();
                }
                other => return Err(format!("Неизвестное действие медиа: {other}")),
            }
            Ok(())
        })
    }

    pub fn pause_external() -> Result<usize, String> {
        run_on_mta(|mgr_slot| {
            let mgr = get_or_init_mgr(mgr_slot)?;
            let list = mgr.GetSessions().map_err(|e| e.to_string())?;
            let mut paused_ids = Vec::new();
            for i in 0..list.Size().unwrap_or(0) {
                if let Ok(sess) = list.GetAt(i) {
                    let app_id = sess
                        .SourceAppUserModelId()
                        .ok()
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    if is_own_ticklite_session(&app_id, "") {
                        continue;
                    }
                    let title = sess
                        .TryGetMediaPropertiesAsync()
                        .ok()
                        .and_then(|op| op.get().ok())
                        .and_then(|p| p.Title().ok())
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    if is_own_ticklite_session(&app_id, &title) {
                        continue;
                    }
                    let is_playing = sess
                        .GetPlaybackInfo()
                        .ok()
                        .and_then(|p| p.PlaybackStatus().ok())
                        .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                        .unwrap_or(false);
                    if is_playing {
                        if sess.TryPauseAsync().ok().and_then(|op| op.get().ok()).unwrap_or(false) {
                            paused_ids.push(app_id);
                        }
                    }
                }
            }
            let count = paused_ids.len();
            if !paused_ids.is_empty() {
                let lock = PAUSED_BY_FOCUS.get_or_init(|| Mutex::new(Vec::new()));
                if let Ok(mut g) = lock.lock() {
                    *g = paused_ids;
                }
            }
            Ok(count)
        })
    }

    pub fn resume_external() -> Result<usize, String> {
        let to_resume: Vec<String> = PAUSED_BY_FOCUS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if to_resume.is_empty() {
            return Ok(0);
        }
        run_on_mta(move |mgr_slot| {
            let mgr = get_or_init_mgr(mgr_slot)?;
            let list = mgr.GetSessions().map_err(|e| e.to_string())?;
            let mut resumed = 0usize;
            for i in 0..list.Size().unwrap_or(0) {
                if let Ok(sess) = list.GetAt(i) {
                    let app_id = sess
                        .SourceAppUserModelId()
                        .ok()
                        .map(|s| s.to_string_lossy())
                        .unwrap_or_default();
                    if to_resume.iter().any(|x| x == &app_id) {
                        if sess.TryPlayAsync().ok().and_then(|op| op.get().ok()).unwrap_or(false) {
                            resumed += 1;
                        }
                    }
                }
            }
            Ok(resumed)
        })
    }
}

pub fn get_system_media_snapshot() -> Result<SystemMediaSnapshotDto, String> {
    #[cfg(target_os = "windows")]
    {
        win_smtc::get_snapshot()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = &PAUSED_BY_FOCUS;
        Ok(SystemMediaSnapshotDto {
            sessions: Vec::new(),
        })
    }
}

pub fn control_system_media(
    app_id: Option<String>,
    action: String,
    position_secs: Option<i64>,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win_smtc::control(app_id, action, position_secs)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app_id, action, position_secs);
        Ok(())
    }
}

pub fn pause_external_media() -> Result<usize, String> {
    #[cfg(target_os = "windows")]
    {
        win_smtc::pause_external()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(0)
    }
}

pub fn resume_external_media() -> Result<usize, String> {
    #[cfg(target_os = "windows")]
    {
        win_smtc::resume_external()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(0)
    }
}
