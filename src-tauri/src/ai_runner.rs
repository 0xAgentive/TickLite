#[cfg(desktop)]
use std::collections::HashMap;
#[cfg(desktop)]
use std::io::{BufRead, BufReader, Write};
#[cfg(desktop)]
use std::path::PathBuf;
#[cfg(desktop)]
use std::process::{Command, Stdio};
#[cfg(desktop)]
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use ticklite_core::{
    ai::extract_changeset_from_text, AiChangeSetDto, AiModelDto, AiModelsDiscoveryDto, AiPrefsDto,
};

#[cfg(all(desktop, target_os = "windows"))]
use std::os::windows::process::CommandExt;
#[cfg(all(desktop, target_os = "windows"))]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(desktop)]
static ACTIVE_AI_PIDS: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();

#[cfg(desktop)]
pub fn detect_agy_binary() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("TICKLITE_AGY_PATH") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(&local_app);
        for rel in [
            "agy\\bin\\agy.exe",
            "agy\\agy.exe",
            "Programs\\agy\\agy.exe",
            "Programs\\Antigravity\\bin\\agy.cmd",
        ] {
            let cand = base.join(rel);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Ok(user_prof) = std::env::var("USERPROFILE") {
        let cand = PathBuf::from(user_prof).join(".local\\bin\\agy.exe");
        if cand.is_file() {
            return Some(cand);
        }
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("where.exe");
        cmd.arg("agy").creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Some(first) = s.lines().map(str::trim).find(|l| !l.is_empty()) {
                    let p = PathBuf::from(first);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(out) = Command::new("which").arg("agy").output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Some(first) = s.lines().map(str::trim).find(|l| !l.is_empty()) {
                    let p = PathBuf::from(first);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

#[cfg(not(desktop))]
pub fn detect_agy_binary() -> Option<std::path::PathBuf> {
    None
}

#[cfg(desktop)]
pub fn detect_claude_binary() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("TICKLITE_CLAUDE_PATH") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(user_prof) = std::env::var("USERPROFILE") {
        for rel in [
            ".local\\bin\\claude.exe",
            ".claude\\local\\claude.exe",
            "AppData\\Roaming\\npm\\claude.cmd",
        ] {
            let cand = PathBuf::from(&user_prof).join(rel);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        for name in ["claude.exe", "claude.cmd", "claude"] {
            let mut cmd = Command::new("where.exe");
            cmd.arg(name).creation_flags(CREATE_NO_WINDOW);
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout);
                    if let Some(first) = s.lines().map(str::trim).find(|l| !l.is_empty()) {
                        let p = PathBuf::from(first);
                        if p.is_file() {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(out) = Command::new("which").arg("claude").output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                if let Some(first) = s.lines().map(str::trim).find(|l| !l.is_empty()) {
                    let p = PathBuf::from(first);
                    if p.is_file() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

#[cfg(not(desktop))]
pub fn detect_claude_binary() -> Option<std::path::PathBuf> {
    None
}

#[cfg(desktop)]
fn spawn_hidden_cmd(bin: &PathBuf) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn model_has_effort_suffix(model_id: &str) -> bool {
    let lower = model_id.trim().to_ascii_lowercase();
    ["-none", "-low", "-medium", "-high", "-xhigh", "-max"]
        .iter()
        .any(|suf| lower.ends_with(suf))
}

fn model_family_tier(model_id: &str) -> u8 {
    let id = model_id.trim().to_ascii_lowercase();
    let tokens: Vec<&str> = id
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let has = |w: &str| tokens.contains(&w);
    if id.contains("flash-lite") || id.contains("flash_lite") || has("nano") || (has("flash") && has("lite")) {
        10
    } else if has("flash") || has("mini") || has("haiku") || has("hydrogen") {
        20
    } else if has("helium") {
        30
    } else if has("carbon") {
        40
    } else if has("neon") {
        50
    } else if has("orchestrator") {
        90
    } else if has("opus") {
        80
    } else if has("sonnet")
        || has("pro")
        || id.contains("gpt-4o")
        || id.contains("gpt-4.1")
        || id.contains("gpt-5")
        || has("o3")
        || has("o4")
    {
        60
    } else {
        55
    }
}

fn model_effort_tier(model_id: &str) -> u8 {
    let id = model_id.trim().to_ascii_lowercase();
    if id.ends_with("-none") {
        0
    } else if id.ends_with("-low") {
        1
    } else if id.ends_with("-medium") || id.ends_with("-med") {
        2
    } else if id.ends_with("-xhigh") {
        4
    } else if id.ends_with("-high") {
        3
    } else if id.ends_with("-max") {
        5
    } else {
        2
    }
}

/// Deterministically orders AI models from cheapest/fastest (`low`) to most expensive/deep (`high`/`xhigh`/`opus`/`orchestrator`).
pub fn sort_ai_models(models: &mut [AiModelDto]) {
    models.sort_by(|a, b| {
        let ka = (
            model_family_tier(&a.id),
            model_effort_tier(&a.id),
            a.id.to_ascii_lowercase(),
        );
        let kb = (
            model_family_tier(&b.id),
            model_effort_tier(&b.id),
            b.id.to_ascii_lowercase(),
        );
        ka.cmp(&kb)
    });
}

#[cfg(desktop)]
fn attach_local_proxy_if_needed(cmd: &mut Command, explicit_proxy: Option<&str>) {
    // Explicit proxy configured in Settings → AI takes precedence (never logged with credentials)
    if let Some(raw) = explicit_proxy.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        let valid_scheme = lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("socks5://")
            || lower.starts_with("socks5h://");
        let proxy_url = if valid_scheme {
            raw.to_string()
        } else {
            format!("http://{raw}")
        };
        cmd.env("HTTP_PROXY", &proxy_url);
        cmd.env("HTTPS_PROXY", &proxy_url);
        cmd.env("ALL_PROXY", &proxy_url);
        if std::env::var_os("NO_PROXY").is_none() {
            cmd.env("NO_PROXY", "localhost,127.0.0.1,::1");
        }
        return;
    }

    let has_http = std::env::var_os("HTTP_PROXY")
        .or_else(|| std::env::var_os("http_proxy"))
        .is_some();
    let has_https = std::env::var_os("HTTPS_PROXY")
        .or_else(|| std::env::var_os("https_proxy"))
        .is_some();
    if has_http && has_https {
        return;
    }
    // Optional opt-in local HTTP proxy via TICKLITE_LOCAL_PROXY (e.g. "http://127.0.0.1:8080")
    let Some(proxy_raw) = std::env::var("TICKLITE_LOCAL_PROXY").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) else {
        return;
    };
    let host_port = proxy_raw
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("");
    if let Ok(addr) = host_port.parse::<std::net::SocketAddr>() {
        if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
            let proxy_url = if proxy_raw.starts_with("http://") || proxy_raw.starts_with("https://") {
                proxy_raw
            } else {
                format!("http://{proxy_raw}")
            };
            if !has_http {
                cmd.env("HTTP_PROXY", &proxy_url);
            }
            if !has_https {
                cmd.env("HTTPS_PROXY", &proxy_url);
            }
            if std::env::var_os("NO_PROXY").is_none() {
                cmd.env("NO_PROXY", "localhost,127.0.0.1,::1");
            }
        }
    }
}

#[cfg(desktop)]
fn annotate_geo_error(msg: String) -> String {
    let low = msg.to_ascii_lowercase();
    if low.contains("user location is not supported") {
        format!(
            "{msg}\n\n[GEO_HINT] Маршрутизация AI CLI на ПК не прошла через поддерживаемый регион. Проверьте локальный прокси для agy.exe (Settings → AI → HTTP/SOCKS прокси для AI CLI) или системный маршрутизатор прокси на ПК. VPN на телефоне не требуется."
        )
    } else {
        msg
    }
}

pub async fn discover_models(
    provider_kind: &str,
    api_base_url: Option<&str>,
    api_key: Option<&str>,
) -> AiModelsDiscoveryDto {
    let agy_bin = detect_agy_binary();
    let agy_detected = agy_bin.is_some();
    let agy_path = agy_bin.as_ref().map(|p| p.display().to_string());
    let claude_bin = detect_claude_binary();
    let claude_detected = claude_bin.is_some();
    let claude_path = claude_bin.as_ref().map(|p| p.display().to_string());

    #[cfg(desktop)]
    let effective_provider = provider_kind;
    #[cfg(not(desktop))]
    let effective_provider = match provider_kind {
        "agy_cli" | "claude_code" | "custom_cli" => "openai_compat",
        other => other,
    };

    match effective_provider {
        "claude_code" => {
            let mut models = vec![
                AiModelDto { id: "claude-sonnet-4-5".into(), label: "Claude Sonnet 4.5 (Code CLI)".into(), provider: "claude_code".into(), supports_effort: true },
                AiModelDto { id: "claude-opus-4-1".into(), label: "Claude Opus 4.1 (Code CLI)".into(), provider: "claude_code".into(), supports_effort: true },
                AiModelDto { id: "claude-haiku-4-5".into(), label: "Claude Haiku 4.5 (Fast)".into(), provider: "claude_code".into(), supports_effort: false },
            ];
            sort_ai_models(&mut models);
            let warning = if claude_detected {
                None
            } else {
                Some("Claude Code CLI не найден в PATH (%USERPROFILE%\\.local\\bin\\claude.exe или %APPDATA%\\npm\\claude.cmd). Опционально: установите CLI или используйте Antigravity CLI / API.".into())
            };
            AiModelsDiscoveryDto {
                agy_detected,
                agy_path,
                claude_detected,
                claude_path,
                provider_kind: provider_kind.into(),
                models,
                warning,
            }
        }
        "agy_cli" => {
            #[cfg(desktop)]
            if let Some(bin) = agy_bin {
                let bin_clone = bin.clone();
                let res = tokio::task::spawn_blocking(move || {
                    let mut cmd = spawn_hidden_cmd(&bin_clone);
                    attach_local_proxy_if_needed(&mut cmd, None);
                    cmd.arg("models");
                    cmd.output()
                })
                .await;
                if let Ok(Ok(out)) = res {
                    if out.status.success() {
                        let txt = String::from_utf8_lossy(&out.stdout);
                        let mut models: Vec<AiModelDto> = txt
                            .lines()
                            .filter_map(|line| {
                                let clean = line.trim();
                                if clean.is_empty()
                                    || clean.starts_with("Fetching")
                                    || clean.starts_with("Available")
                                    || clean.starts_with("---")
                                {
                                    return None;
                                }
                                let (id_raw, label_raw) = match clean.split_once('\t') {
                                    Some((a, b)) => (a.trim(), b.trim()),
                                    None => return None,
                                };
                                let id = id_raw.trim_start_matches(['*', '-', '•']).trim();
                                if id.is_empty()
                                    || id.len() < 4
                                    || !id
                                        .chars()
                                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':'))
                                {
                                    return None;
                                }
                                Some(AiModelDto {
                                    id: id.to_string(),
                                    label: if label_raw.is_empty() {
                                        id.to_string()
                                    } else {
                                        label_raw.to_string()
                                    },
                                    provider: "agy_cli".into(),
                                    supports_effort: true,
                                })
                            })
                            .collect();
                        if models.is_empty() {
                            models = fallback_agy_models();
                        } else {
                            sort_ai_models(&mut models);
                        }
                        return AiModelsDiscoveryDto {
                            agy_detected,
                            agy_path,
                            claude_detected,
                            claude_path,
                            provider_kind: provider_kind.into(),
                            models,
                            warning: None,
                        };
                    }
                }
                return AiModelsDiscoveryDto {
                    agy_detected,
                    agy_path,
                    claude_detected,
                    claude_path,
                    provider_kind: provider_kind.into(),
                    models: fallback_agy_models(),
                    warning: Some("agy найден, но не удалось получить список моделей — показаны стандартные.".into()),
                };
            }
            AiModelsDiscoveryDto {
                agy_detected: false,
                agy_path: None,
                claude_detected,
                claude_path,
                provider_kind: provider_kind.into(),
                models: fallback_agy_models(),
                warning: Some("Бинарник agy CLI не найден в PATH или %LOCALAPPDATA%\\agy\\bin\\agy.exe. Выберите OpenAI/Anthropic/Gemini/Ollama или укажите путь к CLI.".into()),
            }
        }
        "ollama" => {
            let base = api_base_url
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("http://127.0.0.1:11434")
                .trim_end_matches('/');
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(4))
                .build()
                .unwrap_or_default();
            if let Ok(resp) = client.get(format!("{base}/api/tags")).send().await {
                if let Ok(val) = resp.json::<Value>().await {
                    let mut models = Vec::new();
                    if let Some(arr) = val.get("models").and_then(|v| v.as_array()) {
                        for m in arr {
                            if let Some(name) = m.get("name").and_then(|n| n.as_str()) {
                                models.push(AiModelDto {
                                    id: name.to_string(),
                                    label: name.to_string(),
                                    provider: "ollama".into(),
                                    supports_effort: false,
                                });
                            }
                        }
                    }
                    if !models.is_empty() {
                        sort_ai_models(&mut models);
                        return AiModelsDiscoveryDto {
                            agy_detected,
                            agy_path,
                            claude_detected,
                            claude_path,
                            provider_kind: provider_kind.into(),
                            models,
                            warning: None,
                        };
                    }
                }
            }
            AiModelsDiscoveryDto {
                agy_detected,
                agy_path,
                claude_detected,
                claude_path,
                provider_kind: provider_kind.into(),
                models: vec![
                    AiModelDto { id: "qwen2.5:14b".into(), label: "qwen2.5:14b".into(), provider: "ollama".into(), supports_effort: false },
                    AiModelDto { id: "llama3.1:8b".into(), label: "llama3.1:8b".into(), provider: "ollama".into(), supports_effort: false },
                ],
                warning: Some("Ollama не отвечает по указанному URL — проверьте, что сервер запущен.".into()),
            }
        }
        "openai_compat" => {
            let base = api_base_url
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("https://api.openai.com/v1")
                .trim_end_matches('/');
            let mut models = Vec::new();
            let mut warn = None;
            if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
                let client = reqwest::Client::builder()
                    .timeout(Duration::from_secs(6))
                    .build()
                    .unwrap_or_default();
                if let Ok(resp) = client
                    .get(format!("{base}/models"))
                    .bearer_auth(key)
                    .send()
                    .await
                {
                    if let Ok(val) = resp.json::<Value>().await {
                        if let Some(arr) = val.get("data").and_then(|v| v.as_array()) {
                            for m in arr.iter().take(40) {
                                if let Some(id) = m.get("id").and_then(|v| v.as_str()) {
                                    models.push(AiModelDto {
                                        id: id.to_string(),
                                        label: id.to_string(),
                                        provider: "openai_compat".into(),
                                        supports_effort: true,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            if models.is_empty() {
                models = vec![
                    AiModelDto { id: "gpt-4o-mini".into(), label: "gpt-4o-mini".into(), provider: "openai_compat".into(), supports_effort: false },
                    AiModelDto { id: "gpt-4.1".into(), label: "gpt-4.1".into(), provider: "openai_compat".into(), supports_effort: true },
                    AiModelDto { id: "o3-mini".into(), label: "o3-mini".into(), provider: "openai_compat".into(), supports_effort: true },
                    AiModelDto { id: "deepseek-chat".into(), label: "deepseek-chat".into(), provider: "openai_compat".into(), supports_effort: false },
                ];
                if api_key.map(str::trim).unwrap_or("").is_empty() {
                    warn = Some("Укажите API Key для автоматического чтения списка моделей.".into());
                }
            }
            sort_ai_models(&mut models);
            AiModelsDiscoveryDto {
                agy_detected,
                agy_path,
                claude_detected,
                claude_path,
                provider_kind: effective_provider.into(),
                models,
                warning: warn,
            }
        }
        "anthropic" => {
            let mut models = vec![
                AiModelDto { id: "claude-sonnet-4-5".into(), label: "Claude Sonnet 4.5".into(), provider: "anthropic".into(), supports_effort: true },
                AiModelDto { id: "claude-3-7-sonnet-latest".into(), label: "Claude 3.7 Sonnet".into(), provider: "anthropic".into(), supports_effort: true },
                AiModelDto { id: "claude-3-5-haiku-latest".into(), label: "Claude 3.5 Haiku".into(), provider: "anthropic".into(), supports_effort: false },
            ];
            sort_ai_models(&mut models);
            AiModelsDiscoveryDto {
                agy_detected,
                agy_path,
                claude_detected,
                claude_path,
                provider_kind: provider_kind.into(),
                models,
                warning: None,
            }
        }
        "gemini" => {
            let mut models = vec![
                AiModelDto { id: "gemini-2.5-pro".into(), label: "Gemini 2.5 Pro".into(), provider: "gemini".into(), supports_effort: true },
                AiModelDto { id: "gemini-2.5-flash".into(), label: "Gemini 2.5 Flash".into(), provider: "gemini".into(), supports_effort: true },
            ];
            sort_ai_models(&mut models);
            AiModelsDiscoveryDto {
                agy_detected,
                agy_path,
                claude_detected,
                claude_path,
                provider_kind: provider_kind.into(),
                models,
                warning: None,
            }
        }
        _ => AiModelsDiscoveryDto {
            agy_detected,
            agy_path,
            claude_detected,
            claude_path,
            provider_kind: provider_kind.into(),
            models: vec![AiModelDto {
                id: "custom".into(),
                label: "Custom CLI Binary".into(),
                provider: "custom_cli".into(),
                supports_effort: false,
            }],
            warning: None,
        },
    }
}

fn fallback_agy_models() -> Vec<AiModelDto> {
    let mut models = vec![
        AiModelDto { id: "gemini-4-neon-high".into(), label: "gemini-4-neon-high".into(), provider: "agy_cli".into(), supports_effort: true },
        AiModelDto { id: "gemini-4-neon-xhigh".into(), label: "gemini-4-neon-xhigh".into(), provider: "agy_cli".into(), supports_effort: true },
        AiModelDto { id: "gemini-4-carbon-high".into(), label: "gemini-4-carbon-high".into(), provider: "agy_cli".into(), supports_effort: true },
        AiModelDto { id: "claude-sonnet-5-5-high".into(), label: "claude-sonnet-5-5-high".into(), provider: "agy_cli".into(), supports_effort: true },
        AiModelDto { id: "claude-opus-5-5-high".into(), label: "claude-opus-5-5-high".into(), provider: "agy_cli".into(), supports_effort: true },
    ];
    sort_ai_models(&mut models);
    models
}

#[cfg(desktop)]
fn build_agy_mcp_add_args(mcp_url: &str, bearer_token: Option<&str>) -> Vec<String> {
    let mut args = vec!["mcp".into(), "add".into(), "--type".into(), "http".into()];
    if let Some(tok) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
        args.push("--header".into());
        args.push(format!("Authorization: Bearer {tok}"));
    }
    args.push("ticklite".into());
    args.push(mcp_url.into());
    args
}

#[cfg(desktop)]
fn build_claude_mcp_add_args(mcp_url: &str, bearer_token: Option<&str>) -> Vec<String> {
    let mut args = vec!["mcp".into(), "add".into(), "--transport".into(), "http".into()];
    if let Some(tok) = bearer_token.map(str::trim).filter(|t| !t.is_empty()) {
        args.push("--header".into());
        args.push(format!("Authorization: Bearer {tok}"));
    }
    args.push("ticklite".into());
    args.push(mcp_url.into());
    args
}

#[cfg(desktop)]
pub fn register_mcp_in_agy(mcp_url: &str, bearer_token: Option<&str>) -> Result<String, String> {
    let bin = detect_agy_binary().ok_or_else(|| "agy CLI не найден в системе".to_string())?;
    let mut cmd = spawn_hidden_cmd(&bin);
    cmd.args(build_agy_mcp_add_args(mcp_url, bearer_token));
    let out = cmd.output().map_err(|e| format!("Ошибка запуска agy mcp add: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if out.status.success() {
        Ok(if stdout.trim().is_empty() {
            "MCP-сервер ticklite зарегистрирован в agy".into()
        } else {
            stdout
        })
    } else {
        Err(format!("agy mcp add завершился с ошибкой: {stderr} {stdout}"))
    }
}

#[cfg(desktop)]
pub fn register_mcp_in_claude(mcp_url: &str, bearer_token: Option<&str>) -> Result<String, String> {
    let bin = detect_claude_binary().ok_or_else(|| "Claude Code CLI не найден в системе".to_string())?;
    let mut cmd = spawn_hidden_cmd(&bin);
    cmd.args(build_claude_mcp_add_args(mcp_url, bearer_token));
    let out = cmd.output().map_err(|e| format!("Ошибка запуска claude mcp add: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if out.status.success() {
        Ok(if stdout.trim().is_empty() {
            "MCP-сервер ticklite зарегистрирован в Claude Code CLI".into()
        } else {
            stdout
        })
    } else {
        Err(format!("claude mcp add завершился с ошибкой: {stderr} {stdout}"))
    }
}

#[cfg(desktop)]
pub fn cancel_ai_run(run_id: &str) -> Result<bool, String> {
    let pid_opt = ACTIVE_AI_PIDS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .ok()
        .and_then(|mut m| m.remove(run_id));
    if let Some(pid) = pid_opt {
        #[cfg(target_os = "windows")]
        {
            let mut killer = Command::new("taskkill");
            killer
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .creation_flags(CREATE_NO_WINDOW);
            let _ = killer.output();
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).output();
        }
        return Ok(true);
    }
    Ok(false)
}

fn emit_progress(app: &AppHandle, run_id: &str, line: &str, kind: &str) {
    let _ = app.emit(
        "ai:progress",
        json!({
            "run_id": run_id,
            "line": line,
            "kind": kind,
        }),
    );
}

pub async fn run_ai_proposal(
    app: &AppHandle,
    prefs: &AiPrefsDto,
    run_id: &str,
    prompt_text: &str,
    schema: &Value,
    session_id: Option<&str>,
) -> Result<(String, Option<String>, AiChangeSetDto), String> {
    match prefs.provider_kind.as_str() {
        "agy_cli" => {
            #[cfg(desktop)]
            {
                let bin = detect_agy_binary()
                    .ok_or_else(|| "agy CLI не найден. Установите agy или выберите API/Ollama в настройках AI.".to_string())?;
                return run_agy_cli_streaming(app, bin, prefs, run_id, prompt_text, schema, session_id).await;
            }
            #[cfg(not(desktop))]
            {
                let _ = (schema, session_id);
                Err("Настройте HTTP API провайдер (OpenAI / Anthropic / Gemini / Ollama) в Настройках → AI-агент.".into())
            }
        }
        "claude_code" => {
            #[cfg(desktop)]
            {
                let bin = detect_claude_binary()
                    .ok_or_else(|| "Claude Code CLI не найден в системе. Установите claude CLI или выберите другой провайдер в настройках AI.".to_string())?;
                return run_claude_code_cli(app, bin, prefs, run_id, prompt_text, schema).await;
            }
            #[cfg(not(desktop))]
            {
                let _ = schema;
                Err("Настройте HTTP API провайдер (OpenAI / Anthropic / Gemini / Ollama) в Настройках → AI-агент.".into())
            }
        }
        "custom_cli" => {
            #[cfg(desktop)]
            {
                let raw_path = prefs.custom_cli_path.trim();
                if raw_path.is_empty() {
                    return Err("Не указан путь к пользовательскому CLI в настройках AI.".into());
                }
                let bin = PathBuf::from(raw_path);
                return run_custom_cli(app, bin, prefs, run_id, prompt_text).await;
            }
            #[cfg(not(desktop))]
            {
                Err("Настройте HTTP API провайдер (OpenAI / Anthropic / Gemini / Ollama) в Настройках → AI-агент.".into())
            }
        }
        "openai_compat" | "ollama" => {
            run_openai_compat(app, prefs, run_id, prompt_text).await
        }
        "anthropic" => run_anthropic(app, prefs, run_id, prompt_text).await,
        "gemini" => run_gemini(app, prefs, run_id, prompt_text).await,
        other => Err(format!("Неподдерживаемый AI-провайдер: {other}")),
    }
}

#[cfg(desktop)]
fn run_agy_cli_attempt(
    app_cl: &AppHandle,
    bin: &PathBuf,
    prefs_cl: &AiPrefsDto,
    run_id_cl: &str,
    prompt_cl: &str,
    schema_path: &PathBuf,
    session_cl: Option<&str>,
    isolate_home: bool,
) -> Result<(String, Option<String>, AiChangeSetDto), (bool, String)> {
    let ai_cwd = std::env::temp_dir().join("ticklite_ai_cwd");
    let _ = std::fs::create_dir_all(&ai_cwd);
    let mut cmd = spawn_hidden_cmd(bin);
    cmd.current_dir(&ai_cwd);
    attach_local_proxy_if_needed(&mut cmd, prefs_cl.cli_proxy_url.as_deref());
    #[cfg(target_os = "windows")]
    if isolate_home {
        // Isolate USERPROFILE to an empty directory so user MCP servers (e.g. OAuth-gated context7)
        // never hang headless `agy --print`; Windows Credential Manager keyring auth stays intact.
        let agy_home = std::env::temp_dir().join("ticklite_agy_home");
        let _ = std::fs::create_dir_all(&agy_home);
        cmd.env("USERPROFILE", &agy_home);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = isolate_home;

    cmd.args([
        "--no-server",
        "--output-format",
        "stream-json",
        "--json-schema",
        &schema_path.display().to_string(),
        "--model",
        &prefs_cl.model_id,
        "--print-timeout",
        "180s",
        "--disable-slash-commands",
    ]);
    if !model_has_effort_suffix(&prefs_cl.model_id) && !prefs_cl.effort.trim().is_empty() {
        cmd.args(["--effort", prefs_cl.effort.trim()]);
    }
    if prefs_cl.sandbox_mode {
        cmd.arg("--sandbox");
    }
    let bounded_prompt: String = prompt_cl.chars().take(32_000).collect();
    cmd.args(["--print", &bounded_prompt]);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let started = std::time::Instant::now();
    crate::diag::log_trace(
        "ai",
        "agy_start",
        "Starting headless agy CLI",
        json!({
            "run_id": run_id_cl,
            "model_id": prefs_cl.model_id,
            "effort": prefs_cl.effort,
            "isolated_home": isolate_home,
            "sandbox": prefs_cl.sandbox_mode,
            "prompt_chars": bounded_prompt.chars().count(),
        }),
    );

    emit_progress(
        app_cl,
        run_id_cl,
        &format!("Запуск agy ({}, effort={})...", prefs_cl.model_id, prefs_cl.effort),
        "status",
    );

    let mut child = cmd
        .spawn()
        .map_err(|e| (false, format!("Не удалось запустить agy CLI: {e}")))?;
    let pid = child.id();
    if let Ok(mut m) = ACTIVE_AI_PIDS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
        m.insert(run_id_cl.to_string(), pid);
    }

    // Drain stderr on a dedicated thread so a verbose stderr pipe can never deadlock stdout.
    let stderr_buf = std::sync::Arc::new(Mutex::new(String::new()));
    let stderr_handle = child.stderr.take().map(|stderr| {
        let buf = std::sync::Arc::clone(&stderr_buf);
        std::thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line_res in reader.lines() {
                let Ok(line) = line_res else { break };
                if let Ok(mut s) = buf.lock() {
                    if s.len() < 4000 {
                        if !s.is_empty() {
                            s.push('\n');
                        }
                        s.push_str(&line);
                    }
                }
            }
        })
    });

    let mut raw_lines = Vec::new();
    let mut discovered_sid: Option<String> = session_cl.map(str::to_string);
    let mut best_json_text: Option<String> = None;
    let mut agy_result_error: Option<String> = None;
    let mut last_generic_event: String = String::new();
    let mut last_event_name: String = "spawn".into();

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line_res in reader.lines() {
            let Ok(line) = line_res else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            raw_lines.push(trimmed.to_string());
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                if let Some(sid) = val
                    .get("conversation_id")
                    .or_else(|| val.get("session_id"))
                    .or_else(|| val.pointer("/result/conversation_id"))
                    .or_else(|| val.pointer("/step_update/conversation_id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    discovered_sid = Some(sid.to_string());
                }
                if let Some(so) = val.pointer("/result/structured_output") {
                    best_json_text = Some(so.to_string());
                } else if let Some(so) = val.get("structured_output") {
                    best_json_text = Some(so.to_string());
                } else if let Some(resp_str) = val
                    .pointer("/result/response")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    best_json_text = Some(resp_str.to_string());
                } else if let Some(res_str) = val
                    .get("result")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    best_json_text = Some(res_str.to_string());
                }
                if let Some(err_str) = val
                    .pointer("/result/error")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    agy_result_error = Some(err_str.to_string());
                }
                let extracted_delta = val
                    .pointer("/step_update/text_delta")
                    .or_else(|| val.pointer("/step_update/thought_delta"))
                    .or_else(|| val.pointer("/step_update/thought"))
                    .or_else(|| val.pointer("/step_update/thinking"))
                    .or_else(|| val.pointer("/step_update/content"))
                    .or_else(|| val.pointer("/step_update/message"))
                    .or_else(|| val.pointer("/step_update/status"))
                    .or_else(|| val.get("thought_delta"))
                    .or_else(|| val.get("thought"))
                    .or_else(|| val.get("thinking"))
                    .or_else(|| val.get("delta"))
                    .or_else(|| val.get("text"))
                    .or_else(|| val.get("message"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                if let Some(delta) = extracted_delta {
                    last_generic_event.clear();
                    last_event_name = "delta".into();
                    emit_progress(app_cl, run_id_cl, delta, "delta");
                } else {
                    let step_type = val
                        .pointer("/step_update/step_type")
                        .or_else(|| val.pointer("/step_update/type"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let evt_t = val
                        .get("event")
                        .or_else(|| val.get("type"))
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let key_name = step_type.or(evt_t);
                    if let Some(kn) = key_name {
                        last_event_name = kn.to_string();
                    }
                    let friendly = match key_name {
                        Some("init") => Some("Подготовка модели..."),
                        Some("user_input") => Some("Передача контекста..."),
                        Some("system_message") => Some("Применение правил..."),
                        Some("thinking") | Some("reasoning") => Some("Модель рассуждает..."),
                        Some("tool_call") | Some("tool") => Some("Анализ данных..."),
                        Some("response") | Some("assistant_message") | Some("agent_response") => {
                            Some("Формирование ответа...")
                        }
                        Some("step_update") => Some("Модель анализирует задачи..."),
                        Some("result") | Some("done") | Some("finish") => Some("Финализация ответа..."),
                        Some(other) => Some(other),
                        None => None,
                    };
                    if let Some(label) = friendly {
                        if label != last_generic_event {
                            last_generic_event = label.to_string();
                            emit_progress(app_cl, run_id_cl, label, "event");
                        }
                    }
                }
            } else {
                last_generic_event.clear();
                last_event_name = "raw_stdout".into();
                emit_progress(app_cl, run_id_cl, trimmed, "stdout");
            }
        }
    }

    let status = child.wait().map_err(|e| (false, e.to_string()))?;
    if let Some(jh) = stderr_handle {
        let _ = jh.join();
    }
    if let Ok(mut m) = ACTIVE_AI_PIDS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
        m.remove(run_id_cl);
    }
    let stderr_str = stderr_buf.lock().map(|s| s.clone()).unwrap_or_default();
    let duration_ms = started.elapsed().as_millis() as u64;
    let exit_code = status.code();

    crate::diag::log_trace(
        "ai",
        "agy_done",
        "Headless agy CLI finished",
        json!({
            "run_id": run_id_cl,
            "model_id": prefs_cl.model_id,
            "isolated_home": isolate_home,
            "duration_ms": duration_ms,
            "exit_code": exit_code,
            "last_event": last_event_name,
            "has_structured": best_json_text.is_some(),
            "stderr_tail": stderr_str.chars().take(300).collect::<String>(),
        }),
    );

    if best_json_text.is_none() {
        if let Some(err_msg) = agy_result_error {
            let lower = err_msg.to_ascii_lowercase();
            let auth_err = lower.contains("not logged in")
                || lower.contains("unauthenticated")
                || lower.contains("login required")
                || lower.contains("sign in");
            return Err((auth_err, annotate_geo_error(format!("agy CLI ошибка: {err_msg}"))));
        }
    }

    let full_raw = if let Some(best) = best_json_text {
        best
    } else {
        raw_lines.join("\n")
    };

    if !status.success() && full_raw.trim().is_empty() {
        let lower = stderr_str.to_ascii_lowercase();
        let auth_err = lower.contains("not logged in")
            || lower.contains("unauthenticated")
            || lower.contains("login required")
            || lower.contains("sign in");
        return Err((auth_err, annotate_geo_error(format!("agy CLI ошибка: {stderr_str}"))));
    }

    let cs = extract_changeset_from_text(&full_raw)
        .map_err(|e| (false, format!("{e}. Сырой вывод: {}", &full_raw.chars().take(400).collect::<String>())))?;
    Ok((full_raw, discovered_sid, cs))
}

#[cfg(desktop)]
async fn run_agy_cli_streaming(
    app: &AppHandle,
    bin: PathBuf,
    prefs: &AiPrefsDto,
    run_id: &str,
    prompt_text: &str,
    schema: &Value,
    session_id: Option<&str>,
) -> Result<(String, Option<String>, AiChangeSetDto), String> {
    let app_cl = app.clone();
    let prefs_cl = prefs.clone();
    let run_id_cl = run_id.to_string();
    let prompt_cl = prompt_text.to_string();
    let session_cl = session_id.map(str::to_string);
    let schema_str = serde_json::to_string(schema).unwrap_or_else(|_| "{}".into());

    tokio::task::spawn_blocking(move || -> Result<(String, Option<String>, AiChangeSetDto), String> {
        let schema_path = std::env::temp_dir().join(format!("ticklite_ai_schema_{run_id_cl}.json"));
        std::fs::write(&schema_path, &schema_str)
            .map_err(|e| format!("Не удалось записать JSON-схему AI: {e}"))?;

        let attempt = run_agy_cli_attempt(
            &app_cl,
            &bin,
            &prefs_cl,
            &run_id_cl,
            &prompt_cl,
            &schema_path,
            session_cl.as_deref(),
            cfg!(target_os = "windows"),
        );

        let final_res = match attempt {
            Ok(ok) => Ok(ok),
            Err((true, _auth_msg)) if cfg!(target_os = "windows") => {
                emit_progress(
                    &app_cl,
                    &run_id_cl,
                    "Повтор запуска agy со стандартным профилем...",
                    "status",
                );
                run_agy_cli_attempt(
                    &app_cl,
                    &bin,
                    &prefs_cl,
                    &run_id_cl,
                    &prompt_cl,
                    &schema_path,
                    session_cl.as_deref(),
                    false,
                )
                .map_err(|(_, e)| e)
            }
            Err((_, e)) => Err(e),
        };

        let _ = std::fs::remove_file(&schema_path);
        final_res
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(desktop)]
async fn run_claude_code_cli(
    app: &AppHandle,
    bin: PathBuf,
    prefs: &AiPrefsDto,
    run_id: &str,
    prompt_text: &str,
    schema: &Value,
) -> Result<(String, Option<String>, AiChangeSetDto), String> {
    let app_cl = app.clone();
    let prefs_cl = prefs.clone();
    let run_id_cl = run_id.to_string();
    let prompt_cl = prompt_text.to_string();
    let schema_str = serde_json::to_string(schema).unwrap_or_else(|_| "{}".into());

    tokio::task::spawn_blocking(move || -> Result<(String, Option<String>, AiChangeSetDto), String> {
        let ai_cwd = std::env::temp_dir().join("ticklite_ai_cwd");
        let _ = std::fs::create_dir_all(&ai_cwd);
        let mut cmd = spawn_hidden_cmd(&bin);
        cmd.current_dir(&ai_cwd);
        attach_local_proxy_if_needed(&mut cmd, prefs_cl.cli_proxy_url.as_deref());
        let bounded_prompt: String = prompt_cl.chars().take(32_000).collect();
        cmd.args(["-p", "--output-format", "json"]);
        if !prefs_cl.model_id.trim().is_empty() {
            cmd.args(["--model", prefs_cl.model_id.trim()]);
        }
        cmd.args(["--json-schema", &schema_str, &bounded_prompt]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());

        emit_progress(&app_cl, &run_id_cl, &format!("Запуск Claude Code CLI ({})...", prefs_cl.model_id), "status");
        let child = cmd.spawn().map_err(|e| format!("Не удалось запустить claude CLI: {e}"))?;
        let pid = child.id();
        if let Ok(mut m) = ACTIVE_AI_PIDS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
            m.insert(run_id_cl.clone(), pid);
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if let Ok(mut m) = ACTIVE_AI_PIDS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
            m.remove(&run_id_cl);
        }
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        if !out.status.success() && stdout.trim().is_empty() {
            return Err(format!("Claude Code CLI ошибка: {stderr}"));
        }

        let mut best_text = stdout.clone();
        let mut sid: Option<String> = None;
        if let Ok(val) = serde_json::from_str::<Value>(stdout.trim()) {
            sid = val.get("session_id").and_then(|v| v.as_str()).map(String::from);
            if let Some(so) = val.get("structured_output") {
                best_text = so.to_string();
            } else if let Some(res) = val.get("result").and_then(|v| v.as_str()) {
                best_text = res.to_string();
            }
        }
        let cs = extract_changeset_from_text(&best_text)
            .map_err(|e| format!("{e}. Сырой вывод: {}", &best_text.chars().take(400).collect::<String>()))?;
        Ok((best_text, sid, cs))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(desktop)]
async fn run_custom_cli(
    app: &AppHandle,
    bin: PathBuf,
    prefs: &AiPrefsDto,
    run_id: &str,
    prompt_text: &str,
) -> Result<(String, Option<String>, AiChangeSetDto), String> {
    let app_cl = app.clone();
    let args_raw = prefs.custom_cli_args.clone();
    let run_id_cl = run_id.to_string();
    let prompt_cl = prompt_text.to_string();
    tokio::task::spawn_blocking(move || -> Result<(String, Option<String>, AiChangeSetDto), String> {
        let mut cmd = spawn_hidden_cmd(&bin);
        for tok in args_raw.split_whitespace() {
            cmd.arg(tok);
        }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        emit_progress(&app_cl, &run_id_cl, "Запуск пользовательского CLI...", "status");
        let mut child = cmd.spawn().map_err(|e| format!("Custom CLI ошибка: {e}"))?;
        let pid = child.id();
        if let Ok(mut m) = ACTIVE_AI_PIDS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
            m.insert(run_id_cl.clone(), pid);
        }
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt_cl.as_bytes());
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if let Ok(mut m) = ACTIVE_AI_PIDS.get_or_init(|| Mutex::new(HashMap::new())).lock() {
            m.remove(&run_id_cl);
        }
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        if !out.status.success() && stdout.trim().is_empty() {
            return Err(format!("Custom CLI ошибка: {stderr}"));
        }
        let cs = extract_changeset_from_text(&stdout).map_err(|e| e.to_string())?;
        Ok((stdout, None, cs))
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn run_openai_compat(
    app: &AppHandle,
    prefs: &AiPrefsDto,
    run_id: &str,
    prompt_text: &str,
) -> Result<(String, Option<String>, AiChangeSetDto), String> {
    let is_ollama = prefs.provider_kind == "ollama";
    let base = if prefs.api_base_url.trim().is_empty() {
        if is_ollama {
            "http://127.0.0.1:11434/v1"
        } else {
            "https://api.openai.com/v1"
        }
    } else {
        let raw = prefs.api_base_url.trim().trim_end_matches('/');
        raw
    };
    let endpoint = if is_ollama && !base.ends_with("/v1") {
        format!("{base}/v1/chat/completions")
    } else {
        format!("{base}/chat/completions")
    };
    if !is_ollama && prefs.api_key.trim().is_empty() {
        return Err("Не задан API Key для OpenAI-совместимого провайдера.".into());
    }
    emit_progress(app, run_id, &format!("Отправка запроса в {} ({})...", prefs.provider_kind, prefs.model_id), "status");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.post(&endpoint).json(&json!({
        "model": prefs.model_id,
        "messages": [
            { "role": "user", "content": prompt_text }
        ],
        "response_format": { "type": "json_object" },
        "temperature": 0.2
    }));
    if !prefs.api_key.trim().is_empty() {
        req = req.bearer_auth(prefs.api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("Ошибка HTTP запроса: {e}"))?;
    let status = resp.status();
    let body_text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("API вернул {status}: {}", body_text.chars().take(350).collect::<String>()));
    }
    let val: Value = serde_json::from_str(&body_text).map_err(|e| e.to_string())?;
    let content = val
        .get("choices")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|t| t.as_str())
        .unwrap_or(&body_text)
        .to_string();
    let cs = extract_changeset_from_text(&content).map_err(|e| e.to_string())?;
    Ok((content, None, cs))
}

async fn run_anthropic(
    app: &AppHandle,
    prefs: &AiPrefsDto,
    run_id: &str,
    prompt_text: &str,
) -> Result<(String, Option<String>, AiChangeSetDto), String> {
    let key = prefs.api_key.trim();
    if key.is_empty() {
        return Err("Не задан Anthropic API Key.".into());
    }
    let base = if prefs.api_base_url.trim().is_empty() {
        "https://api.anthropic.com"
    } else {
        prefs.api_base_url.trim().trim_end_matches('/')
    };
    emit_progress(app, run_id, &format!("Запрос Anthropic ({})...", prefs.model_id), "status");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .post(format!("{base}/v1/messages"))
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": prefs.model_id,
            "max_tokens": 4096,
            "messages": [{ "role": "user", "content": prompt_text }]
        }))
        .send()
        .await
        .map_err(|e| format!("Ошибка HTTP Anthropic: {e}"))?;
    let status = resp.status();
    let body_text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("Anthropic API {status}: {}", body_text.chars().take(350).collect::<String>()));
    }
    let val: Value = serde_json::from_str(&body_text).map_err(|e| e.to_string())?;
    let text = val
        .get("content")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.iter().find_map(|b| b.get("text").and_then(|t| t.as_str())))
        .unwrap_or(&body_text)
        .to_string();
    let cs = extract_changeset_from_text(&text).map_err(|e| e.to_string())?;
    Ok((text, None, cs))
}

async fn run_gemini(
    app: &AppHandle,
    prefs: &AiPrefsDto,
    run_id: &str,
    prompt_text: &str,
) -> Result<(String, Option<String>, AiChangeSetDto), String> {
    let key = prefs.api_key.trim();
    if key.is_empty() {
        return Err("Не задан Gemini API Key.".into());
    }
    emit_progress(app, run_id, &format!("Запрос Gemini ({})...", prefs.model_id), "status");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={key}",
        prefs.model_id.trim()
    );
    let resp = client
        .post(&url)
        .json(&json!({
            "contents": [{ "parts": [{ "text": prompt_text }] }],
            "generationConfig": {
                "responseMimeType": "application/json",
                "temperature": 0.2
            }
        }))
        .send()
        .await
        .map_err(|e| format!("Ошибка HTTP Gemini: {e}"))?;
    let status = resp.status();
    let body_text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("Gemini API {status}: {}", body_text.chars().take(350).collect::<String>()));
    }
    let val: Value = serde_json::from_str(&body_text).map_err(|e| e.to_string())?;
    let text = val
        .get("candidates")
        .and_then(|c| c.get(0))
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(|p| p.get(0))
        .and_then(|p| p.get("text"))
        .and_then(|t| t.as_str())
        .unwrap_or(&body_text)
        .to_string();
    let cs = extract_changeset_from_text(&text).map_err(|e| e.to_string())?;
    Ok((text, None, cs))
}

