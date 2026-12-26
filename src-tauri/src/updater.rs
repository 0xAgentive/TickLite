use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use chrono::Utc;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use ticklite_core::{AppUpdateInfoDto, Database};

use crate::diag;

const REPO_LATEST_URL: &str = "https://api.github.com/repos/0xAgentive/TickLite/releases/latest";

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

fn normalize_version(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = normalize_version(raw);
    let core = clean.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

pub fn parse_sha256sums(txt: &str, target_asset_name: &str) -> Option<String> {
    for line in txt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*').trim();
        if name.eq_ignore_ascii_case(target_asset_name) && hash.len() == 64 {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn detect_platform_variant() -> &'static str {
    #[cfg(target_os = "android")]
    {
        return "android-apk";
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let unins = dir.join("uninstall.exe");
                if unins.is_file() {
                    return "windows-nsis";
                }
            }
        }
        return "windows-portable";
    }
    #[cfg(not(any(target_os = "android", target_os = "windows")))]
    {
        "other"
    }
}

fn pick_asset_for_variant<'a>(assets: &'a [GhAsset], variant: &str) -> Option<&'a GhAsset> {
    match variant {
        "android-apk" => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with("-android-arm64.apk"))
            .or_else(|| assets.iter().find(|a| a.name.to_ascii_lowercase().ends_with(".apk"))),
        "windows-nsis" => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with("-windows-x64-setup.exe")),
        "windows-portable" => assets
            .iter()
            .find(|a| a.name.to_ascii_lowercase().ends_with("-windows-x64-portable.zip"))
            .or_else(|| {
                assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with("-windows-x64-setup.exe"))
            }),
        _ => None,
    }
}

pub async fn check_app_update() -> Result<AppUpdateInfoDto, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let variant = detect_platform_variant().to_string();
    let checked_at = Utc::now().to_rfc3339();

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(format!("TickLite/{current_version}"))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let resp = client
        .get(REPO_LATEST_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Не удалось проверить обновления на GitHub: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub API вернул статус {}", resp.status()));
    }

    let rel: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("Ошибка разбора ответа GitHub Releases: {e}"))?;

    let latest_version = normalize_version(&rel.tag_name);
    let update_available = is_newer_version(&current_version, &latest_version);

    let asset = pick_asset_for_variant(&rel.assets, &variant);
    let mut expected_sha256 = None;
    if let (Some(chosen), Some(sums_asset)) = (
        asset,
        rel.assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt")),
    ) {
        if let Ok(sums_resp) = client.get(&sums_asset.browser_download_url).send().await {
            if sums_resp.status().is_success() {
                if let Ok(sums_txt) = sums_resp.text().await {
                    expected_sha256 = parse_sha256sums(&sums_txt, &chosen.name);
                }
            }
        }
    }

    Ok(AppUpdateInfoDto {
        current_version,
        latest_version,
        update_available,
        release_url: rel.html_url,
        release_name: rel.name.unwrap_or_else(|| rel.tag_name.clone()),
        release_notes: rel.body.unwrap_or_default(),
        published_at: rel.published_at.unwrap_or_default(),
        asset_name: asset.map(|a| a.name.clone()),
        asset_url: asset.map(|a| a.browser_download_url.clone()),
        asset_size_bytes: asset.map(|a| a.size).unwrap_or(0),
        expected_sha256,
        platform_variant: variant,
        checked_at,
        error: None,
    })
}

fn backup_database_before_update(db_arc: &Arc<Mutex<Database>>, version: &str) -> Result<PathBuf, String> {
    let db = db_arc.lock().map_err(|e| e.to_string())?;
    let src = db.db_path().to_path_buf();
    if !src.is_file() {
        return Ok(src);
    }
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let safe_ver: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let backup_path = parent.join(format!("ticklite.db.pre-update-{safe_ver}.bak"));
    db.backup_to_file(&backup_path)
        .map_err(|e| format!("Не удалось создать резервную копию БД перед обновлением: {e}"))?;

    // Prune older pre-update backups keeping only the latest 2
    let mut backups: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(parent)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("ticklite.db.pre-update-") && name.ends_with(".bak") {
                let mtime = e.metadata().ok()?.modified().ok()?;
                Some((mtime, e.path()))
            } else {
                None
            }
        })
        .collect();
    backups.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old_path) in backups.into_iter().skip(2) {
        let _ = std::fs::remove_file(old_path);
    }
    Ok(backup_path)
}

fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub async fn download_and_prepare_update(
    app: &AppHandle,
    db_arc: &Arc<Mutex<Database>>,
    data_dir: &Path,
    info: AppUpdateInfoDto,
) -> Result<String, String> {
    let url = info
        .asset_url
        .as_deref()
        .filter(|s| s.starts_with("https://"))
        .ok_or_else(|| "Отсутствует HTTPS-ссылка на файл обновления.".to_string())?;
    let name = info
        .asset_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("ticklite-update-{}", info.latest_version));

    let _ = app.emit(
        "update:progress",
        serde_json::json!({ "stage": "backup", "percent": 0, "downloaded": 0, "total": info.asset_size_bytes }),
    );
    let db_arc_bak = Arc::clone(db_arc);
    let cur_ver = info.current_version.clone();
    let backup_path = tokio::task::spawn_blocking(move || backup_database_before_update(&db_arc_bak, &cur_ver))
        .await
        .map_err(|e| e.to_string())??;
    diag::log_event(
        "info",
        "updater",
        "pre_update_backup",
        "Database backed up before update",
        Some(serde_json::json!({ "backup": backup_path.display().to_string(), "target": info.latest_version })),
    );

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .user_agent(format!("TickLite/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Ошибка загрузки обновления: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Сервер загрузки вернул статус {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(info.asset_size_bytes);
    let mut buf: Vec<u8> = Vec::with_capacity((total as usize).min(64 * 1024 * 1024));
    let mut last_pct: u64 = 0;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Прервана загрузка обновления: {e}"))?
    {
        buf.extend_from_slice(&chunk);
        if total > 0 {
            let pct = ((buf.len() as u64) * 100 / total).min(100);
            if pct >= last_pct + 2 || pct == 100 {
                last_pct = pct;
                let _ = app.emit(
                    "update:progress",
                    serde_json::json!({
                        "stage": "downloading",
                        "percent": pct,
                        "downloaded": buf.len(),
                        "total": total,
                    }),
                );
            }
        }
    }

    let _ = app.emit(
        "update:progress",
        serde_json::json!({ "stage": "verifying", "percent": 100, "downloaded": buf.len(), "total": total }),
    );
    let actual_sha = compute_sha256_hex(&buf);
    if let Some(ref expected) = info.expected_sha256 {
        if !actual_sha.eq_ignore_ascii_case(expected) {
            return Err(format!(
                "Контрольная сумма SHA-256 не совпала! Ожидалось {expected}, получено {actual_sha}. Обновление отменено."
            ));
        }
    }

    let updates_dir = data_dir.join("updates");
    std::fs::create_dir_all(&updates_dir).map_err(|e| e.to_string())?;
    let safe_name: String = name
        .chars()
        .map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let dest_path = updates_dir.join(&safe_name);
    std::fs::write(&dest_path, &buf)
        .map_err(|e| format!("Не удалось сохранить файл обновления: {e}"))?;

    #[cfg(target_os = "android")]
    {
        let _ = app.emit(
            "update:progress",
            serde_json::json!({ "stage": "ready", "percent": 100, "path": dest_path.display().to_string() }),
        );
        return Ok(dest_path.display().to_string());
    }

    #[cfg(target_os = "windows")]
    {
        let _ = app.emit(
            "update:progress",
            serde_json::json!({ "stage": "installing", "percent": 100, "path": dest_path.display().to_string() }),
        );
        if dest_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("exe"))
            .unwrap_or(false)
        {
            // NSIS silent upgrade preserves AppData SQLite DB & settings automatically
            std::process::Command::new(&dest_path)
                .arg("/S")
                .spawn()
                .map_err(|e| format!("Не удалось запустить установщик: {e}"))?;
            let app_exit = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(600)).await;
                app_exit.exit(0);
            });
            return Ok(dest_path.display().to_string());
        } else if dest_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("zip"))
            .unwrap_or(false)
        {
            // Portable zip atomic swap via PowerShell Expand-Archive + relaunch script
            let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let install_dir = current_exe
                .parent()
                .ok_or_else(|| "Не удалось определить папку установки".to_string())?;
            let script_path = updates_dir.join("apply_portable_update.cmd");
            let pid = std::process::id();
            let script = format!(
                "@echo off\r\n\
                chcp 65001 >nul\r\n\
                :wait\r\n\
                tasklist /FI \"PID eq {pid}\" 2>NUL | find /I \"{pid}\" >NUL\r\n\
                if \"%ERRORLEVEL%\"==\"0\" (timeout /t 1 /nobreak >nul & goto wait)\r\n\
                powershell -NoProfile -Command \"Expand-Archive -Path '{zip}' -DestinationPath '{stage}' -Force; Copy-Item -Path '{stage}\\*' -Destination '{dst}' -Recurse -Force; Remove-Item -Path '{stage}' -Recurse -Force\"\r\n\
                start \"\" \"{exe}\"\r\n",
                pid = pid,
                zip = dest_path.display(),
                stage = updates_dir.join("staging").display(),
                dst = install_dir.display(),
                exe = current_exe.display(),
            );
            std::fs::write(&script_path, script).map_err(|e| e.to_string())?;
            std::process::Command::new("cmd.exe")
                .args(["/C", &script_path.display().to_string()])
                .spawn()
                .map_err(|e| format!("Не удалось запустить скрипт обновления Portable: {e}"))?;
            let app_exit = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(400)).await;
                app_exit.exit(0);
            });
            return Ok(dest_path.display().to_string());
        }
        return Ok(dest_path.display().to_string());
    }

    #[cfg(not(any(target_os = "android", target_os = "windows")))]
    {
        Ok(dest_path.display().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("0.3.0", "0.4.0"));
        assert!(is_newer_version("0.3.0", "v0.3.1"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.4.0", "0.4.0"));
        assert!(!is_newer_version("0.4.0", "0.3.9"));
    }

    #[test]
    fn parses_sha256sums_correctly() {
        let sample = "\
5c58a05af2809eb434d6e95533efc7fe931e8dcb61a5c237a79e9781bddf77d6  TickLite-0.4.0-android-arm64.apk\n\
d5454abe8ca3a7c7ea6e747714573052ea0196c9912b54f226f426edce138ca9 *TickLite-0.4.0-windows-x64-setup.exe\n";
        assert_eq!(
            parse_sha256sums(sample, "TickLite-0.4.0-android-arm64.apk").as_deref(),
            Some("5c58a05af2809eb434d6e95533efc7fe931e8dcb61a5c237a79e9781bddf77d6")
        );
        assert_eq!(
            parse_sha256sums(sample, "TickLite-0.4.0-windows-x64-setup.exe").as_deref(),
            Some("d5454abe8ca3a7c7ea6e747714573052ea0196c9912b54f226f426edce138ca9")
        );
        assert!(parse_sha256sums(sample, "missing.bin").is_none());
    }
}
