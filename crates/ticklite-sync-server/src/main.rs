use anyhow::{anyhow, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use ticklite_sync_server::{
    build_router, hash_password, is_valid_tenant_id, AppState, MultiTenantOptions,
    TenantAccountConfig, TenantsFileConfig,
};
use tokio::net::TcpListener;

fn parse_env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(default)
}

fn parse_env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(default)
}

fn read_password_from_stdin() -> Result<String> {
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .context("failed reading password from stdin")?;
    let trimmed = buf.trim_end_matches(&['\r', '\n'][..]).to_string();
    if trimmed.is_empty() {
        return Err(anyhow!("password from stdin is empty"));
    }
    Ok(trimmed)
}

fn get_flag_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).cloned();
        }
        if let Some(rest) = args[i].strip_prefix(&format!("{flag}=")) {
            return Some(rest.to_string());
        }
        i += 1;
    }
    None
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn load_tenants_file(path: &Path) -> Result<TenantsFileConfig> {
    if !path.is_file() {
        return Ok(TenantsFileConfig::default());
    }
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("failed reading tenants config {}", path.display()))?;
    let cfg: TenantsFileConfig = serde_json::from_str(&raw)
        .with_context(|| format!("invalid JSON in tenants config {}", path.display()))?;
    Ok(cfg)
}