#[cfg(desktop)]
pub fn launch_tui_session(
    prefs: &AiPrefsDto,
    session_id: Option<&str>,
    initial_prompt: Option<&str>,
    working_dir: Option<&str>,
) -> Result<String, String> {
    let bin = if prefs.provider_kind == "custom_cli" && !prefs.custom_cli_path.trim().is_empty() {
        PathBuf::from(prefs.custom_cli_path.trim())
    } else if prefs.provider_kind == "claude_code" {
        detect_claude_binary().ok_or_else(|| {
            "Claude Code CLI не найден для запуска TUI-сессии. Установите claude CLI или выберите agy/Custom CLI.".to_string()
        })?
    } else {
        detect_agy_binary().ok_or_else(|| {
            "agy CLI не найден для запуска TUI-сессии. Установите agy или задайте Custom CLI.".to_string()
        })?
    };

    let resolved_dir: Option<PathBuf> = working_dir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .and_then(|p| {
            if p.is_dir() {
                Some(p)
            } else if p.is_file() {
                p.parent().map(PathBuf::from)
            } else {
                None
            }
        });

    let mut args: Vec<String> = Vec::new();
    if prefs.provider_kind == "claude_code" {
        if !prefs.model_id.trim().is_empty() {
            args.push("--model".into());
            args.push(prefs.model_id.clone());
        }
        if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
            args.push("--resume".into());
            args.push(sid.to_string());
        }
        if let Some(prompt) = initial_prompt.filter(|s| !s.trim().is_empty()) {
            args.push(prompt.to_string());
        }
    } else if prefs.provider_kind != "custom_cli" {
        if !prefs.model_id.trim().is_empty() {
            args.push("--model".into());
            args.push(prefs.model_id.clone());
        }
        if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
            args.push("--resume".into());
            args.push(sid.to_string());
        }
        if let Some(prompt) = initial_prompt.filter(|s| !s.trim().is_empty()) {
            args.push("--prompt-interactive".into());
            args.push(prompt.to_string());
        }
    }

    #[cfg(target_os = "windows")]
    {
        let mut wt_check = Command::new("where.exe");
        wt_check.arg("wt.exe").creation_flags(CREATE_NO_WINDOW);
        if wt_check.output().map(|o| o.status.success()).unwrap_or(false) {
            let mut cmd = Command::new("wt.exe");
            attach_local_proxy_if_needed(&mut cmd, prefs.cli_proxy_url.as_deref());
            cmd.args(["new-tab", "--title", "TickLite AI TUI"]);
            if let Some(ref dir) = resolved_dir {
                cmd.args(["-d", &dir.display().to_string()]);
            }
            cmd.arg(&bin.display().to_string());
            cmd.args(&args);
            cmd.spawn().map_err(|e| format!("Не удалось открыть Windows Terminal: {e}"))?;
        } else {
            let mut cmd = Command::new("cmd.exe");
            attach_local_proxy_if_needed(&mut cmd, prefs.cli_proxy_url.as_deref());
            if let Some(ref dir) = resolved_dir {
                cmd.current_dir(dir);
            }
            cmd.args(["/C", "start", "TickLite AI TUI", &bin.display().to_string()]);
            cmd.args(&args);
            cmd.spawn().map_err(|e| format!("Не удалось открыть консоль AI TUI: {e}"))?;
        }
        return Ok("Терминальная сессия AI запущена в отдельном окне (привяжите его к Window Group при необходимости)".into());
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut cmd = Command::new("x-terminal-emulator");
        if let Some(ref dir) = resolved_dir {
            cmd.current_dir(dir);
        }
        cmd.arg("-e")
            .arg(bin)
            .args(&args)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok("TUI-сессия AI запущена".into())
    }
}

