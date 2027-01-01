use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use ticklite_core::{
    Database, DesktopWindowInfoDto, NotificationPrefsDto, WindowGroupDto, WindowGroupMemberDto,
    WindowGroupStatusDto, WindowPinResultDto,
};

use crate::diag;
use crate::SharedState;

const SHARED_BROWSER_ARGS: &str = "--process-per-site --js-flags=--max-old-space-size=128 --disable-features=msWebOOUI,msPdfOOUI,Translate,BackForwardCache --disable-background-networking --disable-component-update";
const DARK_BG: tauri::window::Color = tauri::window::Color(0x07, 0x07, 0x08, 255);
pub const APP_AUMID: &str = "app.ticklite.client";

static ACTIVE_HICONS: OnceLock<Mutex<HashMap<usize, usize>>> = OnceLock::new();
static ACTIVE_ICON_ID: OnceLock<RwLock<String>> = OnceLock::new();
static DATA_DIR_CACHE: OnceLock<PathBuf> = OnceLock::new();
static POPOUT_META: OnceLock<Mutex<HashMap<String, (String, String)>>> = OnceLock::new();
static POPOUT_SAVE_GEN: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
static GROUP_SHORTCUT_MAP: OnceLock<Mutex<HashMap<Shortcut, String>>> = OnceLock::new();
static BUILTIN_SHORTCUTS: OnceLock<(Shortcut, Shortcut, Shortcut, Shortcut)> = OnceLock::new();
static OBSIDIAN_SYNC_BUSY: AtomicBool = AtomicBool::new(false);
static OBSIDIAN_PREFS_DIRTY: AtomicBool = AtomicBool::new(true);
static OBSIDIAN_ENABLED_CACHE: AtomicBool = AtomicBool::new(false);

pub fn mark_obsidian_prefs_dirty() {
    OBSIDIAN_PREFS_DIRTY.store(true, Ordering::SeqCst);
}
static PENDING_TOASTS: OnceLock<Mutex<Vec<ToastOverlayPayload>>> = OnceLock::new();
static TOAST_OVERLAY_READY: AtomicBool = AtomicBool::new(false);
const TOAST_TTL_SECS: i64 = 90;

fn prune_toast_queue(
    q: &mut Vec<ToastOverlayPayload>,
    incoming_kind: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) {
    // 1) Drop any toast older than TOAST_TTL_SECS so stale alerts never replay later.
    q.retain(|t| {
        chrono::DateTime::parse_from_rfc3339(&t.created_at)
            .map(|dt| (now - dt.with_timezone(&chrono::Utc)).num_seconds() <= TOAST_TTL_SECS)
            .unwrap_or(true)
    });
    // 2) Pomodoro transitions strictly supersede older Pomodoro alerts.
    if incoming_kind.map(|k| k.starts_with("pomo")).unwrap_or(false) {
        q.retain(|t| !t.kind.starts_with("pomo"));
    } else if incoming_kind.is_none() {
        // When draining pending toasts on mount, keep only the newest Pomodoro toast if multiple exist.
        if let Some(last_pomo_idx) = q.iter().rposition(|t| t.kind.starts_with("pomo")) {
            let mut idx = 0usize;
            q.retain(|t| {
                let keep = !t.kind.starts_with("pomo") || idx == last_pomo_idx;
                idx += 1;
                keep
            });
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToastOverlayPayload {
    pub id: String,
    pub kind: String, // "reminder" | "pomo_focus_done" | "pomo_break_done" | "pomo" | "info"
    pub title: String,
    pub body: String,
    pub item_uid: Option<String>,
    pub reminder_id: Option<i64>,
    pub created_at: String,
    #[serde(default)]
    pub sound_kind: Option<String>,
    #[serde(default)]
    pub sound_volume: u32,
    #[serde(default = "default_true")]
    pub play_sound: bool,
    #[serde(default)]
    pub desc_preview: Option<String>,
    #[serde(default)]
    pub list_name: Option<String>,
    #[serde(default)]
    pub priority: Option<String>,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub checklist: Vec<ticklite_core::ChecklistItem>,
    #[serde(default)]
    pub subtasks: Vec<ticklite_core::ItemSummaryDto>,
}

const ICON_DEFAULT_ICO: &[u8] = include_bytes!("../icons/icon.ico");
const ICON_PLUM_GLOW: &[u8] = include_bytes!("../icons/variants/plum-glow.png");
const ICON_COBALT_GOLD: &[u8] = include_bytes!("../icons/variants/cobalt-gold.png");
const ICON_MINIMAL_WHITE: &[u8] = include_bytes!("../icons/variants/minimal-white.png");
const ICON_CIRCLE_CLASSIC: &[u8] = include_bytes!("../icons/variants/circle-classic.png");
const ICON_SOFT_GLASS: &[u8] = include_bytes!("../icons/variants/soft-glass.png");
const ICON_MONOCHROME_INK: &[u8] = include_bytes!("../icons/variants/monochrome-ink.png");

fn resolve_icon_bytes(icon_id: &str) -> &'static [u8] {
    match icon_id {
        "cobalt-gold" => ICON_COBALT_GOLD,
        "minimal-white" => ICON_MINIMAL_WHITE,
        "circle-classic" => ICON_CIRCLE_CLASSIC,
        "soft-glass" => ICON_SOFT_GLASS,
        "monochrome-ink" => ICON_MONOCHROME_INK,
        _ => ICON_PLUM_GLOW,
    }
}

/// Encodes a PNG payload into a true multi-size `.ico` container (16, 24, 32, 48, 64, 256)
/// so Windows taskbar/Alt-Tab/Explorer always pick a crisp native-size frame.
fn wrap_png_as_ico(png_bytes: &[u8]) -> Vec<u8> {
    let mut frames: Vec<(u32, Vec<u8>)> = Vec::new();
    if let Ok(decoded) = image::load_from_memory(png_bytes) {
        let sizes = [16u32, 24, 32, 48, 64, 256];
        for sz in sizes {
            let resized = decoded.resize_exact(sz, sz, image::imageops::FilterType::Lanczos3);
            let mut cursor = std::io::Cursor::new(Vec::new());
            if resized
                .write_to(&mut cursor, image::ImageFormat::Png)
                .is_ok()
            {
                frames.push((sz, cursor.into_inner()));
            }
        }
    }
    if frames.is_empty() {
        let (mut w, mut h) = (128u32, 128u32);
        if png_bytes.len() >= 24 && &png_bytes[0..8] == b"\x89PNG\r\n\x1a\n" && &png_bytes[12..16] == b"IHDR" {
            w = u32::from_be_bytes([png_bytes[16], png_bytes[17], png_bytes[18], png_bytes[19]]);
            h = u32::from_be_bytes([png_bytes[20], png_bytes[21], png_bytes[22], png_bytes[23]]);
        }
        frames.push((w.max(h).max(1), png_bytes.to_vec()));
    }

    let count = frames.len() as u16;
    let total_payload: usize = frames.iter().map(|(_, b)| b.len()).sum();
    let mut out = Vec::with_capacity(6 + 16 * frames.len() + total_payload);
    // ICONDIR (6 bytes)
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = (6 + 16 * frames.len()) as u32;
    for (sz, bytes) in &frames {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        out.push(dim);
        out.push(dim);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += bytes.len() as u32;
    }
    for (_, bytes) in &frames {
        out.extend_from_slice(bytes);
    }
    out
}

fn resolve_ico_bytes(icon_id: &str) -> Vec<u8> {
    if icon_id == "plum-glow" || icon_id.trim().is_empty() {
        return ICON_DEFAULT_ICO.to_vec();
    }
    wrap_png_as_ico(resolve_icon_bytes(icon_id))
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Must run BEFORE `tauri::Builder::default()` creates the main window so Windows binds
/// the process AppUserModelID cleanly on first taskbar registration.
pub fn init_process_aumid_early() {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
        let aumid_w = to_wide_null(APP_AUMID);
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(aumid_w.as_ptr());
        }
    }
}

#[cfg(target_os = "windows")]
fn write_aumid_registry(icon_path: &Path) {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, REG_SZ,
    };
    let subkey = to_wide_null(&format!("Software\\Classes\\AppUserModelId\\{APP_AUMID}"));
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey) == 0 && !hkey.is_null() {
            let name_key = to_wide_null("DisplayName");
            let name_val = to_wide_null("TickLite");
            RegSetValueExW(
                hkey,
                name_key.as_ptr(),
                0,
                REG_SZ,
                name_val.as_ptr() as *const u8,
                (name_val.len() * 2) as u32,
            );
            let uri_key = to_wide_null("IconUri");
            let uri_val = to_wide_null(&icon_path.display().to_string());
            RegSetValueExW(
                hkey,
                uri_key.as_ptr(),
                0,
                REG_SZ,
                uri_val.as_ptr() as *const u8,
                (uri_val.len() * 2) as u32,
            );
            RegCloseKey(hkey);
        }
    }
}

#[cfg(target_os = "windows")]
fn notify_shell_icon_changed() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
    }
}

#[cfg(target_os = "windows")]
fn sync_ticklite_shortcut_icons_async(ico_path: PathBuf) {
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        let userprof = std::env::var("USERPROFILE").unwrap_or_default();
        let taskbar_lnk = PathBuf::from(&appdata)
            .join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar\\TickLite.lnk");
        let desktop_lnk = PathBuf::from(&userprof).join("Desktop\\ticklite.exe.lnk");
        let ico_str = ico_path.display().to_string().replace('\'', "''");
        let mut cmds: Vec<String> = Vec::new();
        for lnk in [taskbar_lnk, desktop_lnk] {
            if lnk.is_file() {
                let p = lnk.display().to_string().replace('\'', "''");
                cmds.push(format!(
                    "$l=$s.CreateShortcut('{p}'); if ($l.IconLocation -ne '{ico_str},0') {{ $l.IconLocation='{ico_str},0'; $l.Save() }}"
                ));
            }
        }
        if cmds.is_empty() {
            return;
        }
        let script = format!("$s=New-Object -ComObject WScript.Shell; {}", cmds.join("; "));
        let _ = std::process::Command::new("powershell.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .output();
    });
}

#[cfg(target_os = "windows")]
fn ensure_start_menu_shortcut_async(ico_path: PathBuf) {
    std::thread::spawn(move || {
        use windows::core::{GUID, HSTRING, Interface, PROPVARIANT};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let Ok(exe) = std::env::current_exe() else { return };
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        if appdata.trim().is_empty() {
            return;
        }
        let programs_dir = PathBuf::from(&appdata).join("Microsoft\\Windows\\Start Menu\\Programs");
        let _ = std::fs::create_dir_all(&programs_dir);
        let lnk_path = programs_dir.join("TickLite.lnk");

        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let res: Result<(), String> = (|| {
                let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("CoCreateInstance ShellLink: {e}"))?;
                let exe_h = HSTRING::from(exe.to_string_lossy().as_ref());
                let ico_h = HSTRING::from(ico_path.to_string_lossy().as_ref());
                sl.SetPath(&exe_h).map_err(|e| format!("SetPath: {e}"))?;
                sl.SetIconLocation(&ico_h, 0).map_err(|e| format!("SetIconLocation: {e}"))?;
                sl.SetDescription(&HSTRING::from("TickLite — Local-First Tasks & Focus"))
                    .map_err(|e| format!("SetDescription: {e}"))?;
                if let Some(dir) = exe.parent() {
                    let _ = sl.SetWorkingDirectory(&HSTRING::from(dir.to_string_lossy().as_ref()));
                }
                let store: IPropertyStore = sl.cast().map_err(|e| format!("cast IPropertyStore: {e}"))?;
                // PKEY_AppUserModel_ID = {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, pid 5
                let pkey = PROPERTYKEY {
                    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
                    pid: 5,
                };
                let prop = PROPVARIANT::from(APP_AUMID);
                store.SetValue(&pkey, &prop).map_err(|e| format!("SetValue AUMID: {e}"))?;
                store.Commit().map_err(|e| format!("Commit IPropertyStore: {e}"))?;
                let pf: IPersistFile = sl.cast().map_err(|e| format!("cast IPersistFile: {e}"))?;
                let lnk_h = HSTRING::from(lnk_path.to_string_lossy().as_ref());
                pf.Save(&lnk_h, true).map_err(|e| format!("Save .lnk: {e}"))?;
                Ok(())
            })();
            if let Err(e) = res {
                diag::log_err("desktop.start_menu_lnk", &e);
            }
            if com.is_ok() {
                CoUninitialize();
            }
        }
    });
}

pub fn register_windows_aumid(data_dir: &Path, icon_id: &str) {
    let _ = DATA_DIR_CACHE.set(data_dir.to_path_buf());
    let lock = ACTIVE_ICON_ID.get_or_init(|| RwLock::new(icon_id.to_string()));
    if let Ok(mut g) = lock.write() {
        *g = icon_id.to_string();
    }
    let bytes = resolve_icon_bytes(icon_id);
    let _ = std::fs::write(data_dir.join("active-icon.png"), bytes);
    let ico_path = data_dir.join("active-icon.ico");
    let _ = std::fs::write(&ico_path, resolve_ico_bytes(icon_id));
    #[cfg(target_os = "windows")]
    {
        init_process_aumid_early();
        write_aumid_registry(&ico_path);
        ensure_start_menu_shortcut_async(ico_path);
        notify_shell_icon_changed();
    }
}

#[cfg(target_os = "windows")]
fn set_win32_icons_for_window(win: &WebviewWindow, png_bytes: &[u8]) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, DestroyIcon, SendMessageW, SetClassLongPtrW, GCLP_HICON,
        GCLP_HICONSM, HICON, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR, WM_SETICON,
    };
    let Ok(raw_hwnd) = win.hwnd() else {
        return;
    };
    let hwnd_key = raw_hwnd.0 as usize;
    let hwnd = raw_hwnd.0 as HWND;

    let make_sized_png = |sz: u32| -> Option<Vec<u8>> {
        let decoded = image::load_from_memory(png_bytes).ok()?;
        let resized = decoded.resize_exact(sz, sz, image::imageops::FilterType::Lanczos3);
        let mut cursor = std::io::Cursor::new(Vec::new());
        resized.write_to(&mut cursor, image::ImageFormat::Png).ok()?;
        Some(cursor.into_inner())
    };
    let big_bytes = make_sized_png(128);
    let small_bytes = make_sized_png(32);
    let big_ref = big_bytes.as_deref().unwrap_or(png_bytes);
    let small_ref = small_bytes.as_deref().unwrap_or(png_bytes);

    unsafe {
        let hicon_big: HICON = CreateIconFromResourceEx(
            big_ref.as_ptr(),
            big_ref.len() as u32,
            1,
            0x0003_0000,
            0,
            0,
            LR_DEFAULTCOLOR,
        );
        let hicon_small: HICON = CreateIconFromResourceEx(
            small_ref.as_ptr(),
            small_ref.len() as u32,
            1,
            0x0003_0000,
            0,
            0,
            LR_DEFAULTCOLOR,
        );
        if hicon_big.is_null() && hicon_small.is_null() {
            diag::log_err("desktop.create_hicon", &"CreateIconFromResourceEx returned null");
            return;
        }
        let use_big = if !hicon_big.is_null() { hicon_big } else { hicon_small };
        let use_small = if !hicon_small.is_null() { hicon_small } else { hicon_big };
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, use_big as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, use_small as isize);
        SetClassLongPtrW(hwnd, GCLP_HICON, use_big as isize);
        SetClassLongPtrW(hwnd, GCLP_HICONSM, use_small as isize);

        let store = ACTIVE_HICONS.get_or_init(|| Mutex::new(HashMap::new()));
        if let Ok(mut map) = store.lock() {
            if let Some(old_big) = map.insert(hwnd_key, use_big as usize) {
                if old_big != 0 && old_big != use_big as usize && old_big != use_small as usize {
                    DestroyIcon(old_big as HICON);
                }
            }
            let small_key = hwnd_key.wrapping_add(1usize << (usize::BITS - 1));
            if let Some(old_sm) = map.insert(small_key, use_small as usize) {
                if old_sm != 0 && old_sm != use_small as usize && old_sm != use_big as usize {
                    DestroyIcon(old_sm as HICON);
                }
            }
        }
    }
}

pub fn apply_active_icon_to_window(win: &WebviewWindow) {
    let icon_id = ACTIVE_ICON_ID
        .get()
        .and_then(|l| l.read().ok().map(|s| s.clone()))
        .unwrap_or_else(|| "plum-glow".to_string());
    let bytes = resolve_icon_bytes(&icon_id);
    if let Ok(img) = tauri::image::Image::from_bytes(bytes) {
        if let Err(e) = win.set_icon(img) {
            diag::log_err("desktop.set_win_icon", &e);
        }
    }
    #[cfg(target_os = "windows")]
    set_win32_icons_for_window(win, bytes);
}

pub fn apply_app_icon(app: &AppHandle, icon_id: &str) -> Result<(), String> {
    let lock = ACTIVE_ICON_ID.get_or_init(|| RwLock::new(icon_id.to_string()));
    if let Ok(mut g) = lock.write() {
        *g = icon_id.to_string();
    }
    let bytes = resolve_icon_bytes(icon_id);
    if let Some(dir) = DATA_DIR_CACHE.get() {
        let _ = std::fs::write(dir.join("active-icon.png"), bytes);
        let ico_path = dir.join("active-icon.ico");
        let _ = std::fs::write(&ico_path, resolve_ico_bytes(icon_id));
        #[cfg(target_os = "windows")]
        {
            write_aumid_registry(&ico_path);
            notify_shell_icon_changed();
            ensure_start_menu_shortcut_async(ico_path.clone());
            sync_ticklite_shortcut_icons_async(ico_path);
        }
    }

    let img = tauri::image::Image::from_bytes(bytes).map_err(|e| e.to_string())?;
    for (label, win) in app.webview_windows() {
        if label == "window_dock" || label == "toast_overlay" {
            continue;
        }
        if let Err(e) = win.set_icon(img.clone()) {
            diag::log_err("desktop.set_win_icon", &e);
        }
        #[cfg(target_os = "windows")]
        set_win32_icons_for_window(&win, bytes);
    }
    if let Some(tray) = app.tray_by_id("main-tray") {
        if let Err(e) = tray.set_icon(Some(img)) {
            diag::log_err("desktop.set_tray_icon", &e);
        }
    }
    Ok(())
}