fn save_tenants_file_atomic(path: &Path, cfg: &TenantsFileConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let json = serde_json::to_string_pretty(cfg)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, format!("{json}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o640));
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn run_hash_password(args: &[String]) -> Result<()> {
    let password = if has_flag(args, "--stdin") {
        read_password_from_stdin()?
    } else if let Some(pw) = args.iter().find(|a| !a.starts_with("--")) {
        if pw.is_empty() {
            return Err(anyhow!("password must not be empty"));
        }
        pw.clone()
    } else {
        return Err(anyhow!("usage: ticklite-sync-server hash-password (--stdin | <password>)"));
    };
    println!("{}", hash_password(&password));
    Ok(())
}

fn run_accounts_cli(args: &[String]) -> Result<()> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    let rest = if args.is_empty() { &[] } else { &args[1..] };
    let cfg_path = PathBuf::from(
        get_flag_value(rest, "--config")
            .unwrap_or_else(|| "/etc/ticklite/tenants.json".to_string()),
    );

    match sub {
        "init" => {
            let max_tenants = get_flag_value(rest, "--max-tenants")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(2)
                .clamp(1, 10);
            let global_quota_mb = get_flag_value(rest, "--global-quota-mb")
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&v| v > 0)
                .unwrap_or(1000);

            let mut cfg = load_tenants_file(&cfg_path)?;
            cfg.max_tenants = max_tenants;
            cfg.global_blob_quota_mb = global_quota_mb;
            if !cfg.accounts.iter().any(|a| a.id == "default") {
                cfg.accounts.insert(
                    0,
                    TenantAccountConfig {
                        id: "default".into(),
                        username: Some(
                            get_flag_value(rest, "--default-username")
                                .unwrap_or_else(|| "owner".to_string()),
                        ),
                        label: Some("Primary Account".into()),
                        password_hash: None,
                        token_sha256: None,
                        quota_mb: get_flag_value(rest, "--quota-mb")
                            .and_then(|s| s.parse::<u64>().ok())
                            .filter(|&v| v > 0),
                        enabled: true,
                    },
                );
            }
            save_tenants_file_atomic(&cfg_path, &cfg)?;
            println!(
                "Initialized {} (max_tenants={}, global_blob_quota_mb={}, accounts={})",
                cfg_path.display(),
                cfg.max_tenants,
                cfg.global_blob_quota_mb,
                cfg.accounts.len()
            );
            Ok(())
        }
        "list" => {
            let cfg = load_tenants_file(&cfg_path)?;
            println!(
                "config={} max_tenants={} global_blob_quota_mb={} count={}",
                cfg_path.display(),
                cfg.max_tenants,
                cfg.global_blob_quota_mb,
                cfg.accounts.len()
            );
            for a in &cfg.accounts {
                let auth_modes = match (
                    a.password_hash.as_deref().is_some_and(|s| !s.is_empty()),
                    a.token_sha256.as_deref().is_some_and(|s| !s.is_empty()),
                ) {
                    (true, true) => "password+token",
                    (true, false) => "password",
                    (false, true) => "token",
                    (false, false) => "env/none",
                };
                println!(
                    "  - id={} username={} enabled={} quota_mb={} auth={} label={}",
                    a.id,
                    a.username.as_deref().unwrap_or(&a.id),
                    a.enabled,
                    a.quota_mb
                        .map(|q| q.to_string())
                        .unwrap_or_else(|| "default".into()),
                    auth_modes,
                    a.label.as_deref().unwrap_or("")
                );
            }
            Ok(())
        }
        "add" => {
            let id = get_flag_value(rest, "--id")
                .ok_or_else(|| anyhow!("missing --id <tenant-id>"))?
                .trim()
                .to_ascii_lowercase();
            if !is_valid_tenant_id(&id) {
                return Err(anyhow!(
                    "invalid --id '{id}' (use 1..32 lowercase ASCII letters, digits, or '-')"
                ));
            }
            let username = get_flag_value(rest, "--username")
                .unwrap_or_else(|| id.clone())
                .trim()
                .to_string();
            if username.is_empty() {
                return Err(anyhow!("--username must not be empty"));
            }
            let label = get_flag_value(rest, "--label")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let quota_mb = get_flag_value(rest, "--quota-mb")
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&v| v > 0);
            let password_hash = if has_flag(rest, "--password-stdin") {
                Some(hash_password(&read_password_from_stdin()?))
            } else if let Some(pw) = get_flag_value(rest, "--password") {
                if pw.is_empty() {
                    return Err(anyhow!("--password must not be empty"));
                }
                Some(hash_password(&pw))
            } else {
                None
            };
            let token_sha256 = get_flag_value(rest, "--token-sha256")
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());

            let mut cfg = load_tenants_file(&cfg_path)?;
            if let Some(m) = get_flag_value(rest, "--max-tenants").and_then(|s| s.parse::<usize>().ok()) {
                cfg.max_tenants = m.clamp(1, 10);
            }
            if let Some(g) = get_flag_value(rest, "--global-quota-mb")
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&v| v > 0)
            {
                cfg.global_blob_quota_mb = g;
            }

            // Ensure unique username across distinct ids
            if cfg.accounts.iter().any(|a| {
                a.id != id
                    && a.username
                        .as_deref()
                        .unwrap_or(&a.id)
                        .eq_ignore_ascii_case(&username)
            }) {
                return Err(anyhow!("username '{username}' is already assigned to another account"));
            }

            if let Some(existing) = cfg.accounts.iter_mut().find(|a| a.id == id) {
                existing.username = Some(username.clone());
                if label.is_some() {
                    existing.label = label;
                }
                if password_hash.is_some() {
                    existing.password_hash = password_hash;
                }
                if token_sha256.is_some() {
                    existing.token_sha256 = token_sha256;
                }
                if quota_mb.is_some() {
                    existing.quota_mb = quota_mb;
                }
                existing.enabled = true;
                save_tenants_file_atomic(&cfg_path, &cfg)?;
                println!("Updated account id={id} username={username} in {}", cfg_path.display());
            } else {
                // Count implicit `default` slot even if not explicitly listed in JSON
                let has_default = cfg.accounts.iter().any(|a| a.id == "default");
                let effective_count = cfg.accounts.len() + if has_default || id == "default" { 0 } else { 1 };
                if effective_count >= cfg.max_tenants {
                    return Err(anyhow!(
                        "cannot add account '{id}': max_tenants={} reached (current slots: {})",
                        cfg.max_tenants,
                        effective_count
                    ));
                }
                cfg.accounts.push(TenantAccountConfig {
                    id: id.clone(),
                    username: Some(username.clone()),
                    label,
                    password_hash,
                    token_sha256,
                    quota_mb,
                    enabled: true,
                });
                save_tenants_file_atomic(&cfg_path, &cfg)?;
                println!(
                    "Added account id={id} username={username} (max_tenants={}) in {}",
                    cfg.max_tenants,
                    cfg_path.display()
                );
            }
            Ok(())
        }
        "passwd" => {
            let target = get_flag_value(rest, "--id")
                .or_else(|| get_flag_value(rest, "--username"))
                .ok_or_else(|| anyhow!("missing --id <tenant-id> or --username <name>"))?;
            let pw = if has_flag(rest, "--password-stdin") {
                read_password_from_stdin()?
            } else if let Some(p) = get_flag_value(rest, "--password") {
                p
            } else {
                return Err(anyhow!("provide --password-stdin or --password <value>"));
            };
            if pw.is_empty() {
                return Err(anyhow!("password must not be empty"));
            }
            let mut cfg = load_tenants_file(&cfg_path)?;
            let acc = cfg
                .accounts
                .iter_mut()
                .find(|a| {
                    a.id.eq_ignore_ascii_case(&target)
                        || a.username
                            .as_deref()
                            .unwrap_or(&a.id)
                            .eq_ignore_ascii_case(&target)
                })
                .ok_or_else(|| anyhow!("account '{target}' not found in {}", cfg_path.display()))?;
            acc.password_hash = Some(hash_password(&pw));
            let acc_id = acc.id.clone();
            let acc_user = acc.username.clone().unwrap_or_else(|| acc_id.clone());
            save_tenants_file_atomic(&cfg_path, &cfg)?;
            println!("Updated password for id={acc_id} username={acc_user}");
            Ok(())
        }
        "disable" | "enable" => {
            let target_enabled = sub == "enable";
            let target = get_flag_value(rest, "--id")
                .or_else(|| get_flag_value(rest, "--username"))
                .ok_or_else(|| anyhow!("missing --id <tenant-id> or --username <name>"))?;
            let mut cfg = load_tenants_file(&cfg_path)?;
            let acc = cfg
                .accounts
                .iter_mut()
                .find(|a| {
                    a.id.eq_ignore_ascii_case(&target)
                        || a.username
                            .as_deref()
                            .unwrap_or(&a.id)
                            .eq_ignore_ascii_case(&target)
                })
                .ok_or_else(|| anyhow!("account '{target}' not found in {}", cfg_path.display()))?;
            acc.enabled = target_enabled;
            let acc_id = acc.id.clone();
            save_tenants_file_atomic(&cfg_path, &cfg)?;
            println!("Set enabled={target_enabled} for id={acc_id}");
            Ok(())
        }
        _ => Err(anyhow!(
            "usage: ticklite-sync-server accounts <init|add|list|passwd|disable|enable> [--config <path>] ..."
        )),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first().map(String::as_str) {
        match first {
            "hash-password" => return run_hash_password(&args[1..]),
            "accounts" => return run_accounts_cli(&args[1..]),
            "--help" | "-h" | "help" => {
                println!(
                    "ticklite-sync-server\n\n\
                     Modes:\n\
                       (no args)                                Run HTTP sync server using env vars\n\
                       hash-password (--stdin | <password>)     Print PBKDF2-SHA256 hash\n\
                       accounts init|add|list|passwd|disable|enable [--config /etc/ticklite/tenants.json] ..."
                );
                return Ok(());
            }
            _ => {
                return Err(anyhow!("unknown command '{first}'; use --help"));
            }
        }
    }

    let bind = std::env::var("TICKLITE_BIND").unwrap_or_else(|_| "127.0.0.1:3202".to_string());
    let db_path = PathBuf::from(
        std::env::var("TICKLITE_DB_PATH").unwrap_or_else(|_| "./ticklite-sync.db".to_string()),
    );
    let blob_dir = PathBuf::from(
        std::env::var("TICKLITE_BLOB_DIR").unwrap_or_else(|_| "./ticklite-blobs".to_string()),
    );
    let token_sha256 = std::env::var("TICKLITE_TOKEN_SHA256")
        .ok()
        .filter(|s| !s.trim().is_empty());

    let default_tenants_root = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join("tenants");
    let tenants_root = std::env::var("TICKLITE_TENANTS_ROOT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or(default_tenants_root);
    let tenants_file = std::env::var("TICKLITE_TENANTS_FILE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let p = PathBuf::from("/etc/ticklite/tenants.json");
            if p.is_file() {
                Some(p)
            } else {
                None
            }
        });

    let max_tenants = parse_env_usize("TICKLITE_MAX_TENANTS", 2).clamp(1, 10);
    let max_open_dbs = parse_env_usize("TICKLITE_MAX_OPEN_DBS", 2).clamp(1, 4);
    let default_quota_mb = parse_env_u64("TICKLITE_BLOB_QUOTA_MB", 500);
    let global_quota_mb = parse_env_u64("TICKLITE_GLOBAL_BLOB_QUOTA_MB", 1000);

    let state = AppState::open_multi(MultiTenantOptions {
        default_db_path: db_path,
        default_blob_dir: blob_dir,
        default_token_sha256: token_sha256,
        tenants_root,
        tenants_file,
        max_tenants,
        max_open_dbs,
        default_quota_bytes: default_quota_mb * 1024 * 1024,
        global_blob_quota_bytes: global_quota_mb * 1024 * 1024,
    })?;
    let max_t = state.max_tenants;
    let max_d = state.max_open_dbs;
    let app = build_router(state);
    let listener = TcpListener::bind(&bind).await?;
    println!(
        "ticklite-sync-server listening on {bind} (max_tenants={max_t}, max_open_dbs={max_d}, global_quota_mb={global_quota_mb})"
    );
    axum::serve(listener, app).await?;
    Ok(())
}