#[cfg(all(test, desktop))]
mod tests {
    use super::{
        build_agy_mcp_add_args, build_claude_mcp_add_args, detect_agy_binary,
        model_has_effort_suffix, sort_ai_models,
    };
    use ticklite_core::AiModelDto;

    #[test]
    fn detects_model_effort_suffix_variants() {
        assert!(model_has_effort_suffix("gemini-4-neon-high"));
        assert!(model_has_effort_suffix("claude-sonnet-5-5-low"));
        assert!(model_has_effort_suffix("gemini-4-hydrogen-xhigh"));
        assert!(!model_has_effort_suffix("gemini-pro-orchestrator"));
        assert!(!model_has_effort_suffix("claude-sonnet-4-5"));
    }

    #[test]
    fn detect_agy_binary_respects_ticklite_agy_path_env() {
        let exe = std::env::current_exe().expect("current test exe");
        std::env::set_var("TICKLITE_AGY_PATH", &exe);
        let detected = detect_agy_binary();
        std::env::remove_var("TICKLITE_AGY_PATH");
        assert_eq!(detected.as_deref(), Some(exe.as_path()));
    }

    #[test]
    fn build_agy_mcp_add_args_places_flags_before_name() {
        let without_tok = build_agy_mcp_add_args("http://127.0.0.1:38451/mcp", None);
        assert_eq!(
            without_tok,
            vec!["mcp", "add", "--type", "http", "ticklite", "http://127.0.0.1:38451/mcp"]
        );

        let with_tok = build_agy_mcp_add_args("http://127.0.0.1:38451/mcp", Some("secret123"));
        assert_eq!(
            with_tok,
            vec![
                "mcp",
                "add",
                "--type",
                "http",
                "--header",
                "Authorization: Bearer secret123",
                "ticklite",
                "http://127.0.0.1:38451/mcp",
            ]
        );
    }