pub fn show_or_recreate_main(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("TickLite")
        .decorations(false)
        .disable_drag_drop_handler()
        .browser_accelerator_keys(cfg!(debug_assertions))
        .visible(false)
        .inner_size(1240.0, 800.0)
        .min_inner_size(640.0, 520.0)
        .background_color(DARK_BG)
        .additional_browser_args(SHARED_BROWSER_ARGS)
        .resizable(true);
    match builder.build() {
        Ok(win) => {
            apply_active_icon_to_window(&win);
            let _ = win.show();
            let _ = win.set_focus();
        }
        Err(e) => {
            diag::log_err("desktop.recreate_main", &e);
        }
    }
}

pub fn popout_label_for(target_kind: &str, target_id: &str) -> String {
    let mut hasher = DefaultHasher::new();
    target_kind.hash(&mut hasher);
    target_id.hash(&mut hasher);
    format!("popout_{}_{:x}", target_kind, hasher.finish())
}

pub fn toggle_window_in_group_by_label(
    app: &AppHandle,
    state: &SharedState,
    group_id: &str,
    window_label: &str,
) -> Result<Vec<WindowGroupDto>, String> {
    let all = enumerate_desktop_windows(app);
    let win_info = all
        .iter()
        .find(|w| w.kind == "ticklite" && w.label.as_deref() == Some(window_label))
        .ok_or_else(|| format!("Окно не найдено: {window_label}"))?;

    let mut grp = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_window_group(group_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Группа не найдена: {group_id}"))?
    };

    let tk = win_info.target_kind.as_deref().unwrap_or("main");
    let tid = win_info.target_id.as_deref().unwrap_or("main");
    let existing_idx = grp.windows.iter().position(|m| {
        m.kind == "ticklite"
            && m.target_kind.as_deref().unwrap_or("main") == tk
            && m.target_id.as_deref().unwrap_or("main") == tid
    });
    if let Some(idx) = existing_idx {
        grp.windows.remove(idx);
    } else {
        grp.windows.push(desktop_win_to_member(win_info));
    }

    let groups = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        db.save_window_group(grp).map_err(|e| e.to_string())?;
        db.list_window_groups().map_err(|e| e.to_string())?
    };
    sync_window_group_hotkeys(app, &groups);
    let _ = app.emit("window_groups:changed", group_id);
    Ok(groups)
}

pub fn quick_create_group_for_window_label(
    app: &AppHandle,
    state: &SharedState,
    name: &str,
    window_label: &str,
) -> Result<WindowGroupDto, String> {
    let all = enumerate_desktop_windows(app);
    let win_info = all
        .iter()
        .find(|w| w.kind == "ticklite" && w.label.as_deref() == Some(window_label))
        .ok_or_else(|| format!("Окно не найдено: {window_label}"))?;

    let member = desktop_win_to_member(win_info);
    let clean_name = if name.trim().is_empty() {
        win_info.title.trim().to_string()
    } else {
        name.trim().to_string()
    };
    let (saved, all_groups) = {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let saved = db
            .save_window_group(WindowGroupDto {
                id: String::new(),
                name: clean_name,
                hotkey: String::new(),
                sort_order: 0,
                windows: vec![member],
                ..Default::default()
            })
            .map_err(|e| e.to_string())?;
        let all = db.list_window_groups().map_err(|e| e.to_string())?;
        (saved, all)
    };
    sync_window_group_hotkeys(app, &all_groups);
    let _ = app.emit("window_groups:changed", &saved.id);
    Ok(saved)
}

#[derive(Debug, Clone, Copy)]
pub struct PopoutBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

fn clamp_bounds_to_monitors(
    app: &AppHandle,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    min_w: u32,
    min_h: u32,
) -> (i32, i32, u32, u32) {
    let safe_w = w.max(min_w).min(3840);
    let safe_h = h.max(min_h).min(2160);
    if let Ok(monitors) = app.available_monitors() {
        if !monitors.is_empty() {
            let cx = x + (safe_w as i32) / 2;
            let cy = y + (safe_h as i32) / 2;
            let chosen = monitors
                .iter()
                .find(|m| {
                    let mp = m.position();
                    let ms = m.size();
                    cx >= mp.x
                        && cx < mp.x + ms.width as i32
                        && cy >= mp.y
                        && cy < mp.y + ms.height as i32
                })
                .or_else(|| monitors.first());
            if let Some(m) = chosen {
                let mp = m.position();
                let ms = m.size();
                let scale = m.scale_factor().max(1.0);
                let phys_min_w = ((min_w as f64) * scale).round() as u32;
                let phys_min_h = ((min_h as f64) * scale).round() as u32;
                let eff_w = w.max(phys_min_w).min(3840);
                let eff_h = h.max(phys_min_h).min(2160);
                let clamped_w = eff_w.min(ms.width.max(phys_min_w));
                let clamped_h = eff_h.min(ms.height.max(phys_min_h));
                let max_x = mp.x + (ms.width as i32 - clamped_w as i32).max(0);
                let max_y = mp.y + (ms.height as i32 - clamped_h as i32).max(0);
                let clamped_x = x.clamp(mp.x, max_x);
                let clamped_y = y.clamp(mp.y, max_y);
                return (clamped_x, clamped_y, clamped_w, clamped_h);
            }
        }
    }
    (x, y, safe_w, safe_h)
}

fn apply_tauri_window_bounds(
    app: &AppHandle,
    win: &tauri::WebviewWindow,
    b: PopoutBounds,
    min_w: u32,
    min_h: u32,
    always_on_top: bool,
) {
    let (cx, cy, cw, ch) = clamp_bounds_to_monitors(app, b.x, b.y, b.width, b.height, min_w, min_h);
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        if let Ok(raw) = win.hwnd() {
            let hwnd = raw.0 as HWND;
            restore_window_geometry_win32(hwnd, cx, cy, cw, ch, b.maximized, always_on_top);
            let (ax, ay, aw, ah, amax) = capture_window_geometry(hwnd);
            diag::log_trace(
                "window_groups",
                "geometry_audit",
                "Restored TickLite window outer rect",
                serde_json::json!({
                    "phase": "restore",
                    "label": win.label(),
                    "target": [cx, cy, cw, ch, b.maximized],
                    "actual": [ax, ay, aw, ah, amax],
                    "dx": ax - cx,
                    "dy": ay - cy,
                    "dw": aw as i64 - cw as i64,
                    "dh": ah as i64 - ch as i64,
                }),
            );
            return;
        }
    }
    if win.is_minimized().unwrap_or(false) {
        let _ = win.unminimize();
    }
    let _ = win.set_always_on_top(always_on_top);
    if b.maximized {
        let _ = win.show();
        if !win.is_maximized().unwrap_or(false) {
            let _ = win.maximize();
        }
    } else {
        if win.is_maximized().unwrap_or(false) {
            let _ = win.unmaximize();
        }
        let _ = win.set_size(tauri::PhysicalSize::new(cw, ch));
        let _ = win.set_position(tauri::PhysicalPosition::new(cx, cy));
        let _ = win.show();
        let _ = win.set_position(tauri::PhysicalPosition::new(cx, cy));
    }
}

pub fn update_popout_target(label: &str, target_kind: &str, target_id: &str) {
    let meta_store = POPOUT_META.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut m) = meta_store.lock() {
        m.insert(label.to_string(), (target_kind.to_string(), target_id.to_string()));
    }
}

pub fn is_window_maximized(app: &AppHandle, label: &str) -> Result<bool, String> {
    let win = app
        .get_webview_window(label)
        .ok_or_else(|| format!("Окно не найдено: {label}"))?;
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;
        if let Ok(raw) = win.hwnd() {
            return Ok(unsafe { IsZoomed(raw.0 as HWND) != 0 });
        }
    }
    win.is_maximized().map_err(|e| e.to_string())
}

pub fn window_control_action(app: &AppHandle, label: &str, action: &str) -> Result<bool, String> {
    let win = app
        .get_webview_window(label)
        .ok_or_else(|| format!("Окно не найдено: {label}"))?;
    match action {
        "minimize" => {
            if let Err(e) = win.minimize() {
                diag::log_err("window_controls.minimize", &e);
                #[cfg(target_os = "windows")]
                {
                    use windows_sys::Win32::Foundation::HWND;
                    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_MINIMIZE};
                    if let Ok(raw) = win.hwnd() {
                        unsafe {
                            ShowWindow(raw.0 as HWND, SW_MINIMIZE);
                        }
                    }
                }
            }
            Ok(false)
        }
        "toggle_maximize" => {
            #[cfg(target_os = "windows")]
            {
                use windows_sys::Win32::Foundation::HWND;
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    GetWindowLongW, IsZoomed, SetWindowLongW, SetWindowPos, ShowWindow, GWL_STYLE,
                    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
                    SW_MAXIMIZE, SW_RESTORE, WS_MAXIMIZEBOX,
                };
                let raw = win.hwnd().map_err(|e| e.to_string())?;
                let hwnd = raw.0 as HWND;
                let was_zoomed = unsafe { IsZoomed(hwnd) != 0 };
                let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 };
                if (style & WS_MAXIMIZEBOX) == 0 {
                    unsafe {
                        SetWindowLongW(hwnd, GWL_STYLE, (style | WS_MAXIMIZEBOX) as i32);
                        SetWindowPos(
                            hwnd,
                            std::ptr::null_mut(),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                        );
                    }
                }
                let cmd = if was_zoomed { SW_RESTORE } else { SW_MAXIMIZE };
                let _ = unsafe { ShowWindow(hwnd, cmd) };
                let now_zoomed = unsafe { IsZoomed(hwnd) != 0 };
                diag::log_trace(
                    "window_controls",
                    "toggle_maximize",
                    "Executed native maximize toggle",
                    serde_json::json!({
                        "label": label,
                        "was_zoomed": was_zoomed,
                        "now_zoomed": now_zoomed,
                    }),
                );
                return Ok(now_zoomed);
            }
            #[cfg(not(target_os = "windows"))]
            {
                let was_max = win.is_maximized().unwrap_or(false);
                if was_max {
                    win.unmaximize().map_err(|e| e.to_string())?;
                } else {
                    win.maximize().map_err(|e| e.to_string())?;
                }
                Ok(win.is_maximized().unwrap_or(!was_max))
            }
        }
        "close" => {
            win.close().map_err(|e| e.to_string())?;
            Ok(false)
        }
        "focus" => {
            let _ = win.unminimize();
            let _ = win.show();
            #[cfg(target_os = "windows")]
            {
                use windows_sys::Win32::Foundation::HWND;
                use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    AllowSetForegroundWindow, BringWindowToTop, GetForegroundWindow,
                    GetWindowThreadProcessId, IsIconic, SetForegroundWindow, ShowWindow,
                    ASFW_ANY, SW_RESTORE,
                };
                if let Ok(raw) = win.hwnd() {
                    let hwnd = raw.0 as HWND;
                    unsafe {
                        let _ = AllowSetForegroundWindow(ASFW_ANY);
                        if IsIconic(hwnd) != 0 {
                            let _ = ShowWindow(hwnd, SW_RESTORE);
                        }
                        let fg = GetForegroundWindow();
                        let cur_tid = GetCurrentThreadId();
                        let fg_tid = if !fg.is_null() {
                            GetWindowThreadProcessId(fg, std::ptr::null_mut())
                        } else {
                            0
                        };
                        let attached = fg_tid != 0 && fg_tid != cur_tid
                            && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
                        let _ = BringWindowToTop(hwnd);
                        let _ = SetForegroundWindow(hwnd);
                        if attached {
                            let _ = AttachThreadInput(cur_tid, fg_tid, 0);
                        }
                    }
                }
            }
            resume_webview(&win);
            let _ = win.set_focus();
            Ok(true)
        }
        other => Err(format!("Неизвестное действие управления окном: {other}")),
    }
}

fn bring_window_to_front(win: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::System::Threading::AttachThreadInput;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, BringWindowToTop, GetForegroundWindow,
            GetWindowThreadProcessId, IsIconic, SetForegroundWindow, ShowWindow,
            ASFW_ANY, SW_RESTORE,
        };
        if let Ok(raw) = win.hwnd() {
            let hwnd = raw.0 as HWND;
            unsafe {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                if IsIconic(hwnd) != 0 {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let fg = GetForegroundWindow();
                let target_tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
                let fg_tid = if !fg.is_null() {
                    GetWindowThreadProcessId(fg, std::ptr::null_mut())
                } else {
                    0
                };
                let attached = target_tid != 0
                    && fg_tid != 0
                    && target_tid != fg_tid
                    && AttachThreadInput(target_tid, fg_tid, 1) != 0;
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
                if attached {
                    let _ = AttachThreadInput(target_tid, fg_tid, 0);
                }
            }
        }
    }
    let _ = win.set_focus();
}

pub fn open_popout_window(
    app: &AppHandle,
    target_kind: &str,
    target_id: &str,
    title: &str,
    always_on_top: bool,
    spacious: bool,
) -> Result<String, String> {
    let bounds = if spacious && target_kind == "item" {
        let (lw, lh, px, py) = app
            .primary_monitor()
            .ok()
            .flatten()
            .map(|m| {
                let s = m.scale_factor().max(1.0);
                let mw = m.size().width as f64 / s;
                let mh = m.size().height as f64 / s;
                let w = (mw * 0.55).clamp(720.0, 1120.0);
                let h = (mh * 0.85).clamp(640.0, 960.0);
                let x = m.position().x + ((m.size().width as f64 - w * s) / 2.0).round() as i32;
                let y = m.position().y + ((m.size().height as f64 - h * s) / 2.0).round() as i32;
                ((w * s).round() as u32, (h * s).round() as u32, x, y)
            })
            .unwrap_or((860, 760, 120, 80));
        Some(PopoutBounds { x: px, y: py, width: lw, height: lh, maximized: false })
    } else {
        None
    };
    open_popout_window_with_bounds(app, target_kind, target_id, title, always_on_top, bounds)
}

pub fn open_popout_window_with_bounds(
    app: &AppHandle,
    target_kind: &str,
    target_id: &str,
    title: &str,
    always_on_top: bool,
    bounds: Option<PopoutBounds>,
) -> Result<String, String> {
    let label = popout_label_for(target_kind, target_id);
    if let Some(win) = app.get_webview_window(&label) {
        if let Some(b) = bounds {
            apply_tauri_window_bounds(app, &win, b, 360, 380, always_on_top);
        } else {
            let _ = win.unminimize();
        }
        resume_webview(&win);
        let _ = win.show();
        bring_window_to_front(&win);
        return Ok(label);
    }

    let encoded_id = url_hash_encode(target_id);
    let route = match target_kind {
        "pomo-mini" => "index.html#popout/pomo-mini".to_string(),
        "calendar" => "index.html#popout/calendar".to_string(),
        "pomodoro" => "index.html#popout/pomodoro".to_string(),
        "habits" => "index.html#popout/habits".to_string(),
        "window-group-editor" => format!("index.html#popout/window-group-editor/{encoded_id}"),
        "view" => format!("index.html#popout/view/{encoded_id}"),
        _ => format!("index.html#popout/item/{encoded_id}"),
    };

    let (w, h, min_w, min_h) = match target_kind {
        "pomo-mini" => (280.0, 108.0, 240.0, 92.0),
        "calendar" => (1120.0, 760.0, 720.0, 500.0),
        "pomodoro" => (680.0, 640.0, 420.0, 460.0),
        "habits" => (840.0, 660.0, 520.0, 460.0),
        "window-group-editor" => (600.0, 620.0, 440.0, 420.0),
        "view" => (860.0, 700.0, 520.0, 440.0),
        _ => (540.0, 680.0, 360.0, 380.0),
    };
    let scale_hint = bounds
        .and_then(|b| {
            let cx = b.x + (b.width as i32) / 2;
            let cy = b.y + (b.height as i32) / 2;
            app.available_monitors().ok().and_then(|mons| {
                mons.into_iter()
                    .find(|m| {
                        let mp = m.position();
                        let ms = m.size();
                        cx >= mp.x && cx < mp.x + ms.width as i32 && cy >= mp.y && cy < mp.y + ms.height as i32
                    })
                    .map(|m| m.scale_factor())
            })
        })
        .or_else(|| app.primary_monitor().ok().flatten().map(|m| m.scale_factor()))
        .unwrap_or(1.0)
        .max(1.0);
    let (init_w, init_h) = if let Some(b) = bounds {
        let lw = ((b.width as f64) / scale_hint).max(min_w).min(3840.0);
        let lh = ((b.height as f64) / scale_hint).max(min_h).min(2160.0);
        (lw, lh)
    } else {
        (w, h)
    };

    let meta_store = POPOUT_META.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut m) = meta_store.lock() {
        m.insert(
            label.clone(),
            (target_kind.to_string(), target_id.to_string()),
        );
    }

    let display_title = if title.trim().is_empty() {
        "TickLite".to_string()
    } else if title.contains("TickLite") {
        title.to_string()
    } else {
        format!("{title} — TickLite")
    };

    let win = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(route.into()))
        .title(&display_title)
        .decorations(false)
        .disable_drag_drop_handler()
        .browser_accelerator_keys(cfg!(debug_assertions))
        .visible(false)
        .inner_size(init_w, init_h)
        .min_inner_size(min_w, min_h)
        .always_on_top(always_on_top)
        .background_color(DARK_BG)
        .additional_browser_args(SHARED_BROWSER_ARGS)
        .resizable(true)
        .build()
        .map_err(|e| {
            if let Ok(mut m) = meta_store.lock() {
                m.remove(&label);
            }
            diag::log_err("desktop.open_popout_window", &e);
            e.to_string()
        })?;
    {
        let destroyed_label = label.clone();
        let ev_app = app.clone();
        let ev_kind = target_kind.to_string();
        let ev_id = target_id.to_string();
        let ev_win = win.clone();
        win.on_window_event(move |event| match event {
            tauri::WindowEvent::Destroyed => {
                if let Some(store) = POPOUT_META.get() {
                    if let Ok(mut m) = store.lock() {
                        m.remove(&destroyed_label);
                    }
                }
                if let Some(gens) = POPOUT_SAVE_GEN.get() {
                    if let Ok(mut g) = gens.lock() {
                        g.remove(&destroyed_label);
                    }
                }
                if let Some(suspended) = SUSPENDED_POPOUTS.get() {
                    if let Ok(mut s) = suspended.lock() {
                        if s.remove(&destroyed_label) {
                            SUSPENDED_COUNT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                }
            }
            tauri::WindowEvent::Focused(true) => {
                if !ev_win.is_minimized().unwrap_or(false) {
                    resume_webview(&ev_win);
                }
            }
            tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => {
                if matches!(event, tauri::WindowEvent::Resized(_))
                    && !ev_win.is_minimized().unwrap_or(false)
                {
                    resume_webview(&ev_win);
                }
                let gens = POPOUT_SAVE_GEN.get_or_init(|| Mutex::new(HashMap::new()));
                let next_gen = if let Ok(mut g) = gens.lock() {
                    let entry = g.entry(destroyed_label.clone()).or_insert(0);
                    *entry = entry.wrapping_add(1);
                    *entry
                } else {
                    return;
                };
                let app_bg = ev_app.clone();
                let lbl_bg = destroyed_label.clone();
                let kind_bg = ev_kind.clone();
                let id_bg = ev_id.clone();
                let win_bg = ev_win.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(600));
                    let still_latest = POPOUT_SAVE_GEN
                        .get()
                        .and_then(|g| g.lock().ok())
                        .and_then(|m| m.get(&lbl_bg).copied())
                        == Some(next_gen);
                    if !still_latest {
                        return;
                    }
                    if win_bg.is_minimized().unwrap_or(false) || !win_bg.is_visible().unwrap_or(false) {
                        return;
                    }
                    persist_ticklite_window_geometry_in_groups(&app_bg, &win_bg, &kind_bg, &id_bg);
                });
            }
            _ => {}
        });
    }
    if let Some(b) = bounds {
        apply_tauri_window_bounds(app, &win, b, min_w as u32, min_h as u32, always_on_top);
        apply_active_icon_to_window(&win);
        bring_window_to_front(&win);
    } else {
        apply_active_icon_to_window(&win);
        let _ = win.show();
        bring_window_to_front(&win);
    }
    Ok(label)
}