    #[test]
    fn build_claude_mcp_add_args_places_flags_before_name() {
        let without_tok = build_claude_mcp_add_args("http://127.0.0.1:38451/mcp", Some("   "));
        assert_eq!(
            without_tok,
            vec![
                "mcp",
                "add",
                "--transport",
                "http",
                "ticklite",
                "http://127.0.0.1:38451/mcp"
            ]
        );

        let with_tok = build_claude_mcp_add_args("http://127.0.0.1:38451/mcp", Some("tok-abc"));
        assert_eq!(
            with_tok,
            vec![
                "mcp",
                "add",
                "--transport",
                "http",
                "--header",
                "Authorization: Bearer tok-abc",
                "ticklite",
                "http://127.0.0.1:38451/mcp",
            ]
        );
    }

    #[test]
    fn test_sort_ai_models_orders_cheapest_low_to_expensive() {
        let mk = |id: &str| AiModelDto {
            id: id.into(),
            label: id.into(),
            provider: "agy_cli".into(),
            supports_effort: true,
        };
        let mut models = vec![
            mk("gemini-4-neon-high"),
            mk("gemini-4-neon-xhigh"),
            mk("gemini-4-neon-medium"),
            mk("gemini-4-neon-low"),
            mk("gemini-4-carbon-high"),
            mk("gemini-4-carbon-medium"),
            mk("gemini-4-carbon-low"),
            mk("gemini-4-helium-xhigh"),
            mk("gemini-4-helium-high"),
            mk("gemini-4-helium-medium"),
            mk("gemini-4-helium-low"),
            mk("gemini-4-hydrogen-xhigh"),
            mk("gemini-4-hydrogen-high"),
            mk("gemini-4-hydrogen-medium"),
            mk("gemini-4-hydrogen-low"),
            mk("gemini-pro-orchestrator"),
            mk("claude-opus-5-5-high"),
            mk("claude-opus-5-5-medium"),
            mk("claude-opus-5-5-low"),
            mk("claude-sonnet-5-5-high"),
            mk("claude-sonnet-5-5-medium"),
            mk("claude-sonnet-5-5-low"),
            mk("gpt-4o-mini"),
            mk("gpt-4o"),
            mk("claude-3-5-haiku-latest"),
            mk("gemini-2.5-flash"),
            mk("gemini-2.5-pro"),
            mk("gemini-2.5-flash-lite"),
        ];
        sort_ai_models(&mut models);
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids[0], "gemini-2.5-flash-lite");
        let pos = |id: &str| ids.iter().position(|x| *x == id).unwrap();
        assert!(pos("gemini-2.5-flash-lite") < pos("gemini-4-hydrogen-low"));
        assert!(pos("gemini-4-hydrogen-low") < pos("gemini-4-hydrogen-medium"));
        assert!(pos("gemini-4-hydrogen-medium") < pos("gemini-4-hydrogen-high"));
        assert!(pos("gemini-4-hydrogen-high") < pos("gemini-4-hydrogen-xhigh"));
        assert!(pos("gemini-4-hydrogen-xhigh") < pos("gemini-4-helium-low"));
        assert!(pos("gemini-4-helium-xhigh") < pos("gemini-4-carbon-low"));
        assert!(pos("gemini-4-carbon-high") < pos("gemini-4-neon-low"));
        assert!(pos("gemini-4-neon-xhigh") < pos("claude-sonnet-5-5-low"));
        assert!(pos("claude-sonnet-5-5-low") < pos("claude-sonnet-5-5-medium"));
        assert!(pos("claude-sonnet-5-5-medium") < pos("claude-sonnet-5-5-high"));
        assert!(pos("claude-sonnet-5-5-high") < pos("claude-opus-5-5-low"));
        assert!(pos("claude-opus-5-5-high") < pos("gemini-pro-orchestrator"));
        assert!(pos("gpt-4o-mini") < pos("gpt-4o"));
        assert!(pos("claude-3-5-haiku-latest") < pos("claude-sonnet-5-5-low"));
        assert!(pos("gemini-2.5-flash") < pos("gemini-2.5-pro"));
    }
}