pub fn toggle_window_pin(app: &AppHandle, label: &str, pinned: bool) -> Result<bool, String> {
    if let Some(win) = app.get_webview_window(label) {
        win.set_always_on_top(pinned).map_err(|e| e.to_string())?;
        return Ok(pinned);
    }
    Err(format!("window not found: {label}"))
}

#[cfg(target_os = "windows")]
fn apply_pin_to_hwnd(hwnd: isize, pinned: bool) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    };
    if hwnd == 0 {
        return;
    }
    unsafe {
        let insert_after = if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
        SetWindowPos(
            hwnd as HWND,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn pin_window_group(
    app: &AppHandle,
    state: &SharedState,
    group_id: &str,
    pinned: bool,
) -> Result<WindowPinResultDto, String> {
    let mut grp = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_window_group(group_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Группа не найдена: {group_id}"))?
    };

    let mut affected = 0usize;
    let ext_wins = enumerate_desktop_windows(app);
    let mut claimed = std::collections::HashSet::new();
    for m in &mut grp.windows {
        m.always_on_top = pinned;
        if m.kind == "ticklite" {
            let label = match (m.target_kind.as_deref(), m.target_id.as_deref()) {
                (Some("main"), _) | (None, None) | (Some(_), None) => "main".to_string(),
                (Some(tk), Some(tid)) => popout_label_for(tk, tid),
                (None, Some(tid)) => tid.to_string(),
            };
            if let Some(w) = app.get_webview_window(&label) {
                if w.set_always_on_top(pinned).is_ok() {
                    affected += 1;
                }
            }
        } else {
            #[cfg(target_os = "windows")]
            if let Some(h) = resolve_member_hwnd(app, m, &ext_wins, &claimed) {
                claimed.insert(h);
                apply_pin_to_hwnd(h, pinned);
                affected += 1;
            }
        }
    }
    let gname = grp.name.clone();
    if let Ok(mut db) = state.db.lock() {
        let _ = db.save_window_group(grp);
    }
    #[cfg(target_os = "windows")]
    if let Some(dock) = app.get_webview_window("window_dock") {
        apply_dock_noactivate_style(&dock, false);
    }
    let _ = app.emit("window_groups:changed", group_id);
    let _ = app.emit(
        "window:pin-changed",
        serde_json::json!({
            "pinned": pinned,
            "group_id": group_id,
            "group_name": gname,
            "affected_count": affected
        }),
    );
    Ok(WindowPinResultDto {
        pinned,
        group_name: Some(gname),
        affected_count: affected,
    })
}

pub fn toggle_window_pin_smart(
    app: &AppHandle,
    state: &SharedState,
    label: &str,
    pinned: bool,
) -> Result<WindowPinResultDto, String> {
    let (target_kind, target_id) = if label == "main" {
        ("main".to_string(), "main".to_string())
    } else {
        let meta = POPOUT_META.get_or_init(|| Mutex::new(HashMap::new()));
        meta.lock()
            .ok()
            .and_then(|m| m.get(label).cloned())
            .unwrap_or_else(|| ("main".to_string(), label.to_string()))
    };

    let matching_group_id: Option<String> = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let groups = db.list_window_groups().unwrap_or_default();
        groups
            .into_iter()
            .find(|g| {
                g.windows.iter().any(|m| {
                    m.kind == "ticklite"
                        && m.target_kind.as_deref().unwrap_or("main") == target_kind
                        && m.target_id.as_deref().unwrap_or("main") == target_id
                })
            })
            .map(|g| g.id)
    };

    if let Some(gid) = matching_group_id {
        return pin_window_group(app, state, &gid, pinned);
    }

    toggle_window_pin(app, label, pinned)?;
    let _ = app.emit(
        "window:pin-changed",
        serde_json::json!({
            "pinned": pinned,
            "label": label,
            "affected_count": 1
        }),
    );
    Ok(WindowPinResultDto {
        pinned,
        group_name: None,
        affected_count: 1,
    })
}

fn url_hash_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

// ============================================================================
// Floating Window Groups Mini-Dock (`window_dock`)
// ============================================================================

#[cfg(target_os = "windows")]
const DOCK_SUBCLASS_ID: usize = 0x544C_444B; // "TLDK"

#[cfg(target_os = "windows")]
unsafe extern "system" fn dock_clamp_subclass_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    uid_subclass: usize,
    _dw_ref_data: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_MOVING, WM_NCDESTROY};

    if msg == WM_MOVING && lparam != 0 {
        let prc = lparam as *mut RECT;
        let r = *prc;
        let w = (r.right - r.left).max(1);
        let h = (r.bottom - r.top).max(1);
        let (cx, cy) = clamp_rect_to_work_area(r.left, r.top, w as u32, h as u32);
        (*prc).left = cx;
        (*prc).top = cy;
        (*prc).right = cx + w;
        (*prc).bottom = cy + h;
        return 1;
    }
    if msg == WM_NCDESTROY {
        let _ = RemoveWindowSubclass(hwnd, Some(dock_clamp_subclass_proc), uid_subclass);
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

#[cfg(target_os = "windows")]
fn install_dock_clamp_subclass(win: &WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::SetWindowSubclass;
    if let Ok(raw) = win.hwnd() {
        let hwnd = raw.0 as HWND;
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(dock_clamp_subclass_proc), DOCK_SUBCLASS_ID, 0);
        }
    }
}

#[cfg(target_os = "windows")]
fn apply_dock_noactivate_style(win: &WebviewWindow, show_noactivate: bool) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    if let Ok(raw) = win.hwnd() {
        let hwnd = raw.0 as HWND;
        unsafe {
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
            let next = (ex as u32) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            if show_noactivate {
                flags |= SWP_SHOWWINDOW;
            }
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        }
    }
    install_dock_clamp_subclass(win);
}

pub fn sync_window_dock_visibility(app: &AppHandle, visible: bool, saved_pos: Option<(i32, i32)>) {
    if !visible {
        if let Some(dock) = app.get_webview_window("window_dock") {
            let _ = dock.close();
        }
        return;
    }

    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    let dock_w_phys = (280.0 * scale).round() as u32;
    let dock_h_phys = (36.0 * scale).round() as u32;

    let (def_x, def_y) = {
        #[cfg(target_os = "windows")]
        {
            use windows_sys::Win32::Foundation::RECT;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetSystemMetrics, SystemParametersInfoW, SM_CXSCREEN, SPI_GETWORKAREA,
            };
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rc as *mut RECT as *mut _, 0) };
            let (base_x, base_y) = if ok != 0 && rc.right > rc.left {
                let center_x = rc.left + ((rc.right - rc.left) - dock_w_phys as i32) / 2;
                (center_x, rc.top + (10.0 * scale).round() as i32)
            } else {
                let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
                ((sw / 2).saturating_sub(dock_w_phys as i32 / 2), 10)
            };
            let (raw_x, raw_y) = saved_pos.unwrap_or((base_x, base_y));
            clamp_rect_to_work_area(raw_x, raw_y, dock_w_phys, dock_h_phys)
        }
        #[cfg(not(target_os = "windows"))]
        {
            saved_pos.unwrap_or((480, 10))
        }
    };

    if let Some(dock) = app.get_webview_window("window_dock") {
        // BL-178: Never reset an already-open dock back to saved_pos during unrelated window openings.
        // Only clamp its actual current position if genuinely off-screen (e.g. monitor disconnected).
        #[cfg(target_os = "windows")]
        {
            if let (Ok(pos), Ok(sz)) = (dock.outer_position(), dock.outer_size()) {
                let (cx, cy) = clamp_rect_to_work_area(pos.x, pos.y, sz.width.max(90), sz.height.max(30));
                if (cx - pos.x).abs() > 1 || (cy - pos.y).abs() > 1 {
                    let _ = dock.set_position(tauri::PhysicalPosition::new(cx, cy));
                }
            }
            let is_vis = dock.is_visible().unwrap_or(false);
            apply_dock_noactivate_style(&dock, !is_vis);
        }
        #[cfg(not(target_os = "windows"))]
        let _ = dock.show();
        return;
    }

    let builder = WebviewWindowBuilder::new(app, "window_dock", WebviewUrl::App("index.html#popout/window-dock".into()))
        .title("TickLite Dock")
        .decorations(false)
        .transparent(true)
        .browser_accelerator_keys(cfg!(debug_assertions))
        .visible(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .shadow(false)
        .inner_size(200.0, 96.0)
        .min_inner_size(90.0, 30.0)
        .additional_browser_args(SHARED_BROWSER_ARGS);

    match builder.build() {
        Ok(dock) => {
            let _ = dock.set_position(tauri::PhysicalPosition::new(def_x, def_y));
            #[cfg(target_os = "windows")]
            apply_dock_noactivate_style(&dock, true);
            #[cfg(not(target_os = "windows"))]
            let _ = dock.show();
        }
        Err(e) => {
            diag::log_err("desktop.open_window_dock", &e);
        }
    }
}

pub fn resize_window_dock(app: &AppHandle, width: f64, height: f64) -> Result<(), String> {
    if let Some(dock) = app.get_webview_window("window_dock") {
        let w = width.clamp(90.0, 1240.0);
        let h = height.clamp(30.0, 760.0);
        dock.set_size(tauri::LogicalSize::new(w, h))
            .map_err(|e| e.to_string())?;
        #[cfg(target_os = "windows")]
        if let (Ok(pos), Ok(sz)) = (dock.outer_position(), dock.outer_size()) {
            let (cx, cy) = clamp_rect_to_work_area(pos.x, pos.y, sz.width.max(90), sz.height.max(30));
            if (cx - pos.x).abs() > 1 || (cy - pos.y).abs() > 1 {
                let _ = dock.set_position(tauri::PhysicalPosition::new(cx, cy));
            }
        }
    }
    Ok(())
}

pub fn show_and_recenter_window_dock(app: &AppHandle, state: &SharedState) -> Result<(), String> {
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    let (cx, cy) = {
        #[cfg(target_os = "windows")]
        {
            use windows_sys::Win32::Foundation::RECT;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetSystemMetrics, SystemParametersInfoW, SM_CXSCREEN, SPI_GETWORKAREA,
            };
            let w_phys = (280.0 * scale).round() as i32;
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rc as *mut RECT as *mut _, 0) };
            if ok != 0 && rc.right > rc.left {
                (rc.left + ((rc.right - rc.left) - w_phys) / 2, rc.top + (12.0 * scale).round() as i32)
            } else {
                let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
                ((sw / 2).saturating_sub(w_phys / 2), 12)
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            (480, 12)
        }
    };

    {
        let mut db = state.db.lock().map_err(|e| e.to_string())?;
        let mut prefs = db.get_app_prefs().unwrap_or_default();
        prefs.show_window_dock = true;
        db.save_app_prefs(&prefs).map_err(|e| e.to_string())?;
        db.set_setting("window_dock_pos", &format!("{cx},{cy}"))
            .map_err(|e| e.to_string())?;
    }

    if let Some(dock) = app.get_webview_window("window_dock") {
        let _ = dock.set_position(tauri::PhysicalPosition::new(cx, cy));
        #[cfg(target_os = "windows")]
        apply_dock_noactivate_style(&dock, true);
        #[cfg(not(target_os = "windows"))]
        let _ = dock.show();
    } else {
        sync_window_dock_visibility(app, true, Some((cx, cy)));
    }
    let _ = app.emit("items:changed", "prefs");
    Ok(())
}

pub fn minimize_all_window_groups(app: &AppHandle, state: &SharedState) -> Result<usize, String> {
    let groups = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_window_groups().map_err(|e| e.to_string())?
    };
    let statuses = compute_window_groups_status(app, &groups);
    let mut minimized = 0usize;
    for st in statuses {
        if st.open_count > 0 && st.state != "closed" {
            if let Ok(_) = toggle_window_group_by_id(app, state, &st.id, Some("main"), Some("hide")) {
                minimized += 1;
            }
        }
    }
    clear_last_active_group_id(None);
    let _ = app.emit("window_groups:changed", "all");
    Ok(minimized)
}

pub fn close_all_windows_except_main(
    app: &AppHandle,
    state: &SharedState,
    minimize_only: bool,
) -> Result<usize, String> {
    // Snapshot live positions of every open group member before hiding/closing popouts.
    let groups = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_window_groups().map_err(|e| e.to_string())?
    };
    for grp in groups {
        let refreshed = refresh_group_layout_from_desktop(app, grp);
        if let Ok(mut db) = state.db.lock() {
            let _ = db.save_window_group(refreshed);
        }
    }

    let mut affected = 0usize;
    let windows = app.webview_windows();
    for (label, win) in windows {
        if matches!(label.as_str(), "main" | "window_dock") {
            continue;
        }
        if minimize_only {
            if label == "toast_overlay" {
                continue;
            }
            if win.minimize().is_ok() {
                affected += 1;
            }
        } else {
            if label == "toast_overlay" {
                TOAST_OVERLAY_READY.store(false, Ordering::SeqCst);
            }
            try_suspend_webview(&win);
            let destroyed = win.destroy().is_ok() || win.close().is_ok();
            if destroyed {
                cleanup_popout_tracking(&label);
                affected += 1;
            }
        }
    }
    if !minimize_only {
        trim_ticklite_webview2_working_sets();
    }
    clear_last_active_group_id(None);
    let _ = app.emit("window_groups:changed", "all");
    Ok(affected)
}

fn cleanup_popout_tracking(label: &str) {
    if let Some(store) = POPOUT_META.get() {
        if let Ok(mut m) = store.lock() {
            m.remove(label);
        }
    }
    if let Some(gens) = POPOUT_SAVE_GEN.get() {
        if let Ok(mut g) = gens.lock() {
            g.remove(label);
        }
    }
    if let Some(suspended) = SUSPENDED_POPOUTS.get() {
        if let Ok(mut s) = suspended.lock() {
            if s.remove(label) {
                SUSPENDED_COUNT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}

/// Safely trims working sets ONLY for this `ticklite.exe` process and descendant
/// `msedgewebview2.exe` processes owned by `std::process::id()` (never external browsers).
fn trim_ticklite_webview2_working_sets() {
    #[cfg(target_os = "windows")]
    {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(700));
            use std::collections::{HashMap, HashSet};
            use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
            use windows_sys::Win32::System::Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                TH32CS_SNAPPROCESS,
            };
            use windows_sys::Win32::System::Threading::{
                GetCurrentProcess, OpenProcess, SetProcessWorkingSetSize,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
            };
            let self_pid = std::process::id();
            unsafe {
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
                if snap == INVALID_HANDLE_VALUE || snap.is_null() {
                    return;
                }
                let mut children: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
                let mut entry: PROCESSENTRY32W = std::mem::zeroed();
                entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                if Process32FirstW(snap, &mut entry) != 0 {
                    loop {
                        let end = entry
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.szExeFile.len());
                        let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
                        children
                            .entry(entry.th32ParentProcessID)
                            .or_default()
                            .push((entry.th32ProcessID, name));
                        if Process32NextW(snap, &mut entry) == 0 {
                            break;
                        }
                    }
                }
                CloseHandle(snap);

                let mut queue = vec![self_pid];
                let mut visited = HashSet::new();
                visited.insert(self_pid);
                while let Some(pid) = queue.pop() {
                    if let Some(kids) = children.get(&pid) {
                        for (kpid, kname) in kids {
                            if visited.insert(*kpid) {
                                queue.push(*kpid);
                                if kname == "msedgewebview2.exe" {
                                    let hproc = OpenProcess(
                                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                                        0,
                                        *kpid,
                                    );
                                    if !hproc.is_null() {
                                        let _ = SetProcessWorkingSetSize(
                                            hproc,
                                            usize::MAX,
                                            usize::MAX,
                                        );
                                        CloseHandle(hproc);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
    }
}

// ============================================================================
// Branded Always-On-Top Toast Overlay & Unified Notification Dispatcher
// ============================================================================

const TOAST_W_LOGICAL: f64 = 360.0;
const TOAST_H_LOGICAL: f64 = 196.0;
const TOAST_H_RICH_LOGICAL: f64 = 292.0;

fn toast_desired_height(payload: &ToastOverlayPayload) -> f64 {
    if payload.desc_preview.is_some()
        || !payload.checklist.is_empty()
        || !payload.subtasks.is_empty()
    {
        TOAST_H_RICH_LOGICAL
    } else {
        TOAST_H_LOGICAL
    }
}

pub fn take_pending_toasts() -> Vec<ToastOverlayPayload> {
    TOAST_OVERLAY_READY.store(true, Ordering::SeqCst);
    let lock = PENDING_TOASTS.get_or_init(|| Mutex::new(Vec::new()));
    lock.lock()
        .map(|mut q| {
            let mut items = std::mem::take(&mut *q);
            prune_toast_queue(&mut items, None, chrono::Utc::now());
            items
        })
        .unwrap_or_default()
}

pub fn hide_toast_overlay(app: &AppHandle) {
    TOAST_OVERLAY_READY.store(false, Ordering::SeqCst);
    let lock = PENDING_TOASTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut q) = lock.lock() {
        prune_toast_queue(&mut q, Some("pomo"), chrono::Utc::now());
        q.clear();
    }
    if let Some(win) = app.get_webview_window("toast_overlay") {
        let _ = win.close();
    }
}

pub fn resize_toast_overlay(app: &AppHandle, height_logical: f64) -> Result<(), String> {
    let clamped_h = height_logical.clamp(120.0, 520.0);
    if let Some(win) = app.get_webview_window("toast_overlay") {
        let primary_scale = app
            .primary_monitor()
            .ok()
            .flatten()
            .map(|m| m.scale_factor())
            .unwrap_or(1.0);
        let scale = win.scale_factor().unwrap_or(primary_scale);
        let (phys_x, phys_y) = toast_overlay_physical_position(scale, clamped_h);
        win.set_size(tauri::LogicalSize::new(TOAST_W_LOGICAL, clamped_h))
            .map_err(|e| e.to_string())?;
        win.set_position(tauri::PhysicalPosition::new(phys_x, phys_y))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn toast_overlay_physical_position(scale: f64, h_logical: f64) -> (i32, i32) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SystemParametersInfoW, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA,
        };
        let s = if scale.is_finite() && scale > 0.5 { scale } else { 1.0 };
        let w_phys = (TOAST_W_LOGICAL * s).round() as i32;
        let h_phys = (h_logical * s).round() as i32;
        let margin = (16.0 * s).round() as i32;
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rc as *mut RECT as *mut _, 0) };
        if ok != 0 && rc.right > rc.left + 100 && rc.bottom > rc.top + 100 {
            let max_x = (rc.right - w_phys).max(rc.left);
            let max_y = (rc.bottom - h_phys).max(rc.top);
            let phys_x = (rc.right - w_phys - margin).clamp(rc.left, max_x);
            let phys_y = (rc.bottom - h_phys - margin).clamp(rc.top, max_y);
            return (phys_x, phys_y);
        }
        let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let sh = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        return ((sw - w_phys - margin).max(16), (sh - h_phys - margin - 48).max(16));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = scale;
        (900, 560)
    }
}

pub fn push_toast_overlay(app: &AppHandle, payload: ToastOverlayPayload) {
    let primary_scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);

    let h_logical = toast_desired_height(&payload);
    if let Some(win) = app.get_webview_window("toast_overlay") {
        let scale = win.scale_factor().unwrap_or(primary_scale);
        let (phys_x, phys_y) = toast_overlay_physical_position(scale, h_logical);
        let _ = win.set_size(tauri::LogicalSize::new(TOAST_W_LOGICAL, h_logical));
        let _ = win.set_position(tauri::PhysicalPosition::new(phys_x, phys_y));
        if TOAST_OVERLAY_READY.load(Ordering::SeqCst) {
            // Window is mounted & listening: emit directly and keep PENDING_TOASTS clean.
            if let Ok(mut q) = PENDING_TOASTS.get_or_init(|| Mutex::new(Vec::new())).lock() {
                prune_toast_queue(&mut q, Some(&payload.kind), chrono::Utc::now());
            }
            let _ = app.emit("toast_overlay:push", &payload);
        } else if let Ok(mut q) = PENDING_TOASTS.get_or_init(|| Mutex::new(Vec::new())).lock() {
            prune_toast_queue(&mut q, Some(&payload.kind), chrono::Utc::now());
            q.push(payload.clone());
            if q.len() > 4 {
                let drain = q.len() - 4;
                q.drain(..drain);
            }
        }
        #[cfg(target_os = "windows")]
        apply_dock_noactivate_style(&win, true);
        #[cfg(not(target_os = "windows"))]
        let _ = win.show();
        return;
    }

    TOAST_OVERLAY_READY.store(false, Ordering::SeqCst);
    let lock = PENDING_TOASTS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut q) = lock.lock() {
        prune_toast_queue(&mut q, Some(&payload.kind), chrono::Utc::now());
        q.push(payload.clone());
        if q.len() > 4 {
            let drain = q.len() - 4;
            q.drain(..drain);
        }
    }

    let builder = WebviewWindowBuilder::new(
        app,
        "toast_overlay",
        WebviewUrl::App("index.html#popout/toast-overlay".into()),
    )
    .title("TickLite Уведомление")
    .decorations(false)
    .browser_accelerator_keys(cfg!(debug_assertions))
    .visible(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .shadow(false)
    .inner_size(TOAST_W_LOGICAL, h_logical)
    .min_inner_size(320.0, 110.0)
    .background_color(DARK_BG)
    .additional_browser_args(SHARED_BROWSER_ARGS);

    match builder.build() {
        Ok(win) => {
            win.on_window_event(|event| {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    TOAST_OVERLAY_READY.store(false, Ordering::SeqCst);
                }
            });
            let scale = win.scale_factor().unwrap_or(primary_scale);
            let (phys_x, phys_y) = toast_overlay_physical_position(scale, h_logical);
            let _ = win.set_size(tauri::LogicalSize::new(TOAST_W_LOGICAL, h_logical));
            let _ = win.set_position(tauri::PhysicalPosition::new(phys_x, phys_y));
            #[cfg(target_os = "windows")]
            apply_dock_noactivate_style(&win, true);
            #[cfg(not(target_os = "windows"))]
            let _ = win.show();
        }
        Err(e) => {
            diag::log_err("desktop.open_toast_overlay", &e);
        }
    }
}

pub fn dispatch_desktop_notification(
    app: &AppHandle,
    notif_prefs: &NotificationPrefsDto,
    title: &str,
    body: &str,
    item_uid: Option<String>,
    reminder_id: Option<i64>,
    kind: &str,
    sound_override: Option<&str>,
    due_ctx: Option<&ticklite_core::db::DueReminderDto>,
) -> bool {
    let main_focused = app
        .get_webview_window("main")
        .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) && w.is_focused().unwrap_or(false))
        .unwrap_or(false);

    let (show_overlay, show_system) = match notif_prefs.mode.as_str() {
        "in_app" => (!main_focused, false),
        "system" => (false, true),
        "both" => (true, true),
        "off" => (false, false),
        _ /* "auto" | "smart" */ => (!main_focused, false),
    };

    let sound_kind = sound_override
        .map(|s| s.to_string())
        .unwrap_or_else(|| notif_prefs.ringtone.clone());
    // Single-source sound ownership: ToastOverlay plays the custom ringtone if shown;
    // system notification avoids duplicating audio when overlay is visible.
    let overlay_plays_sound = show_overlay && sound_kind != "mute";
    let allow_details = notif_prefs.show_details != "hide";
    let rich_ctx = if allow_details { due_ctx } else { None };

    if show_overlay {
        push_toast_overlay(
            app,
            ToastOverlayPayload {
                id: format!("toast_{}", uuid::Uuid::now_v7().simple()),
                kind: kind.to_string(),
                title: title.to_string(),
                body: body.to_string(),
                item_uid,
                reminder_id,
                created_at: chrono::Utc::now().to_rfc3339(),
                sound_kind: Some(sound_kind),
                sound_volume: notif_prefs.volume,
                play_sound: overlay_plays_sound,
                desc_preview: rich_ctx.and_then(|d| d.desc_preview.clone()),
                list_name: rich_ctx.and_then(|d| d.list_name.clone()),
                priority: rich_ctx.map(|d| d.priority.clone()),
                due_at: rich_ctx.and_then(|d| d.due_at.clone()),
                checklist: rich_ctx.map(|d| d.checklist.clone()).unwrap_or_default(),
                subtasks: rich_ctx.map(|d| d.subtasks.clone()).unwrap_or_default(),
            },
        );
    }
    if show_system {
        if let Err(e) = app.notification().builder().title(title).body(body).show() {
            diag::log_err("desktop.system_notification", &e);
        }
    }
    overlay_plays_sound || show_system
}

// ============================================================================
// Window Groups Engine (TickLite + External OS Windows, Z-order & Geometry)
// ============================================================================

#[cfg(target_os = "windows")]
fn win32_window_rect(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32, u32, u32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe {
        if GetWindowRect(hwnd, &mut rc) != 0 {
            let w = (rc.right - rc.left).max(120) as u32;
            let h = (rc.bottom - rc.top).max(40) as u32;
            return (rc.left, rc.top, w, h);
        }
    }
    (80, 80, 900, 680)
}

#[cfg(target_os = "windows")]
fn win32_exe_info(hwnd: windows_sys::Win32::Foundation::HWND) -> (String, String) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return (String::new(), String::new());
        }
        let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if hproc.is_null() {
            return (String::new(), String::new());
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(hproc, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(hproc);
        if ok == 0 || size == 0 {
            return (String::new(), String::new());
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        let name = Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        (name, full)
    }
}

#[cfg(target_os = "windows")]
fn win32_class_and_title(hwnd: windows_sys::Win32::Foundation::HWND) -> (String, String) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowTextW};
    unsafe {
        let mut cbuf = [0u16; 256];
        let clen = GetClassNameW(hwnd, cbuf.as_mut_ptr(), cbuf.len() as i32);
        let cls = if clen > 0 {
            String::from_utf16_lossy(&cbuf[..clen as usize])
        } else {
            String::new()
        };
        let mut tbuf = [0u16; 512];
        let tlen = GetWindowTextW(hwnd, tbuf.as_mut_ptr(), tbuf.len() as i32);
        let title = if tlen > 0 {
            String::from_utf16_lossy(&tbuf[..tlen as usize])
        } else {
            String::new()
        };
        (cls, title)
    }
}

fn persist_ticklite_window_geometry_in_groups(
    app: &AppHandle,
    win: &WebviewWindow,
    target_kind: &str,
    target_id: &str,
) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
        let Ok(raw) = win.hwnd() else { return };
        let hwnd = raw.0 as HWND;
        if unsafe { IsIconic(hwnd) != 0 } {
            return;
        }
        let (gx, gy, gw, gh, gmax) = capture_window_geometry(hwnd);
        let Some(state) = app.try_state::<SharedState>() else { return };
        let Ok(mut db) = state.db.lock() else { return };
        let Ok(groups) = db.list_window_groups() else { return };
        for mut grp in groups {
            let mut changed = false;
            for m in &mut grp.windows {
                if m.kind == "ticklite"
                    && m.target_kind.as_deref().unwrap_or("main") == target_kind
                    && m.target_id.as_deref().unwrap_or("main") == target_id
                {
                    if (m.x - gx).abs() > 1
                        || (m.y - gy).abs() > 1
                        || m.width.abs_diff(gw) > 1
                        || m.height.abs_diff(gh) > 1
                        || m.maximized != gmax
                        || m.hwnd != Some(hwnd as isize)
                    {
                        m.hwnd = Some(hwnd as isize);
                        m.x = gx;
                        m.y = gy;
                        m.width = gw;
                        m.height = gh;
                        m.maximized = gmax;
                        changed = true;
                    }
                }
            }
            if changed {
                if let Err(e) = db.save_window_group(grp) {
                    diag::log_err("window_groups.autosave_geometry", &e);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, win, target_kind, target_id);
    }
}

#[cfg(target_os = "windows")]
fn get_dwm_frame_insets(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut ext = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(hwnd, &mut rc) != 0
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut ext as *mut RECT as *mut _,
                std::mem::size_of::<RECT>() as u32,
            ) == 0
            && ext.right > ext.left
            && ext.bottom > ext.top
        {
            let il = (ext.left - rc.left).clamp(0, 24);
            let it = (ext.top - rc.top).clamp(0, 24);
            let ir = (rc.right - ext.right).clamp(0, 24);
            let ib = (rc.bottom - ext.bottom).clamp(0, 24);
            return (il, it, ir, ib);
        }
    }
    (0, 0, 0, 0)
}

#[cfg(target_os = "windows")]
fn expand_visible_rect_for_setwindowpos(
    hwnd: windows_sys::Win32::Foundation::HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> (i32, i32, i32, i32) {
    let (il, it, ir, ib) = get_dwm_frame_insets(hwnd);
    (x - il, y - it, w + il + ir, h + it + ib)
}

#[cfg(target_os = "windows")]
fn capture_window_geometry(hwnd: windows_sys::Win32::Foundation::HWND) -> (i32, i32, u32, u32, bool) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, GetWindowRect, IsIconic, IsZoomed, SW_SHOWMAXIMIZED, WINDOWPLACEMENT,
        WPF_RESTORETOMAXIMIZED,
    };
    unsafe {
        let iconic = IsIconic(hwnd) != 0;
        let zoomed = IsZoomed(hwnd) != 0;
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
        let has_wp = GetWindowPlacement(hwnd, &mut wp) != 0;
        let maximized = zoomed
            || (has_wp && (wp.showCmd == SW_SHOWMAXIMIZED as u32 || (wp.flags & WPF_RESTORETOMAXIMIZED) != 0));
        if !iconic && !zoomed {
            let mut ext = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut ext as *mut RECT as *mut _,
                std::mem::size_of::<RECT>() as u32,
            ) == 0
                && ext.right > ext.left
                && ext.bottom > ext.top
            {
                let w = (ext.right - ext.left).max(120) as u32;
                let h = (ext.bottom - ext.top).max(50) as u32;
                return (ext.left, ext.top, w, h, false);
            }
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetWindowRect(hwnd, &mut rc) != 0 {
                let w = (rc.right - rc.left).max(120) as u32;
                let h = (rc.bottom - rc.top).max(50) as u32;
                return (rc.left, rc.top, w, h, false);
            }
        }
        if has_wp {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let (mut dx, mut dy) = (0i32, 0i32);
            if !hmon.is_null() {
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(hmon, &mut mi) != 0 {
                    dx = mi.rcWork.left - mi.rcMonitor.left;
                    dy = mi.rcWork.top - mi.rcMonitor.top;
                }
            }
            let (il, it, ir, ib) = get_dwm_frame_insets(hwnd);
            let n = wp.rcNormalPosition;
            let left = n.left + dx + il;
            let top = n.top + dy + it;
            let w = (n.right - n.left - il - ir).max(120) as u32;
            let h = (n.bottom - n.top - it - ib).max(50) as u32;
            return (left, top, w, h, maximized);
        }
        let (x, y, w, h) = win32_window_rect(hwnd);
        (x, y, w, h, maximized)
    }
}

#[cfg(target_os = "windows")]
fn restore_window_geometry_win32(
    hwnd: windows_sys::Win32::Foundation::HWND,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
    always_on_top: bool,
) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowPlacement, IsIconic, IsZoomed, SetWindowPlacement, SetWindowPos,
        ShowWindow, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOWMAXIMIZED, WINDOWPLACEMENT,
    };
    let (cx, cy, cw, ch) = clamp_to_virtual_screen(x, y, width, height);
    unsafe {
        if !maximized {
            if IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let (sx, sy, sw, sh) = expand_visible_rect_for_setwindowpos(hwnd, cx, cy, cw, ch);
            let insert_after = if always_on_top { HWND_TOPMOST } else { HWND_TOP };
            SetWindowPos(hwnd, insert_after, sx, sy, sw, sh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if !always_on_top {
                SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                SetWindowPos(hwnd, HWND_TOP, sx, sy, sw, sh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            if IsIconic(hwnd) == 0 {
                let (ax, ay, aw, ah, _) = capture_window_geometry(hwnd);
                if (ax - cx).abs() > 2
                    || (ay - cy).abs() > 2
                    || (aw as i32 - cw).abs() > 2
                    || (ah as i32 - ch).abs() > 2
                {
                    let (sx2, sy2, sw2, sh2) = expand_visible_rect_for_setwindowpos(hwnd, cx, cy, cw, ch);
                    SetWindowPos(hwnd, insert_after, sx2, sy2, sw2, sh2, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
            }
        } else {
            let target_rc = RECT {
                left: cx,
                top: cy,
                right: cx + cw,
                bottom: cy + ch,
            };
            let hmon = MonitorFromRect(&target_rc, MONITOR_DEFAULTTONEAREST);
            let (mut dx, mut dy) = (0i32, 0i32);
            if !hmon.is_null() {
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(hmon, &mut mi) != 0 {
                    dx = mi.rcWork.left - mi.rcMonitor.left;
                    dy = mi.rcWork.top - mi.rcMonitor.top;
                }
            }
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            let _ = GetWindowPlacement(hwnd, &mut wp);
            wp.flags = 0;
            wp.showCmd = SW_SHOWMAXIMIZED as u32;
            wp.rcNormalPosition = RECT {
                left: cx - dx,
                top: cy - dy,
                right: cx + cw - dx,
                bottom: cy + ch - dy,
            };
            SetWindowPlacement(hwnd, &wp);
            let insert_after = if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(hwnd, insert_after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

#[cfg(target_os = "windows")]
fn promote_window_group_win32(items: &[(windows_sys::Win32::Foundation::HWND, i32, i32, u32, u32, bool, bool, String)]) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, GetForegroundWindow, GetWindowPlacement,
        GetWindowThreadProcessId, IsIconic, IsZoomed, SetForegroundWindow,
        SetWindowPlacement, SetWindowPos, ShowWindow, ASFW_ANY, HWND_NOTOPMOST, HWND_TOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOWMAXIMIZED,
        WINDOWPLACEMENT,
    };
    if items.is_empty() {
        return;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let cur_tid = GetCurrentThreadId();
        let fg_hwnd = GetForegroundWindow();
        let mut fg_pid: u32 = 0;
        let fg_tid = if !fg_hwnd.is_null() {
            GetWindowThreadProcessId(fg_hwnd, &mut fg_pid)
        } else {
            0
        };
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;

        // Pass 1: unminimize & apply exact saved visible bounds (DWM-frame compensated) strictly on top of external apps
        for &(hwnd, x, y, width, height, maximized, _aot, _) in items.iter().rev() {
            let (cx, cy, cw, ch) = clamp_to_virtual_screen(x, y, width, height);
            if !maximized {
                if IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let (sx, sy, sw, sh) = expand_visible_rect_for_setwindowpos(hwnd, cx, cy, cw, ch);
                SetWindowPos(hwnd, HWND_TOPMOST, sx, sy, sw, sh, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                if IsIconic(hwnd) == 0 {
                    let (ax, ay, aw, ah, _) = capture_window_geometry(hwnd);
                    if (ax - cx).abs() > 2
                        || (ay - cy).abs() > 2
                        || (aw as i32 - cw).abs() > 2
                        || (ah as i32 - ch).abs() > 2
                    {
                        let (sx2, sy2, sw2, sh2) = expand_visible_rect_for_setwindowpos(hwnd, cx, cy, cw, ch);
                        SetWindowPos(hwnd, HWND_TOPMOST, sx2, sy2, sw2, sh2, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    }
                }
            } else {
                let target_rc = RECT { left: cx, top: cy, right: cx + cw, bottom: cy + ch };
                let hmon = MonitorFromRect(&target_rc, MONITOR_DEFAULTTONEAREST);
                let (mut dx, mut dy) = (0i32, 0i32);
                if !hmon.is_null() {
                    let mut mi: MONITORINFO = std::mem::zeroed();
                    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                    if GetMonitorInfoW(hmon, &mut mi) != 0 {
                        dx = mi.rcWork.left - mi.rcMonitor.left;
                        dy = mi.rcWork.top - mi.rcMonitor.top;
                    }
                }
                let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
                wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                let _ = GetWindowPlacement(hwnd, &mut wp);
                wp.flags = 0;
                wp.showCmd = SW_SHOWMAXIMIZED as u32;
                wp.rcNormalPosition = RECT {
                    left: cx - dx,
                    top: cy - dy,
                    right: cx + cw - dx,
                    bottom: cy + ch - dy,
                };
                SetWindowPlacement(hwnd, &wp);
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }

        // Pass 2: drop temporary topmost for non-pinned members while preserving group stacking above external apps
        for &(hwnd, x, y, width, height, maximized, always_on_top, ref label) in items.iter().rev() {
            if !always_on_top {
                SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let (ax, ay, aw, ah, amax) = capture_window_geometry(hwnd);
            let (cx, cy, cw, ch) = clamp_to_virtual_screen(x, y, width, height);
            diag::log_trace(
                "window_groups",
                "geometry_audit",
                "Promoted group member window",
                serde_json::json!({
                    "phase": "group_promote",
                    "label": label,
                    "target": [cx, cy, cw, ch, maximized],
                    "actual": [ax, ay, aw, ah, amax],
                    "dx": ax - cx,
                    "dy": ay - cy,
                    "dw": aw as i64 - cw as i64,
                    "dh": ah as i64 - ch as i64,
                }),
            );
        }

        // Pass 3: bring & focus member[0] only once so all group windows stay promoted
        let top_h = items[0].0;
        let _ = BringWindowToTop(top_h);
        let _ = SetForegroundWindow(top_h);

        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, 0);
        }
    }
}

#[cfg(target_os = "windows")]
fn win32_is_real_visible_window(hwnd: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, IsWindowVisible, GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW,
    };
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_NOACTIVATE) != 0 {
            return false;
        }
        if (ex & WS_EX_TOOLWINDOW) != 0 && (ex & WS_EX_APPWINDOW) == 0 {
            return false;
        }
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return false;
        }
        let (cls, title) = win32_class_and_title(hwnd);
        if title.trim().is_empty() {
            return false;
        }
        if matches!(
            cls.as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW" | "Windows.UI.Core.CoreWindow"
        ) {
            return false;
        }
        let (_x, _y, w, h, _max) = capture_window_geometry(hwnd);
        w >= 80 && h >= 50
    }
}

#[cfg(target_os = "windows")]
fn decode_file_url_to_win_path(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let rest = if let Some(r) = trimmed.strip_prefix("file:///").or_else(|| trimmed.strip_prefix("FILE:///")) {
        r
    } else if let Some(r) = trimmed.strip_prefix("file://").or_else(|| trimmed.strip_prefix("FILE://")) {
        // UNC path like file://server/share/dir
        let decoded = percent_decode_utf8(r);
        let unc = format!(r"\\{}", decoded.replace('/', "\\"));
        return Some(unc.trim_end_matches('\\').to_string());
    } else {
        return None;
    };
    let decoded = percent_decode_utf8(rest);
    let mut path = decoded.replace('/', "\\");
    // Preserve trailing backslash for drive roots like C:\
    if path.len() > 3 {
        while path.ends_with('\\') && path.len() > 3 {
            path.pop();
        }
    } else if path.len() == 2 && path.as_bytes()[1] == b':' {
        path.push('\\');
    }
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

#[cfg(target_os = "windows")]
fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(target_os = "windows")]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn normalize_win_path_key(p: &str) -> String {
    let mut s = p.trim().to_string();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    s = s.replace('/', "\\");
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

#[cfg(target_os = "windows")]
fn query_explorer_windows_paths() -> HashMap<isize, String> {
    use windows::core::{Interface, VARIANT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{IShellWindows, IWebBrowserApp, ShellWindows};

    let mut map = HashMap::new();
    unsafe {
        let com_hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = com_hr.is_ok();
        let res = (|| -> windows::core::Result<()> {
            let sw: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            let count = sw.Count()?;
            for i in 0..count {
                let idx_var = VARIANT::from(i);
                let Ok(disp) = sw.Item(&idx_var) else { continue };
                let Ok(wb) = disp.cast::<IWebBrowserApp>() else { continue };
                let Ok(hwnd_ptr) = wb.HWND() else { continue };
                let hwnd_val = hwnd_ptr.0 as isize;
                if hwnd_val == 0 {
                    continue;
                }
                let Ok(loc) = wb.LocationURL() else { continue };
                if let Some(path) = decode_file_url_to_win_path(&loc.to_string()) {
                    map.insert(hwnd_val, path);
                }
            }
            Ok(())
        })();
        if let Err(e) = res {
            diag::log_err("window_groups.shell_windows", &e);
        }
        if should_uninit {
            CoUninitialize();
        }
    }
    map
}

pub fn enumerate_desktop_windows(app: &AppHandle) -> Vec<DesktopWindowInfoDto> {
    let mut out = Vec::new();
    let meta_store = POPOUT_META.get_or_init(|| Mutex::new(HashMap::new()));
    let meta_snap = meta_store.lock().map(|m| m.clone()).unwrap_or_default();

    for (label, win) in app.webview_windows() {
        if label == "window_dock" || label == "toast_overlay" || label.starts_with("popout_window-group-editor_") {
            continue;
        }
        let visible = win.is_visible().unwrap_or(false);
        let minimized = win.is_minimized().unwrap_or(false);
        if !visible && !minimized {
            continue;
        }
        let (target_kind, target_id) = if label == "main" {
            (Some("main".to_string()), Some("main".to_string()))
        } else if let Some((tk, tid)) = meta_snap.get(&label) {
            (Some(tk.clone()), Some(tid.clone()))
        } else {
            (Some("main".to_string()), Some(label.clone()))
        };

        #[cfg(target_os = "windows")]
        {
            use windows_sys::Win32::Foundation::HWND;
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetWindowLongW, IsIconic, GWL_EXSTYLE, WS_EX_TOPMOST,
            };
            if let Ok(raw) = win.hwnd() {
                let hwnd = raw.0 as HWND;
                let (x, y, width, height, maximized) = capture_window_geometry(hwnd);
                let (exe_name, exe_path) = win32_exe_info(hwnd);
                let (class_name, win32_title) = win32_class_and_title(hwnd);
                let title = win.title().ok().filter(|t| !t.is_empty()).unwrap_or(win32_title);
                let is_min = minimized || unsafe { IsIconic(hwnd) != 0 };
                let topmost = unsafe { (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST) != 0 };
                out.push(DesktopWindowInfoDto {
                    kind: "ticklite".into(),
                    label: Some(label),
                    target_kind,
                    target_id,
                    hwnd: hwnd as isize,
                    exe_name,
                    exe_path,
                    class_name,
                    explorer_path: None,
                    title,
                    x,
                    y,
                    width,
                    height,
                    maximized,
                    is_minimized: is_min,
                    always_on_top: topmost,
                });
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = win;
        }
    }

    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowLongW, GetWindowThreadProcessId, IsIconic, GWL_EXSTYLE, WS_EX_TOPMOST,
        };

        let explorer_paths = query_explorer_windows_paths();

        struct EnumCtx {
            own_pid: u32,
            explorer_paths: HashMap<isize, String>,
            items: Vec<DesktopWindowInfoDto>,
        }
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
            let ctx = &mut *(lparam as *mut EnumCtx);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == ctx.own_pid {
                return 1;
            }
            if !win32_is_real_visible_window(hwnd) {
                return 1;
            }
            let (class_name, title) = win32_class_and_title(hwnd);
            let (exe_name, exe_path) = win32_exe_info(hwnd);
            let (x, y, width, height, maximized) = capture_window_geometry(hwnd);
            let is_min = IsIconic(hwnd) != 0;
            let topmost = (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST) != 0;
            let explorer_path = if exe_name.eq_ignore_ascii_case("explorer.exe") && class_name == "CabinetWClass" {
                ctx.explorer_paths.get(&(hwnd as isize)).cloned()
            } else {
                None
            };
            ctx.items.push(DesktopWindowInfoDto {
                kind: "external".into(),
                label: None,
                target_kind: None,
                target_id: None,
                hwnd: hwnd as isize,
                exe_name,
                exe_path,
                class_name,
                explorer_path,
                title,
                x,
                y,
                width,
                height,
                maximized,
                is_minimized: is_min,
                always_on_top: topmost,
            });
            1
        }

        let mut ctx = EnumCtx {
            own_pid: std::process::id(),
            explorer_paths,
            items: Vec::new(),
        };
        unsafe {
            EnumWindows(Some(enum_proc), &mut ctx as *mut EnumCtx as LPARAM);
        }
        out.extend(ctx.items);
    }

    out
}

fn desktop_win_to_member(w: &DesktopWindowInfoDto) -> WindowGroupMemberDto {
    WindowGroupMemberDto {
        kind: w.kind.clone(),
        target_kind: w.target_kind.clone(),
        target_id: w.target_id.clone(),
        title: w.title.clone(),
        hwnd: Some(w.hwnd),
        exe_name: if w.exe_name.is_empty() { None } else { Some(w.exe_name.clone()) },
        exe_path: if w.exe_path.is_empty() { None } else { Some(w.exe_path.clone()) },
        class_name: if w.class_name.is_empty() { None } else { Some(w.class_name.clone()) },
        explorer_path: w.explorer_path.clone().filter(|s| !s.trim().is_empty()),
        x: w.x,
        y: w.y,
        width: w.width,
        height: w.height,
        maximized: w.maximized,
        always_on_top: w.always_on_top,
    }
}

#[cfg(target_os = "windows")]
fn resolve_ticklite_window_for_member(app: &AppHandle, m: &WindowGroupMemberDto) -> Option<WebviewWindow> {
    let tk = m.target_kind.as_deref().unwrap_or("main");
    let tid = m.target_id.as_deref().unwrap_or("main");
    if tk == "main" {
        return app.get_webview_window("main");
    }
    let expected_label = popout_label_for(tk, tid);
    if let Some(w) = app.get_webview_window(&expected_label) {
        return Some(w);
    }
    // Fallback: locate a popout window that navigated to this target_kind/target_id
    let meta_snap = POPOUT_META
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map(|map| map.clone())
        .unwrap_or_default();
    for (lbl, (mk, mid)) in meta_snap {
        if mk == tk && mid == tid {
            if let Some(w) = app.get_webview_window(&lbl) {
                return Some(w);
            }
        }
    }
    app.get_webview_window(tid)
}

#[cfg(target_os = "windows")]
fn resolve_member_hwnd(
    app: &AppHandle,
    m: &WindowGroupMemberDto,
    ext_wins: &[DesktopWindowInfoDto],
    claimed: &std::collections::HashSet<isize>,
) -> Option<isize> {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
    if m.kind == "ticklite" {
        let win = resolve_ticklite_window_for_member(app, m)?;
        let vis = win.is_visible().unwrap_or(false);
        let min = win.is_minimized().unwrap_or(false);
        if !vis && !min {
            return None;
        }
        let h = win.hwnd().ok().map(|h| h.0 as isize)?;
        return if claimed.contains(&h) { None } else { Some(h) };
    }
    let want_exe = m.exe_name.as_deref().unwrap_or("");
    let want_exp_key = m
        .explorer_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(normalize_win_path_key);
    let is_explorer_with_path = want_exe.eq_ignore_ascii_case("explorer.exe") && want_exp_key.is_some();

    if is_explorer_with_path {
        let key = want_exp_key.as_deref().unwrap();
        // Match ONLY an unclaimed Explorer window showing the exact same folder path.
        return ext_wins
            .iter()
            .find(|w| {
                w.kind == "external"
                    && w.exe_name.eq_ignore_ascii_case("explorer.exe")
                    && w.class_name == "CabinetWClass"
                    && !claimed.contains(&w.hwnd)
                    && w.explorer_path
                        .as_deref()
                        .map(normalize_win_path_key)
                        .as_deref()
                        == Some(key)
            })
            .map(|w| w.hwnd);
    }

    if let Some(h) = m.hwnd {
        if h != 0 && !claimed.contains(&h) && unsafe { IsWindow(h as HWND) != 0 } {
            let (exe_n, _) = win32_exe_info(h as HWND);
            if want_exe.is_empty() || exe_n.eq_ignore_ascii_case(want_exe) {
                return Some(h);
            }
        }
    }
    // Fallback match by exe_name + class_name / title snippet among currently open unclaimed external windows
    if let Some(want_exe) = m.exe_name.as_deref().filter(|s| !s.is_empty()) {
        if let Some(found) = ext_wins.iter().find(|w| {
            w.kind == "external"
                && !claimed.contains(&w.hwnd)
                && w.exe_name.eq_ignore_ascii_case(want_exe)
                && (m.title.is_empty()
                    || w.title == m.title
                    || w.title.contains(&m.title)
                    || m.title.contains(&w.title))
        }) {
            return Some(found.hwnd);
        }
        if !want_exe.eq_ignore_ascii_case("explorer.exe") {
            if let Some(found) = ext_wins.iter().find(|w| {
                w.kind == "external"
                    && !claimed.contains(&w.hwnd)
                    && w.exe_name.eq_ignore_ascii_case(want_exe)
                    && m.class_name.as_deref().map(|c| c == w.class_name).unwrap_or(true)
            }) {
                return Some(found.hwnd);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn is_group_fully_on_top(app: &AppHandle, live_hwnds: &[isize], ignore_main: bool) -> bool {
    use std::collections::HashSet;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetTopWindow, GetWindow, GetWindowRect, IsIconic, GW_HWNDNEXT,
    };

    if live_hwnds.is_empty() {
        return false;
    }
    let dock_hwnd: isize = app
        .get_webview_window("window_dock")
        .and_then(|w| w.hwnd().ok().map(|h| h.0 as isize))
        .unwrap_or(0);
    let toast_hwnd: isize = app
        .get_webview_window("toast_overlay")
        .and_then(|w| w.hwnd().ok().map(|h| h.0 as isize))
        .unwrap_or(0);
    let main_hwnd: isize = if ignore_main {
        app.get_webview_window("main")
            .and_then(|w| w.hwnd().ok().map(|h| h.0 as isize))
            .unwrap_or(0)
    } else {
        0
    };

    let mut group_set: HashSet<isize> = HashSet::new();
    let mut group_rects: Vec<RECT> = Vec::new();
    unsafe {
        for &h in live_hwnds {
            if IsIconic(h as HWND) != 0 {
                return false;
            }
            group_set.insert(h);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetWindowRect(h as HWND, &mut rc) != 0 {
                group_rects.push(rc);
            }
        }
        let mut seen = 0usize;
        let mut cur = GetTopWindow(std::ptr::null_mut());
        while !cur.is_null() {
            let cur_id = cur as isize;
            if cur_id != dock_hwnd && cur_id != toast_hwnd && (main_hwnd == 0 || cur_id != main_hwnd) {
                if group_set.contains(&cur_id) {
                    seen += 1;
                    if seen >= live_hwnds.len() {
                        return true;
                    }
                } else if IsIconic(cur) == 0 && win32_is_real_visible_window(cur) {
                    let (_, title) = win32_class_and_title(cur);
                    if !title.contains("-siw") && !title.trim().is_empty() {
                        let mut orc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                        if GetWindowRect(cur, &mut orc) != 0 {
                            let overlaps = group_rects.iter().any(|gr| {
                                orc.left < gr.right
                                    && orc.right > gr.left
                                    && orc.top < gr.bottom
                                    && orc.bottom > gr.top
                            });
                            if overlaps {
                                return false;
                            }
                        }
                    }
                }
            }
            cur = GetWindow(cur, GW_HWNDNEXT);
        }
    }
    true
}

/// Pure clamping math keeping a rectangle of size `(w, h)` strictly inside `[left, right) x [top, bottom)`.
pub fn clamp_xy_to_rect(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> (i32, i32) {
    let max_x = right.saturating_sub(w as i32).max(left);
    let max_y = bottom.saturating_sub(h as i32).max(top);
    (x.clamp(left, max_x), y.clamp(top, max_y))
}

/// Clamps `(x, y)` of a window with physical size `(w, h)` strictly inside the nearest monitor's `rcWork`
/// (excluding taskbar), multi-monitor safe.
#[cfg(target_os = "windows")]
pub fn clamp_rect_to_work_area(x: i32, y: i32, w: u32, h: u32) -> (i32, i32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let req = RECT {
        left: x,
        top: y,
        right: x.saturating_add(w as i32),
        bottom: y.saturating_add(h as i32),
    };
    unsafe {
        let hmon = MonitorFromRect(&req, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_null() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT { left: 0, top: 0, right: 0, bottom: 0 },
                rcWork: RECT { left: 0, top: 0, right: 0, bottom: 0 },
                dwFlags: 0,
            };
            if GetMonitorInfoW(hmon, &mut mi) != 0 && mi.rcWork.right > mi.rcWork.left && mi.rcWork.bottom > mi.rcWork.top {
                return clamp_xy_to_rect(
                    x,
                    y,
                    w,
                    h,
                    mi.rcWork.left,
                    mi.rcWork.top,
                    mi.rcWork.right,
                    mi.rcWork.bottom,
                );
            }
        }
    }
    let (cx, cy, _, _) = clamp_to_virtual_screen(x, y, w, h);
    (cx, cy)
}

#[cfg(not(target_os = "windows"))]
pub fn clamp_rect_to_work_area(x: i32, y: i32, _w: u32, _h: u32) -> (i32, i32) {
    (x, y)
}

#[cfg(target_os = "windows")]
fn clamp_to_virtual_screen(x: i32, y: i32, w: u32, h: u32) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(800);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(600);
        let cw = (w as i32).clamp(240, vw);
        let ch = (h as i32).clamp(90, vh);
        let cx = x.clamp(vx, vx + vw - 120);
        let cy = y.clamp(vy, vy + vh - 80);
        (cx, cy, cw, ch)
    }
}

#[cfg(test)]
mod dock_clamp_tests {
    use super::clamp_xy_to_rect;

    #[test]
    fn clamp_xy_to_rect_enforces_all_four_edges() {
        // Primary 1920x1080 with 40px taskbar -> work (0,0,1920,1040)
        assert_eq!(clamp_xy_to_rect(-50, -20, 280, 36, 0, 0, 1920, 1040), (0, 0));
        assert_eq!(clamp_xy_to_rect(1800, 1020, 280, 36, 0, 0, 1920, 1040), (1640, 1004));
        assert_eq!(clamp_xy_to_rect(500, 200, 280, 36, 0, 0, 1920, 1040), (500, 200));
    }

    #[test]
    fn clamp_xy_to_rect_supports_secondary_monitor_negative_origin() {
        // Secondary monitor to the left: (-1920, 0, 0, 1040)
        assert_eq!(clamp_xy_to_rect(-2000, 1100, 280, 36, -1920, 0, 0, 1040), (-1920, 1004));
        assert_eq!(clamp_xy_to_rect(-100, 50, 280, 36, -1920, 0, 0, 1040), (-280, 50));
    }

    #[test]
    fn clamp_xy_to_rect_handles_oversized_window() {
        assert_eq!(clamp_xy_to_rect(100, 100, 2000, 1200, 0, 0, 1920, 1040), (0, 0));
    }
}

static LAST_ACTIVE_GROUP_ID: std::sync::OnceLock<std::sync::Mutex<Option<String>>> =
    std::sync::OnceLock::new();

fn get_last_active_group_id() -> Option<String> {
    LAST_ACTIVE_GROUP_ID
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .ok()
        .and_then(|g| g.clone())
}

fn set_last_active_group_id(id: Option<String>) {
    if let Ok(mut g) = LAST_ACTIVE_GROUP_ID
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
    {
        *g = id;
    }
}

pub fn clear_last_active_group_id(match_id: Option<&str>) {
    if let Ok(mut g) = LAST_ACTIVE_GROUP_ID
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
    {
        match match_id {
            None => *g = None,
            Some(target) => {
                if g.as_deref() == Some(target) {
                    *g = None;
                }
            }
        }
    }
}

pub fn compute_window_groups_status(app: &AppHandle, groups: &[WindowGroupDto]) -> Vec<WindowGroupStatusDto> {
    let ext_wins = enumerate_desktop_windows(app);
    #[cfg(target_os = "windows")]
    let last_active_id = get_last_active_group_id();

    #[cfg(target_os = "windows")]
    let mut raw: Vec<(WindowGroupStatusDto, bool)> = groups
        .iter()
        .map(|g| {
            let total = g.windows.len();
            if total == 0 {
                return (
                    WindowGroupStatusDto {
                        id: g.id.clone(),
                        state: "empty".into(),
                        open_count: 0,
                        total_count: 0,
                    },
                    false,
                );
            }
            use windows_sys::Win32::Foundation::HWND;
            use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;

            let mut live = Vec::new();
            let mut claimed = std::collections::HashSet::new();
            for m in &g.windows {
                if let Some(h) = resolve_member_hwnd(app, m, &ext_wins, &claimed) {
                    claimed.insert(h);
                    live.push(h);
                }
            }
            let group_includes_main = g.windows.iter().any(|m| {
                m.kind == "ticklite" && m.target_kind.as_deref().unwrap_or("main") == "main"
            });
            let total_members = g.windows.len();
            let all_members_open = live.len() == total_members;
            let any_minimized = live.iter().any(|&h| unsafe { IsIconic(h as HWND) != 0 });
            let is_top_candidate = all_members_open
                && !any_minimized
                && is_group_fully_on_top(app, &live, !group_includes_main);

            let state = if live.is_empty() {
                "closed"
            } else if is_top_candidate {
                "active"
            } else {
                // BL-135: A closed group should not look "open/minimized" just because one incidental
                // background browser/Explorer/main window happens to match. Require either:
                // - at least 2 live members, OR
                // - a dedicated TickLite popout window live, OR
                // - all members live (single-window group).
                let has_dedicated_popout = g.windows.iter().any(|m| {
                    m.kind == "ticklite"
                        && m.target_kind.as_deref().unwrap_or("main") != "main"
                        && resolve_ticklite_window_for_member(app, m)
                            .map(|w| w.is_visible().unwrap_or(false) || w.is_minimized().unwrap_or(false))
                            .unwrap_or(false)
                });
                if live.len() >= 2 || has_dedicated_popout || all_members_open {
                    "hidden"
                } else {
                    "closed"
                }
            };
            (
                WindowGroupStatusDto {
                    id: g.id.clone(),
                    state: state.into(),
                    open_count: live.len(),
                    total_count: total,
                },
                is_top_candidate,
            )
        })
        .collect();

    #[cfg(target_os = "windows")]
    {
        let active_count = raw.iter().filter(|(_, c)| *c).count();
        if active_count > 1 {
            // Multiple overlapping groups (e.g. sharing `main` or same visible windows):
            // keep only the last explicitly activated group as `"active"`, others as `"hidden"`.
            let keep_id = last_active_id
                .as_deref()
                .filter(|lid| raw.iter().any(|(d, c)| *c && d.id == *lid))
                .map(|s| s.to_string())
                .or_else(|| raw.iter().find(|(_, c)| *c).map(|(d, _)| d.id.clone()));
            for (dto, is_cand) in &mut raw {
                if *is_cand && keep_id.as_deref() != Some(dto.id.as_str()) {
                    dto.state = "hidden".into();
                }
            }
        }
        return raw.into_iter().map(|(d, _)| d).collect();
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = &ext_wins;
        groups
            .iter()
            .map(|g| {
                let total = g.windows.len();
                WindowGroupStatusDto {
                    id: g.id.clone(),
                    state: if total == 0 { "empty" } else { "closed" }.into(),
                    open_count: 0,
                    total_count: total,
                }
            })
            .collect()
    }
}

pub fn capture_window_group_from_desktop(
    app: &AppHandle,
    name: String,
    include_external: bool,
    include_hwnds: Option<Vec<isize>>,
    hotkey: Option<String>,
    existing: Option<WindowGroupDto>,
) -> WindowGroupDto {
    let all = enumerate_desktop_windows(app);
    let mut members: Vec<WindowGroupMemberDto> = Vec::new();
    for w in &all {
        let take = if let Some(ref allow) = include_hwnds {
            allow.contains(&w.hwnd)
        } else if include_external {
            true
        } else {
            w.kind == "ticklite"
        };
        if take {
            members.push(desktop_win_to_member(w));
        }
    }
    let mut dto = existing.unwrap_or_default();
    if !name.trim().is_empty() {
        dto.name = name.trim().to_string();
    } else if dto.name.trim().is_empty() {
        dto.name = "Группа окон".into();
    }
    if let Some(hk) = hotkey {
        dto.hotkey = hk.trim().to_string();
    }
    dto.windows = members;
    dto
}

pub fn refresh_group_layout_from_desktop(app: &AppHandle, mut grp: WindowGroupDto) -> WindowGroupDto {
    let all = enumerate_desktop_windows(app);
    let mut claimed = std::collections::HashSet::new();
    for m in &mut grp.windows {
        if m.kind == "ticklite" {
            let label = match (m.target_kind.as_deref(), m.target_id.as_deref()) {
                (Some("main"), _) | (None, None) | (Some(_), None) => "main".to_string(),
                (Some(tk), Some(tid)) => popout_label_for(tk, tid),
                (None, Some(tid)) => tid.to_string(),
            };
            if let Some(live) = all.iter().find(|w| w.kind == "ticklite" && w.label.as_deref() == Some(label.as_str()) && !claimed.contains(&w.hwnd)) {
                claimed.insert(live.hwnd);
                if !live.is_minimized {
                    *m = desktop_win_to_member(live);
                }
            }
        } else {
            #[cfg(target_os = "windows")]
            if let Some(h) = resolve_member_hwnd(app, m, &all, &claimed) {
                claimed.insert(h);
                if let Some(live) = all.iter().find(|w| w.hwnd == h) {
                    if !live.is_minimized {
                        let prev_exp = m.explorer_path.clone();
                        let mut next = desktop_win_to_member(live);
                        if next.explorer_path.is_none() {
                            next.explorer_path = prev_exp;
                        }
                        *m = next;
                    }
                }
            }
        }
    }
    grp
}

static SUSPENDED_POPOUTS: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
static SUSPENDED_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(target_os = "windows")]
fn try_suspend_webview(win: &WebviewWindow) {
    let label = win.label().to_string();
    if label == "main" || label == "window_dock" || label == "toast_overlay" {
        return;
    }
    // Insert synchronously BEFORE dispatching onto the UI thread so a fast resume cancels this suspend.
    let inserted = SUSPENDED_POPOUTS
        .get_or_init(|| Mutex::new(std::collections::HashSet::new()))
        .lock()
        .map(|mut s| s.insert(label.clone()))
        .unwrap_or(false);
    if inserted {
        SUSPENDED_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    let win_chk = win.clone();
    if let Err(e) = win.with_webview(move |wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
        use webview2_com::TrySuspendCompletedHandler;
        use windows_core::Interface;
        let still_suspended = SUSPENDED_POPOUTS
            .get()
            .and_then(|m| m.lock().ok())
            .map(|s| s.contains(&label))
            .unwrap_or(false);
        if !still_suspended || !win_chk.is_minimized().unwrap_or(false) {
            if let Some(set) = SUSPENDED_POPOUTS.get() {
                if let Ok(mut s) = set.lock() {
                    if s.remove(&label) {
                        SUSPENDED_COUNT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
            return;
        }
        let controller = wv.controller();
        if let Err(err) = controller.SetIsVisible(false) {
            diag::log_err("desktop.try_suspend_webview.SetIsVisible", &err);
        }
        match controller.CoreWebView2().and_then(|core| core.cast::<ICoreWebView2_3>()) {
            Ok(core3) => {
                let handler = TrySuspendCompletedHandler::create(Box::new(|res, _suspended| {
                    if let Err(err) = res {
                        diag::log_err("desktop.try_suspend_webview.completed", &err);
                    }
                    Ok(())
                }));
                if let Err(err) = core3.TrySuspend(&handler) {
                    diag::log_err("desktop.try_suspend_webview.TrySuspend", &err);
                }
            }
            Err(err) => {
                diag::log_err("desktop.try_suspend_webview.cast", &err);
            }
        }
    }) {
        diag::log_err("desktop.try_suspend_webview.with_webview", &e);
        if let Some(set) = SUSPENDED_POPOUTS.get() {
            if let Ok(mut s) = set.lock() {
                if s.remove(win.label()) {
                    SUSPENDED_COUNT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn resume_webview(win: &WebviewWindow) {
    if SUSPENDED_COUNT.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        return;
    }
    let label = win.label().to_string();
    let was_suspended = SUSPENDED_POPOUTS
        .get()
        .and_then(|m| m.lock().ok())
        .map(|mut s| {
            let removed = s.remove(&label);
            if removed {
                SUSPENDED_COUNT.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            }
            removed
        })
        .unwrap_or(false);
    if !was_suspended {
        return;
    }
    if let Err(e) = win.with_webview(|wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
        use windows_core::Interface;
        let controller = wv.controller();
        if let Err(err) = controller.SetIsVisible(true) {
            diag::log_err("desktop.resume_webview.SetIsVisible", &err);
        }
        if let Ok(core) = controller.CoreWebView2() {
            if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                if let Err(err) = core3.Resume() {
                    diag::log_err("desktop.resume_webview.Resume", &err);
                }
            }
        }
    }) {
        diag::log_err("desktop.resume_webview.with_webview", &e);
    }
}

#[cfg(not(target_os = "windows"))]
fn try_suspend_webview(_win: &WebviewWindow) {}

#[cfg(not(target_os = "windows"))]
fn resume_webview(_win: &WebviewWindow) {}

pub fn toggle_window_group_by_id(
    app: &AppHandle,
    state: &SharedState,
    id: &str,
    caller_label: Option<&str>,
    force_action: Option<&str>,
) -> Result<WindowGroupStatusDto, String> {
    let mut grp = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_window_group(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("Группа окон не найдена: {id}"))?
    };

    if grp.windows.is_empty() {
        return Ok(WindowGroupStatusDto {
            id: grp.id,
            state: "empty".into(),
            open_count: 0,
            total_count: 0,
        });
    }

    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindow, SW_MINIMIZE};

        let ext_wins = enumerate_desktop_windows(app);
        let group_includes_main = grp.windows.iter().any(|m| {
            m.kind == "ticklite" && m.target_kind.as_deref().unwrap_or("main") == "main"
        });
        let ignore_main = !group_includes_main && caller_label == Some("main");

        let mut existing_pairs: Vec<(usize, isize)> = Vec::new();
        let mut claimed_existing: std::collections::HashSet<isize> = std::collections::HashSet::new();
        let mut missing_ticklite_indices: Vec<usize> = Vec::new();
        let mut missing_explorer_indices: Vec<usize> = Vec::new();
        for (idx, m) in grp.windows.iter().enumerate() {
            if let Some(h) = resolve_member_hwnd(app, m, &ext_wins, &claimed_existing) {
                claimed_existing.insert(h);
                existing_pairs.push((idx, h));
            } else if m.kind == "ticklite" {
                missing_ticklite_indices.push(idx);
            } else if m
                .exe_name
                .as_deref()
                .map(|e| e.eq_ignore_ascii_case("explorer.exe"))
                .unwrap_or(false)
                && m.explorer_path
                    .as_deref()
                    .map(|p| !p.trim().is_empty())
                    .unwrap_or(false)
            {
                missing_explorer_indices.push(idx);
            }
        }
        let existing_hwnds: Vec<isize> = existing_pairs.iter().map(|(_, h)| *h).collect();
        let any_minimized = existing_pairs
            .iter()
            .any(|&(_, h)| unsafe { IsIconic(h as HWND) != 0 });
        let on_top_now = !existing_hwnds.is_empty()
            && !any_minimized
            && is_group_fully_on_top(app, &existing_hwnds, ignore_main);

        let is_close_action = force_action == Some("close");
        let last_active_id = get_last_active_group_id();
        let other_last_active_is_live_top = match last_active_id.as_deref() {
            Some(lid) if lid != grp.id => {
                let maybe_other = state
                    .db
                    .lock()
                    .ok()
                    .and_then(|db| db.get_window_group(lid).ok().flatten());
                if let Some(other) = maybe_other {
                    if !other.windows.is_empty() {
                        let other_includes_main = other.windows.iter().any(|m| {
                            m.kind == "ticklite"
                                && m.target_kind.as_deref().unwrap_or("main") == "main"
                        });
                        let mut o_live = Vec::new();
                        let mut o_claimed = std::collections::HashSet::new();
                        for m in &other.windows {
                            if let Some(h) = resolve_member_hwnd(app, m, &ext_wins, &o_claimed) {
                                o_claimed.insert(h);
                                o_live.push(h);
                            }
                        }
                        let o_all_open = o_live.len() == other.windows.len();
                        let o_any_min = o_live.iter().any(|&h| unsafe { IsIconic(h as HWND) != 0 });
                        o_all_open
                            && !o_any_min
                            && is_group_fully_on_top(app, &o_live, !other_includes_main)
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            _ => false,
        };
        let all_members_open = existing_pairs.len() == grp.windows.len();
        let should_hide = match force_action {
            Some("hide") | Some("close") => true,
            Some("show") => false,
            _ => {
                all_members_open
                    && missing_ticklite_indices.is_empty()
                    && missing_explorer_indices.is_empty()
                    && !any_minimized
                    && on_top_now
                    && !other_last_active_is_live_top
            }
        };

        diag::log_trace(
            "window_groups",
            "toggle_decision",
            "Window group toggle evaluated",
            serde_json::json!({
                "group_id": grp.id,
                "name": grp.name,
                "caller_label": caller_label,
                "force_action": force_action,
                "total": grp.windows.len(),
                "existing_open": existing_pairs.len(),
                "missing_ticklite": missing_ticklite_indices.len(),
                "missing_explorer": missing_explorer_indices.len(),
                "any_minimized": any_minimized,
                "on_top_now": on_top_now,
                "ignore_main": ignore_main,
                "branch": if is_close_action { "close" } else if should_hide { "hide" } else { "show" },
            }),
        );

        if should_hide {
            if get_last_active_group_id().as_deref() == Some(grp.id.as_str()) {
                set_last_active_group_id(None);
            }
            let mut snapshot_updated = false;
            for &(idx, h) in &existing_pairs {
                if unsafe { IsIconic(h as HWND) == 0 } {
                    let (gx, gy, gw, gh, gmax) = capture_window_geometry(h as HWND);
                    let m = &mut grp.windows[idx];
                    diag::log_trace(
                        "window_groups",
                        "geometry_audit",
                        "Captured window visible rect before hide/close",
                        serde_json::json!({
                            "phase": if is_close_action { "close_capture" } else { "hide_capture" },
                            "group_id": grp.id,
                            "title": m.title,
                            "kind": m.kind,
                            "rect": [gx, gy, gw, gh, gmax],
                        }),
                    );
                    m.hwnd = Some(h);
                    m.x = gx;
                    m.y = gy;
                    m.width = gw;
                    m.height = gh;
                    m.maximized = gmax;
                    if let Some(live) = ext_wins.iter().find(|w| w.hwnd == h) {
                        if live.explorer_path.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false) {
                            m.explorer_path = live.explorer_path.clone();
                        }
                    }
                    snapshot_updated = true;
                }
            }
            if snapshot_updated {
                if let Ok(mut db) = state.db.lock() {
                    if let Err(e) = db.save_window_group(grp.clone()) {
                        diag::log_err("window_groups.save_before_hide", &e);
                    }
                }
            }
            for &(idx, h) in &existing_pairs {
                let m = &grp.windows[idx];
                if m.kind == "ticklite" {
                    if let Some(w) = resolve_ticklite_window_for_member(app, m) {
                        if is_close_action {
                            if w.label() == "main" {
                                let _ = w.hide();
                            } else {
                                let lbl = w.label().to_string();
                                try_suspend_webview(&w);
                                let _ = w.destroy().or_else(|_| w.close());
                                cleanup_popout_tracking(&lbl);
                            }
                        } else if let Err(e) = w.minimize() {
                            diag::log_err("window_groups.minimize_ticklite", &e);
                            unsafe {
                                ShowWindow(h as HWND, SW_MINIMIZE);
                            }
                            try_suspend_webview(&w);
                        } else {
                            try_suspend_webview(&w);
                        }
                        continue;
                    }
                }
                unsafe {
                    if IsIconic(h as HWND) == 0 {
                        ShowWindow(h as HWND, SW_MINIMIZE);
                    }
                }
            }
            if is_close_action {
                trim_ticklite_webview2_working_sets();
            }
        } else {
            // BL-184: Resume any suspended WebView2 popouts before bringing them forward
            for &(idx, _h) in &existing_pairs {
                let m = &grp.windows[idx];
                if m.kind == "ticklite" {
                    if let Some(w) = resolve_ticklite_window_for_member(app, m) {
                        resume_webview(&w);
                    }
                }
            }
            let mut live_pairs: Vec<(usize, isize)> = existing_pairs;
            let mut db_hwnds_dirty = false;
            for idx in missing_ticklite_indices {
                let m = &mut grp.windows[idx];
                let tk = m.target_kind.as_deref().unwrap_or("main");
                let tid = m.target_id.as_deref().unwrap_or("main");
                if tk == "main" {
                    show_or_recreate_main(app);
                    if let Some(w) = app.get_webview_window("main") {
                        if let Ok(raw) = w.hwnd() {
                            let h = raw.0 as isize;
                            m.hwnd = Some(h);
                            db_hwnds_dirty = true;
                            live_pairs.push((idx, h));
                        }
                    }
                } else {
                    match open_popout_window_with_bounds(
                        app,
                        tk,
                        tid,
                        &m.title,
                        m.always_on_top,
                        Some(PopoutBounds {
                            x: m.x,
                            y: m.y,
                            width: m.width,
                            height: m.height,
                            maximized: m.maximized,
                        }),
                    ) {
                        Ok(label) => {
                            if let Some(w) = app.get_webview_window(&label) {
                                if let Ok(raw) = w.hwnd() {
                                    let h = raw.0 as isize;
                                    m.hwnd = Some(h);
                                    db_hwnds_dirty = true;
                                    live_pairs.push((idx, h));
                                }
                            }
                        }
                        Err(e) => {
                            diag::log_err("window_groups.open_popout", &e);
                        }
                    }
                }
            }

            // Launch closed Explorer folders by exact saved explorer_path and wait for their windows
            if !missing_explorer_indices.is_empty() {
                let pre_hwnds: std::collections::HashSet<isize> = ext_wins
                    .iter()
                    .filter(|w| w.exe_name.eq_ignore_ascii_case("explorer.exe") && w.class_name == "CabinetWClass")
                    .map(|w| w.hwnd)
                    .collect();
                let mut pending_exp: Vec<(usize, String)> = Vec::new();
                for idx in missing_explorer_indices {
                    let Some(exp_path) = grp.windows[idx].explorer_path.clone() else { continue };
                    if !Path::new(&exp_path).exists() {
                        let msg = format!("Папка Проводника не найдена: {exp_path}");
                        diag::log_err("window_groups.missing_explorer_path", &msg);
                        let _ = app.emit("window_groups:warning", serde_json::json!({
                            "group_id": grp.id,
                            "message": msg,
                            "path": exp_path,
                        }));
                        continue;
                    }
                    if let Err(e) = std::process::Command::new("explorer.exe").arg(&exp_path).spawn() {
                        diag::log_err("window_groups.launch_explorer", &e);
                        continue;
                    }
                    pending_exp.push((idx, exp_path));
                }
                if !pending_exp.is_empty() {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2600);
                    let mut claimed: std::collections::HashSet<isize> = std::collections::HashSet::new();
                    while !pending_exp.is_empty() && std::time::Instant::now() < deadline {
                        std::thread::sleep(std::time::Duration::from_millis(160));
                        let now_wins = enumerate_desktop_windows(app);
                        let mut still_pending = Vec::new();
                        for (idx, exp_path) in pending_exp {
                            let want_key = normalize_win_path_key(&exp_path);
                            let exact = now_wins.iter().find(|w| {
                                w.kind == "external"
                                    && w.exe_name.eq_ignore_ascii_case("explorer.exe")
                                    && w.class_name == "CabinetWClass"
                                    && !claimed.contains(&w.hwnd)
                                    && w.explorer_path
                                        .as_deref()
                                        .map(normalize_win_path_key)
                                        .as_deref()
                                        == Some(want_key.as_str())
                            });
                            let found = exact.or_else(|| {
                                now_wins.iter().find(|w| {
                                    w.kind == "external"
                                        && w.exe_name.eq_ignore_ascii_case("explorer.exe")
                                        && w.class_name == "CabinetWClass"
                                        && !pre_hwnds.contains(&w.hwnd)
                                        && !claimed.contains(&w.hwnd)
                                        && w.explorer_path.is_none()
                                })
                            });
                            if let Some(w) = found {
                                claimed.insert(w.hwnd);
                                grp.windows[idx].hwnd = Some(w.hwnd);
                                db_hwnds_dirty = true;
                                live_pairs.push((idx, w.hwnd));
                            } else {
                                still_pending.push((idx, exp_path));
                            }
                        }
                        pending_exp = still_pending;
                    }
                    for (_idx, exp_path) in pending_exp {
                        let _ = app.emit("window_groups:warning", serde_json::json!({
                            "group_id": grp.id,
                            "message": format!("Не удалось дождаться окна Проводника: {exp_path}"),
                            "path": exp_path,
                        }));
                    }
                }
            }

            if live_pairs.is_empty() {
                let _ = app.emit("window_groups:changed", &grp.id);
                return Ok(WindowGroupStatusDto {
                    id: grp.id,
                    state: "closed".into(),
                    open_count: 0,
                    total_count: grp.windows.len(),
                });
            }

            // Promote ALL group windows atomically above external apps in one pass so 1st click opens every window without geometry shift
            // BL-116: Detect colliding/identical member rects (e.g. 2 windows saved at [1,1,852,709]) and apply non-destructive cascade offset (+32,+32) so no window is buried 100%.
            #[cfg(target_os = "windows")]
            {
                let mut plan = Vec::with_capacity(live_pairs.len());
                let mut used_rects: Vec<(i32, i32, u32, u32)> = Vec::new();
                for &(idx, h) in &live_pairs {
                    let m = &grp.windows[idx];
                    let (min_w, min_h) = if m.kind == "ticklite" {
                        if m.target_kind.as_deref().unwrap_or("main") == "main" {
                            (640u32, 520u32)
                        } else {
                            (360u32, 380u32)
                        }
                    } else {
                        (120u32, 50u32)
                    };
                    let (mut cx, mut cy, cw, ch) = clamp_bounds_to_monitors(app, m.x, m.y, m.width, m.height, min_w, min_h);
                    if !m.maximized {
                        let mut bumps = 0i32;
                        while bumps < 8
                            && used_rects.iter().any(|&(ux, uy, uw, uh)| {
                                (ux - cx).abs() <= 6
                                    && (uy - cy).abs() <= 6
                                    && uw.abs_diff(cw) <= 12
                                    && uh.abs_diff(ch) <= 12
                            })
                        {
                            cx += 36;
                            cy += 36;
                            let (ncx, ncy, _, _) = clamp_bounds_to_monitors(app, cx, cy, cw, ch, min_w, min_h);
                            cx = ncx;
                            cy = ncy;
                            bumps += 1;
                        }
                        if bumps > 0 {
                            diag::log_trace(
                                "window_groups",
                                "collision_cascade",
                                "Auto-cascaded colliding window group member rect",
                                serde_json::json!({
                                    "group_id": grp.id,
                                    "title": m.title,
                                    "bumps": bumps,
                                    "orig": [m.x, m.y, m.width, m.height],
                                    "adjusted": [cx, cy, cw, ch],
                                }),
                            );
                        }
                        used_rects.push((cx, cy, cw, ch));
                    }
                    let lbl = m.target_id.clone().unwrap_or_else(|| m.title.clone());
                    plan.push((h as HWND, cx, cy, cw, ch, m.maximized, m.always_on_top, lbl));
                }
                promote_window_group_win32(&plan);
            }
            #[cfg(not(target_os = "windows"))]
            {
                for &(idx, h) in live_pairs.iter().rev() {
                    let m = &grp.windows[idx];
                    if m.kind == "ticklite" {
                        if let Some(w) = resolve_ticklite_window_for_member(app, m) {
                            let (min_w, min_h) = if m.target_kind.as_deref().unwrap_or("main") == "main" {
                                (640, 520)
                            } else {
                                (360, 380)
                            };
                            apply_tauri_window_bounds(
                                app,
                                &w,
                                PopoutBounds {
                                    x: m.x,
                                    y: m.y,
                                    width: m.width,
                                    height: m.height,
                                    maximized: m.maximized,
                                },
                                min_w,
                                min_h,
                                m.always_on_top,
                            );
                        }
                    }
                    let _ = h;
                }
            }
            if db_hwnds_dirty {
                if let Ok(mut db) = state.db.lock() {
                    let _ = db.save_window_group(grp.clone());
                }
            }
            if let Some(dock) = app.get_webview_window("window_dock") {
                apply_dock_noactivate_style(&dock, false);
            }
            set_last_active_group_id(Some(grp.id.clone()));
        }
    }

    let _ = app.emit("window_groups:changed", &grp.id);
    let statuses = compute_window_groups_status(app, &[grp]);
    let final_st = statuses.into_iter().next().unwrap_or(WindowGroupStatusDto {
        id: id.into(),
        state: "closed".into(),
        open_count: 0,
        total_count: 0,
    });
    diag::log_trace(
        "window_groups",
        "toggle_done",
        "Window group toggle finished",
        serde_json::json!({
            "group_id": final_st.id,
            "state": final_st.state,
            "open_count": final_st.open_count,
            "total_count": final_st.total_count,
        }),
    );
    Ok(final_st)
}

pub fn pick_window_for_group_blocking(
    app: &AppHandle,
    state: &SharedState,
    group_id: &str,
) -> Result<Option<WindowGroupMemberDto>, String> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::Foundation::{HWND, POINT};
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetAncestor, GetCursorPos, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
        };

        let dock_hwnd: isize = app
            .get_webview_window("window_dock")
            .and_then(|w| w.hwnd().ok().map(|h| h.0 as isize))
            .unwrap_or(0);
        let toast_hwnd: isize = app
            .get_webview_window("toast_overlay")
            .and_then(|w| w.hwnd().ok().map(|h| h.0 as isize))
            .unwrap_or(0);

        // Notify dock & popouts that picker mode started
        let _ = app.emit(
            "window_picker:state",
            serde_json::json!({
                "active": true,
                "status": "picking",
                "group_id": group_id,
            }),
        );

        // Wait until triggering click is released (up to 1.5s)
        let release_deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
        while std::time::Instant::now() < release_deadline {
            let down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16) & 0x8000 != 0 };
            if !down {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let pick_deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let mut prev_down = false;
        let mut picked_hwnd: Option<HWND> = None;

        while std::time::Instant::now() < pick_deadline {
            let esc_down = unsafe { (GetAsyncKeyState(VK_ESCAPE as i32) as u16) & 0x8000 != 0 };
            if esc_down {
                let _ = app.emit(
                    "window_picker:state",
                    serde_json::json!({
                        "active": false,
                        "status": "cancelled",
                        "group_id": group_id,
                    }),
                );
                return Ok(None);
            }
            let l_down = unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16) & 0x8000 != 0 };
            if l_down && !prev_down {
                let mut pt = POINT { x: 0, y: 0 };
                if unsafe { GetCursorPos(&mut pt) } != 0 {
                    let raw = unsafe { WindowFromPoint(pt) };
                    if !raw.is_null() {
                        let root = unsafe { GetAncestor(raw, GA_ROOT) };
                        let cand = if root.is_null() { raw } else { root };
                        let cand_id = cand as isize;
                        if cand_id != dock_hwnd && cand_id != toast_hwnd {
                            let (cls, title) = win32_class_and_title(cand);
                            if !title.trim().is_empty()
                                && !matches!(
                                    cls.as_str(),
                                    "Shell_TrayWnd"
                                        | "Shell_SecondaryTrayWnd"
                                        | "Progman"
                                        | "WorkerW"
                                        | "Windows.UI.Core.CoreWindow"
                                )
                            {
                                picked_hwnd = Some(cand);
                                break;
                            }
                        }
                    }
                }
            }
            prev_down = l_down;
            std::thread::sleep(std::time::Duration::from_millis(25));
        }

        let Some(hwnd) = picked_hwnd else {
            let _ = app.emit(
                "window_picker:state",
                serde_json::json!({
                    "active": false,
                    "status": "cancelled",
                    "group_id": group_id,
                }),
            );
            return Ok(None);
        };
        let hwnd_id = hwnd as isize;
        let mut pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let own_pid = std::process::id();

        let all = enumerate_desktop_windows(app);
        let member = if let Some(found) = all.iter().find(|w| w.hwnd == hwnd_id) {
            desktop_win_to_member(found)
        } else if pid == own_pid {
            // Try matching TickLite webview windows directly
            let meta_snap = POPOUT_META
                .get_or_init(|| Mutex::new(HashMap::new()))
                .lock()
                .map(|m| m.clone())
                .unwrap_or_default();
            let mut resolved_tl: Option<WindowGroupMemberDto> = None;
            let (gx, gy, gw, gh, gmax) = capture_window_geometry(hwnd);
            let (exe_n, exe_p) = win32_exe_info(hwnd);
            let (cls_n, title_n) = win32_class_and_title(hwnd);
            for (label, win) in app.webview_windows() {
                if let Ok(wh) = win.hwnd() {
                    if wh.0 as isize == hwnd_id {
                        let (tk, tid) = if label == "main" {
                            (Some("main".into()), Some("main".into()))
                        } else if let Some((k, i)) = meta_snap.get(&label) {
                            (Some(k.clone()), Some(i.clone()))
                        } else {
                            (Some("main".into()), Some(label.clone()))
                        };
                        resolved_tl = Some(WindowGroupMemberDto {
                            kind: "ticklite".into(),
                            target_kind: tk,
                            target_id: tid,
                            title: win.title().ok().filter(|t| !t.is_empty()).unwrap_or(title_n.clone()),
                            hwnd: Some(hwnd_id),
                            exe_name: Some(exe_n.clone()),
                            exe_path: Some(exe_p.clone()),
                            class_name: Some(cls_n.clone()),
                            explorer_path: None,
                            x: gx,
                            y: gy,
                            width: gw,
                            height: gh,
                            maximized: gmax,
                            always_on_top: false,
                        });
                        break;
                    }
                }
            }
            let Some(m) = resolved_tl else {
                return Ok(None);
            };
            m
        } else {
            let (gx, gy, gw, gh, gmax) = capture_window_geometry(hwnd);
            let (exe_n, exe_p) = win32_exe_info(hwnd);
            let (cls_n, title_n) = win32_class_and_title(hwnd);
            let exp_path = if exe_n.eq_ignore_ascii_case("explorer.exe") && cls_n == "CabinetWClass" {
                query_explorer_windows_paths().remove(&hwnd_id)
            } else {
                None
            };
            WindowGroupMemberDto {
                kind: "external".into(),
                target_kind: None,
                target_id: None,
                title: title_n,
                hwnd: Some(hwnd_id),
                exe_name: if exe_n.is_empty() { None } else { Some(exe_n) },
                exe_path: if exe_p.is_empty() { None } else { Some(exe_p) },
                class_name: if cls_n.is_empty() { None } else { Some(cls_n) },
                explorer_path: exp_path,
                x: gx,
                y: gy,
                width: gw,
                height: gh,
                maximized: gmax,
                always_on_top: false,
            }
        };

        let mut grp = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            db.get_window_group(group_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("Группа окон не найдена: {group_id}"))?
        };

        let existing_idx = grp.windows.iter().position(|m| {
            if member.kind == "ticklite" {
                m.kind == "ticklite"
                    && m.target_kind == member.target_kind
                    && m.target_id == member.target_id
            } else {
                m.hwnd == member.hwnd
                    || (m.exe_name.is_some()
                        && m.exe_name == member.exe_name
                        && m.title == member.title)
            }
        });
        if let Some(idx) = existing_idx {
            grp.windows[idx] = member.clone();
        } else {
            grp.windows.push(member.clone());
        }

        let groups = {
            let mut db = state.db.lock().map_err(|e| e.to_string())?;
            db.save_window_group(grp).map_err(|e| e.to_string())?;
            db.list_window_groups().map_err(|e| e.to_string())?
        };
        sync_window_group_hotkeys(app, &groups);
        let _ = app.emit("window_groups:changed", group_id);
        let _ = app.emit(
            "window_picker:state",
            serde_json::json!({
                "active": false,
                "status": "added",
                "group_id": group_id,
                "title": member.title,
                "kind": member.kind,
            }),
        );
        Ok(Some(member))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (app, state, group_id);
        Ok(None)
    }
}

pub fn open_window_group_editor_win(app: &AppHandle, group_id: Option<String>) -> Result<String, String> {
    let tid = group_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "new".to_string());
    open_popout_window(app, "window-group-editor", &tid, "Настройка группы окон", true, false)
}

fn parse_hotkey_to_shortcut(raw: &str) -> Option<Shortcut> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(sc) = Shortcut::from_str(trimmed) {
        return Some(sc);
    }
    let parts: Vec<&str> = trimmed.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mut mods = Modifiers::empty();
    let mut key_code: Option<Code> = None;
    for p in parts {
        match p.to_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "win" | "super" | "meta" => mods |= Modifiers::SUPER,
            "`" | "~" | "backquote" => key_code = Some(Code::Backquote),
            "space" => key_code = Some(Code::Space),
            "tab" => key_code = Some(Code::Tab),
            "0" => key_code = Some(Code::Digit0),
            "1" => key_code = Some(Code::Digit1),
            "2" => key_code = Some(Code::Digit2),
            "3" => key_code = Some(Code::Digit3),
            "4" => key_code = Some(Code::Digit4),
            "5" => key_code = Some(Code::Digit5),
            "6" => key_code = Some(Code::Digit6),
            "7" => key_code = Some(Code::Digit7),
            "8" => key_code = Some(Code::Digit8),
            "9" => key_code = Some(Code::Digit9),
            "f1" => key_code = Some(Code::F1),
            "f2" => key_code = Some(Code::F2),
            "f3" => key_code = Some(Code::F3),
            "f4" => key_code = Some(Code::F4),
            "f5" => key_code = Some(Code::F5),
            "f6" => key_code = Some(Code::F6),
            "f7" => key_code = Some(Code::F7),
            "f8" => key_code = Some(Code::F8),
            "f9" => key_code = Some(Code::F9),
            "f10" => key_code = Some(Code::F10),
            "f11" => key_code = Some(Code::F11),
            "f12" => key_code = Some(Code::F12),
            other if other.len() == 1 => {
                let c = other.chars().next().unwrap().to_ascii_uppercase();
                let candidate = format!("Key{c}");
                key_code = Code::from_str(&candidate).ok();
            }
            other => {
                key_code = Code::from_str(other).ok();
            }
        }
    }
    let code = key_code?;
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Some(Shortcut::new(mods_opt, code))
}

pub fn sync_window_group_hotkeys(app: &AppHandle, groups: &[WindowGroupDto]) {
    let map_lock = GROUP_SHORTCUT_MAP.get_or_init(|| Mutex::new(HashMap::new()));
    let gs = app.global_shortcut();
    if let Ok(mut guard) = map_lock.lock() {
        for (old_sc, _) in guard.drain() {
            let is_builtin = BUILTIN_SHORTCUTS
                .get()
                .map(|(a, b, c, d)| old_sc == *a || old_sc == *b || old_sc == *c || old_sc == *d)
                .unwrap_or(false);
            if !is_builtin {
                let _ = gs.unregister(old_sc);
            }
        }
        for grp in groups {
            if let Some(sc) = parse_hotkey_to_shortcut(&grp.hotkey) {
                let is_builtin = BUILTIN_SHORTCUTS
                    .get()
                    .map(|(a, b, c, d)| sc == *a || sc == *b || sc == *c || sc == *d)
                    .unwrap_or(false);
                if !is_builtin {
                    let _ = gs.register(sc);
                    guard.insert(sc, grp.id.clone());
                }
            }
        }
    }
}

// ============================================================================
// Desktop Obsidian Vault Auto-Sync Poller (called from runtime_engine)
// ============================================================================

pub(crate) struct ObsidianSyncGuard;

impl Drop for ObsidianSyncGuard {
    fn drop(&mut self) {
        OBSIDIAN_SYNC_BUSY.store(false, Ordering::SeqCst);
    }
}

pub(crate) fn try_acquire_obsidian_sync_guard() -> Option<ObsidianSyncGuard> {
    if OBSIDIAN_SYNC_BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        Some(ObsidianSyncGuard)
    } else {
        None
    }
}

pub fn poll_obsidian_sync_tick(app_bg: &AppHandle, state: &SharedState) {
    if !OBSIDIAN_PREFS_DIRTY.load(Ordering::SeqCst) && !OBSIDIAN_ENABLED_CACHE.load(Ordering::SeqCst) {
        return;
    }
    let obs_job = state.db.lock().ok().and_then(|db| {
        let prefs = db.get_app_prefs().ok()?;
        let enabled = prefs.obsidian.auto_sync_enabled && !prefs.obsidian.vault_dir.trim().is_empty();
        OBSIDIAN_ENABLED_CACHE.store(enabled, Ordering::SeqCst);
        OBSIDIAN_PREFS_DIRTY.store(false, Ordering::SeqCst);
        if !enabled {
            return None;
        }
        Some((
            prefs.obsidian,
            db.db_path().to_path_buf(),
            db.device_id().to_string(),
            state.data_dir.clone(),
        ))
    });
    if let Some((obs_prefs, db_path, dev_id, data_dir)) = obs_job {
        if let Some(_guard) = try_acquire_obsidian_sync_guard() {
            let app_obs = app_bg.clone();
            tauri::async_runtime::spawn(async move {
                let _held_guard = _guard;
                let vdir = obs_prefs.vault_dir.clone();
                let res = tokio::task::spawn_blocking(
                    move || -> anyhow::Result<ticklite_core::ObsidianSyncReportDto> {
                        let mut wdb = Database::open(&db_path, &dev_id)?;
                        wdb.sync_obsidian_vault(&vdir, &data_dir, &obs_prefs)
                    },
                )
                .await;
                match res {
                    Ok(Ok(rep)) => {
                        if rep.pulled > 0 || rep.created_from_obsidian > 0 || rep.moved > 0 {
                            let _ = app_obs.emit("items:changed", "obsidian_sync");
                        }
                    }
                    Ok(Err(e)) => {
                        diag::log_err("obsidian.auto_sync", &e);
                    }
                    Err(e) => {
                        diag::log_err("obsidian.auto_sync_join", &e);
                    }
                }
            });
        }
    }
}

// ============================================================================
// Desktop Lifecycle Setup
// ============================================================================

pub fn setup_desktop(app: &AppHandle, should_exit: Arc<AtomicBool>) -> tauri::Result<()> {
    let open_item = MenuItemBuilder::with_id("open", "Открыть TickLite (Ctrl+Alt+O)").build(app)?;
    let pomo_item = MenuItemBuilder::with_id("pomo_toggle", "Помодоро: Старт / Пауза (Ctrl+Alt+P)").build(app)?;
    let dock_item = MenuItemBuilder::with_id("toggle_dock", "Показать / скрыть мини-док окон").build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Выход").build(app)?;
    let menu = MenuBuilder::new(app)
        .items(&[&open_item, &pomo_item, &dock_item, &quit_item])
        .build()?;

    let exit_flag_menu = Arc::clone(&should_exit);
    let mut tray_builder = TrayIconBuilder::with_id("main-tray")
        .tooltip("TickLite — Local-First")
        .menu(&menu);
    if let Some(icon) = app.default_window_icon().cloned() {
        tray_builder = tray_builder.icon(icon);
    }
    let tray = tray_builder
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open" => show_or_recreate_main(app),
            "pomo_toggle" => {
                let state = app.state::<SharedState>();
                let snap = crate::toggle_focus_internal(&state);
                let _ = app.emit("pomo:tick", &snap);
            }
            "toggle_dock" => {
                let state = app.state::<SharedState>();
                let next_vis = {
                    let Ok(mut db) = state.db.lock() else { return };
                    let mut prefs = db.get_app_prefs().unwrap_or_default();
                    prefs.show_window_dock = !prefs.show_window_dock;
                    let _ = db.save_app_prefs(&prefs);
                    let pos = db
                        .get_setting("window_dock_pos")
                        .ok()
                        .flatten()
                        .and_then(|s| s.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
                    (prefs.show_window_dock, pos)
                };
                let app_cl = app.clone();
                tauri::async_runtime::spawn(async move {
                    sync_window_dock_visibility(&app_cl, next_vis.0, next_vis.1);
                });
                let _ = app.emit("items:changed", "prefs");
            }
            "quit" => {
                exit_flag_menu.store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_or_recreate_main(tray.app_handle());
            }
        })
        .build(app)?;

    // Global hotkeys (built-in + dynamic Window Group hotkeys in ONE handler)
    let sc_open = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyO);
    let sc_pomo = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyP);
    let sc_add = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyA);
    let sc_lock = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyL);
    let _ = BUILTIN_SHORTCUTS.set((sc_open, sc_pomo, sc_add, sc_lock));

    if app
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    if shortcut == &sc_open || shortcut == &sc_add {
                        show_or_recreate_main(app);
                    } else if shortcut == &sc_lock {
                        let _ = app.emit("app:lock", true);
                    } else if shortcut == &sc_pomo {
                        let state = app.state::<SharedState>();
                        let snap = crate::toggle_focus_internal(&state);
                        let _ = app.emit("pomo:tick", &snap);
                    } else {
                        let grp_id_opt = GROUP_SHORTCUT_MAP
                            .get()
                            .and_then(|m| m.lock().ok().and_then(|g| g.get(shortcut).cloned()));
                        if let Some(grp_id) = grp_id_opt {
                            let app_cl = app.clone();
                            tauri::async_runtime::spawn(async move {
                                let state = app_cl.state::<SharedState>();
                                if let Err(e) = toggle_window_group_by_id(&app_cl, &state, &grp_id, None, None) {
                                    diag::log_err("desktop.group_hotkey_toggle", &e);
                                }
                            });
                        }
                    }
                })
                .build(),
        )
        .is_ok()
    {
        let _ = app.global_shortcut().register(sc_open);
        let _ = app.global_shortcut().register(sc_pomo);
        let _ = app.global_shortcut().register(sc_add);
        let _ = app.global_shortcut().register(sc_lock);
    }

    // Initialize Window Groups hotkeys & Floating Mini-Dock on startup
    {
        let state = app.state::<SharedState>();
        let (groups, show_dock, dock_pos) = {
            let db = state.db.lock().unwrap_or_else(|e| e.into_inner());
            let groups = db.list_window_groups().unwrap_or_default();
            let prefs = db.get_app_prefs().unwrap_or_default();
            let pos = db
                .get_setting("window_dock_pos")
                .ok()
                .flatten()
                .and_then(|s| s.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
            (groups, prefs.show_window_dock, pos)
        };
        sync_window_group_hotkeys(app, &groups);
        sync_window_dock_visibility(app, show_dock, dock_pos);
    }

    // Delegate background Pomodoro + Reminder + Obsidian sync loop to cross-platform runtime_engine
    crate::runtime_engine::spawn_background_engine(app.clone(), Some(tray.id().as_ref().to_string()));

    Ok(())
}

/// Arranges Jedi `Обзор (2 окна)` on the active monitor:
/// left half = `projects` popout window, right half = `main` window.
pub fn apply_jedi_review_2windows(app: &AppHandle) -> Result<bool, String> {
    show_or_recreate_main(app);
    let main_win = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window unavailable".to_string())?;
    let (mx, my, mw, mh) = match main_win.current_monitor().ok().flatten() {
        Some(mon) => {
            let p = mon.position();
            let s = mon.size();
            (p.x, p.y, s.width, s.height)
        }
        None => (40, 40, 1440, 900),
    };
    let usable_w = mw.max(800);
    let usable_h = mh.saturating_sub(48).max(600);
    let half_w = usable_w / 2;

    let _ = main_win.unminimize();
    let _ = main_win.set_position(tauri::PhysicalPosition::new(mx + half_w as i32, my));
    let _ = main_win.set_size(tauri::PhysicalSize::new(usable_w - half_w, usable_h));

    let _ = open_popout_window_with_bounds(
        app,
        "view",
        "projects",
        "Проекты",
        false,
        Some(PopoutBounds {
            x: mx,
            y: my,
            width: half_w,
            height: usable_h,
            maximized: false,
        }),
    )?;
    let _ = main_win.set_focus();
    Ok(true)
}

pub fn set_windows_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::Registry::{
            RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            REG_SZ,
        };
        let subkey = to_wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = to_wide_null("TickLite");
        let mut hkey: HKEY = std::ptr::null_mut();
        unsafe {
            let rc = RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey);
            if rc != 0 || hkey.is_null() {
                return Err(format!("RegCreateKeyW failed ({rc})"));
            }
            if enabled {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let cmd_line = format!("\"{}\" --autostart", exe.display());
                let wide = to_wide_null(&cmd_line);
                let rc2 = RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    wide.as_ptr() as *const u8,
                    (wide.len() * 2) as u32,
                );
                RegCloseKey(hkey);
                if rc2 != 0 {
                    return Err(format!("RegSetValueExW failed ({rc2})"));
                }
            } else {
                let _ = RegDeleteValueW(hkey, val_name.as_ptr());
                RegCloseKey(hkey);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = enabled;
    Ok(())
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::{decode_file_url_to_win_path, normalize_win_path_key};

    #[test]
    fn decodes_file_url_with_spaces_and_cyrillic() {
        let p = decode_file_url_to_win_path("file:///D:/%D0%9F%D1%80%D0%BE%D0%B5%D0%BA%D1%82%201/Docs/");
        assert_eq!(p.as_deref(), Some(r"D:\Проект 1\Docs"));
        assert_eq!(decode_file_url_to_win_path("file:///C:/").as_deref(), Some(r"C:\"));
        assert_eq!(decode_file_url_to_win_path("https://example.com"), None);
    }

    #[test]
    fn normalizes_windows_path_keys_consistently() {
        assert_eq!(normalize_win_path_key(r"\\?\C:\Users\Test\"), r"c:\users\test");
        assert_eq!(normalize_win_path_key("c:/Users/Test"), r"c:\users\test");
    }

    #[test]
    fn prune_toast_queue_evicts_stale_and_older_pomo_toasts() {
        use super::{prune_toast_queue, ToastOverlayPayload};
        let now = chrono::Utc::now();
        let make = |id: &str, kind: &str, age_secs: i64| ToastOverlayPayload {
            id: id.into(),
            kind: kind.into(),
            title: id.into(),
            body: id.into(),
            item_uid: None,
            reminder_id: None,
            created_at: (now - chrono::Duration::seconds(age_secs)).to_rfc3339(),
            sound_kind: None,
            sound_volume: 0,
            play_sound: false,
            desc_preview: None,
            list_name: None,
            priority: None,
            due_at: None,
            checklist: Vec::new(),
            subtasks: Vec::new(),
        };

        // Incoming pomo_focus_done evicts stale (>90s) AND fresh older pomo_break_done, keeps fresh reminder
        let mut q = vec![
            make("old_rem", "reminder", 300),
            make("old_break", "pomo_break_done", 1500),
            make("fresh_break", "pomo_break_done", 5),
            make("fresh_rem", "reminder", 10),
        ];
        prune_toast_queue(&mut q, Some("pomo_focus_done"), now);
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].id, "fresh_rem");

        // Drain mode collapses multiple fresh pomo toasts to the newest one
        let mut q2 = vec![
            make("p1", "pomo_break_done", 20),
            make("r1", "reminder", 15),
            make("p2", "pomo_focus_done", 2),
        ];
        prune_toast_queue(&mut q2, None, now);
        let ids: Vec<&str> = q2.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["r1", "p2"]);
    }
}
