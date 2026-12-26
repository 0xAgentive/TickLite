use anyhow::{anyhow, Result};
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path as AxumPath, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use chrono::{Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use ticklite_sync_proto::{
    AccountLoginRequest, AccountLoginResponse, AccountMeResponse, AiWorkerHeartbeatReq,
    AiWorkerStatusResp, CreateRemoteAiJobReq, HealthResponse, HlcTimestamp, OpKind, PullResponse,
    PushRequest, PushResponse, RemoteAiJobCompleteReq, RemoteAiJobDto, RemoteAiJobProgressReq,
    RemoteAiJobProgressResp, SnapshotPushResponse, StatsReportRecord, SyncOp,
};
use tower_http::{compression::CompressionLayer, limit::RequestBodyLimitLayer};
use uuid::Uuid;

pub const PBKDF2_ITERATIONS: u32 = 100_000;
const LOGIN_RATE_LIMIT_MAX_FAILS: usize = 10;
const LOGIN_RATE_LIMIT_WINDOW_MS: i64 = 5 * 60 * 1000;
const IDLE_DB_EVICT_MS: i64 = 5 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantAccountConfig {
    pub id: String,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub password_hash: Option<String>,
    #[serde(default)]
    pub token_sha256: Option<String>,
    #[serde(default)]
    pub quota_mb: Option<u64>,
    #[serde(default = "default_true_bool")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantsFileConfig {
    #[serde(default = "default_max_tenants")]
    pub max_tenants: usize,
    #[serde(default = "default_global_blob_quota_mb")]
    pub global_blob_quota_mb: u64,
    #[serde(default)]
    pub accounts: Vec<TenantAccountConfig>,
}

fn default_max_tenants() -> usize {
    2
}

fn default_global_blob_quota_mb() -> u64 {
    1000
}

impl Default for TenantsFileConfig {
    fn default() -> Self {
        Self {
            max_tenants: default_max_tenants(),
            global_blob_quota_mb: default_global_blob_quota_mb(),
            accounts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TenantSpec {
    pub id: String,
    pub username: String,
    pub label: String,
    pub password_hash: Option<String>,
    pub static_token_sha256: Option<String>,
    pub db_path: PathBuf,
    pub blob_dir: PathBuf,
    pub snapshot_path: PathBuf,
    pub quota_bytes: u64,
    pub enabled: bool,
}

struct PooledConn {
    conn: Arc<Mutex<Connection>>,
    last_used_ms: i64,
}

struct AuthenticatedTenant {
    spec: TenantSpec,
    conn: Arc<Mutex<Connection>>,
    token_sha256: Option<String>,
    auth_kind: String, // "session" | "static_token" | "open"
}

struct TenantManagerInner {
    specs: HashMap<String, TenantSpec>,
    /// token_sha256 -> (tenant_id, is_static)
    token_index: HashMap<String, (String, bool)>,
    /// LRU cache of opened SQLite connections, bounded by `max_open_dbs`.
    pool: HashMap<String, PooledConn>,
    /// Normalized username -> recent failed login timestamps (ms)
    login_failures: HashMap<String, Vec<i64>>,
    open_mode_single_default: bool,
}

#[derive(Clone)]
pub struct AppState {
    inner: Arc<Mutex<TenantManagerInner>>,
    pub max_tenants: usize,
    pub max_open_dbs: usize,
    pub global_blob_quota_bytes: u64,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut k_pad = [0u8; BLOCK];
    if key.len() > BLOCK {
        let mut h = Sha256::new();
        h.update(key);
        let d = h.finalize();
        k_pad[..32].copy_from_slice(&d);
    } else {
        k_pad[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k_pad[i];
        opad[i] ^= k_pad[i];
    }
    let mut ih = Sha256::new();
    ih.update(ipad);
    ih.update(data);
    let inner = ih.finalize();

    let mut oh = Sha256::new();
    oh.update(opad);
    oh.update(inner);
    let out = oh.finalize();
    let mut res = [0u8; 32];
    res.copy_from_slice(&out);
    res
}

fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut salt_block = Vec::with_capacity(salt.len() + 4);
    salt_block.extend_from_slice(salt);
    salt_block.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(password, &salt_block);
    let mut t = u;
    for _ in 1..iterations.max(1) {
        u = hmac_sha256(password, &u);
        for (ti, ui) in t.iter_mut().zip(u.iter()) {
            *ti ^= *ui;
        }
    }
    t
}

/// Generates a standard `pbkdf2_sha256$<iters>$<salt_hex>$<dk_hex>` password hash.
pub fn hash_password(password: &str) -> String {
    let salt = *Uuid::new_v4().as_bytes();
    let dk = pbkdf2_hmac_sha256(password.as_bytes(), &salt, PBKDF2_ITERATIONS);
    format!(
        "pbkdf2_sha256${PBKDF2_ITERATIONS}${}${}",
        hex::encode(salt),
        hex::encode(dk)
    )
}

/// Constant-time password verification against a stored `pbkdf2_sha256$...` hash.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let mut parts = stored_hash.trim().split('$');
    let Some(algo) = parts.next() else { return false };
    let Some(iter_str) = parts.next() else { return false };
    let Some(salt_hex) = parts.next() else { return false };
    let Some(expected_hex) = parts.next() else { return false };
    if parts.next().is_some() || algo != "pbkdf2_sha256" {
        return false;
    }
    let Ok(iters) = iter_str.parse::<u32>() else { return false };
    if iters < 1_000 || iters > 2_000_000 {
        return false;
    }
    let Ok(salt) = hex::decode(salt_hex) else { return false };
    let Ok(expected_dk) = hex::decode(expected_hex) else { return false };
    if expected_dk.len() != 32 {
        return false;
    }
    let actual_dk = pbkdf2_hmac_sha256(password.as_bytes(), &salt, iters);
    constant_time_eq(&actual_dk, &expected_dk)
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn is_valid_tenant_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn open_and_init_tenant_db(spec: &TenantSpec) -> Result<Connection> {
    if let Some(p) = spec.db_path.parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p)?;
        }
    }
    std::fs::create_dir_all(&spec.blob_dir)?;
    let conn = Connection::open(&spec.db_path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -1000;
         PRAGMA mmap_size = 0;
         PRAGMA busy_timeout = 5000;
         CREATE TABLE IF NOT EXISTS server_ops (
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            op_id TEXT NOT NULL UNIQUE,
            hlc_wall_ms INTEGER NOT NULL,
            hlc_counter INTEGER NOT NULL,
            device_id TEXT NOT NULL,
            entity_type TEXT NOT NULL,
            entity_uid TEXT NOT NULL,
            op_kind TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            payload_enc_v1 TEXT
         );
         CREATE INDEX IF NOT EXISTS idx_server_ops_seq ON server_ops(seq);
         CREATE TABLE IF NOT EXISTS server_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS server_stats_reports (
            id TEXT PRIMARY KEY,
            period_key TEXT NOT NULL,
            scope TEXT NOT NULL,
            title TEXT NOT NULL,
            summary_json TEXT NOT NULL,
            markdown TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS server_shared_items (
            token TEXT PRIMARY KEY,
            item_uid TEXT NOT NULL,
            title TEXT NOT NULL,
            markdown TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            expires_at TEXT,
            revoked INTEGER NOT NULL DEFAULT 0
         );
         CREATE INDEX IF NOT EXISTS idx_shared_item_uid ON server_shared_items(item_uid);
         CREATE TABLE IF NOT EXISTS server_ai_workers (
            device_id TEXT PRIMARY KEY,
            device_name TEXT NOT NULL,
            provider_kind TEXT NOT NULL,
            model_id TEXT NOT NULL,
            models_json TEXT NOT NULL,
            last_seen_ms INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS server_ai_jobs (
            id TEXT PRIMARY KEY,
            requester_device_id TEXT NOT NULL,
            worker_device_id TEXT,
            status TEXT NOT NULL,
            payload_json TEXT NOT NULL,
            progress_json TEXT NOT NULL DEFAULT '[]',
            result_json TEXT,
            error TEXT,
            created_at_ms INTEGER NOT NULL,
            updated_at_ms INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_ai_jobs_status_created ON server_ai_jobs(status, created_at_ms);
         CREATE TABLE IF NOT EXISTS server_auth_tokens (
            token_sha256 TEXT PRIMARY KEY,
            device_id TEXT,
            device_name TEXT,
            created_at_ms INTEGER NOT NULL,
            last_used_ms INTEGER NOT NULL,
            revoked INTEGER NOT NULL DEFAULT 0
         );",
    )?;
    // Backwards-compatible migration for existing server_shared_items tables
    let _ = conn.execute(
        "ALTER TABLE server_shared_items ADD COLUMN attachments_json TEXT NOT NULL DEFAULT '[]'",
        [],
    );
    Ok(conn)
}

pub struct MultiTenantOptions {
    pub default_db_path: PathBuf,
    pub default_blob_dir: PathBuf,
    pub default_token_sha256: Option<String>,
    pub tenants_root: PathBuf,
    pub tenants_file: Option<PathBuf>,
    pub max_tenants: usize,
    pub max_open_dbs: usize,
    pub default_quota_bytes: u64,
    pub global_blob_quota_bytes: u64,
}

impl AppState {
    /// Backwards-compatible single-tenant constructor (used by unit tests & simple setups).
    pub fn open(db_path: PathBuf, blob_dir: PathBuf, token_sha256_hex: Option<String>) -> Result<Self> {
        let quota_mb: u64 = std::env::var("TICKLITE_BLOB_QUOTA_MB")
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&mb| mb > 0)
            .unwrap_or(500);
        Self::open_with_quota(db_path, blob_dir, token_sha256_hex, quota_mb * 1024 * 1024)
    }

    pub fn open_with_quota(
        db_path: PathBuf,
        blob_dir: PathBuf,
        token_sha256_hex: Option<String>,
        blob_quota_bytes: u64,
    ) -> Result<Self> {
        let tenants_root = db_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("tenants");
        Self::open_multi(MultiTenantOptions {
            default_db_path: db_path,
            default_blob_dir: blob_dir,
            default_token_sha256: token_sha256_hex,
            tenants_root,
            tenants_file: None,
            max_tenants: 2,
            max_open_dbs: 2,
            default_quota_bytes: blob_quota_bytes,
            global_blob_quota_bytes: blob_quota_bytes.saturating_mul(2),
        })
    }

    pub fn open_multi(opts: MultiTenantOptions) -> Result<Self> {
        let mut max_tenants = opts.max_tenants.clamp(1, 10);
        let max_open_dbs = opts.max_open_dbs.clamp(1, 4);
        let mut global_blob_quota_bytes = opts.global_blob_quota_bytes.max(opts.default_quota_bytes);

        let file_cfg: Option<TenantsFileConfig> = match opts.tenants_file.as_deref() {
            Some(p) if p.is_file() => {
                let raw = std::fs::read_to_string(p)?;
                let parsed: TenantsFileConfig = serde_json::from_str(&raw)?;
                if parsed.max_tenants >= 1 {
                    max_tenants = parsed.max_tenants.clamp(1, 10);
                }
                if parsed.global_blob_quota_mb >= 1 {
                    global_blob_quota_bytes = parsed.global_blob_quota_mb * 1024 * 1024;
                }
                Some(parsed)
            }
            _ => None,
        };

        let mut specs: HashMap<String, TenantSpec> = HashMap::new();
        let mut token_index: HashMap<String, (String, bool)> = HashMap::new();

        // Always mount legacy `default` paths first (100% owner data preservation).
        let default_snap = opts
            .default_blob_dir
            .parent()
            .unwrap_or(&opts.default_blob_dir)
            .join("latest_snapshot.json.gz");
        let default_spec = TenantSpec {
            id: "default".into(),
            username: "owner".into(),
            label: "Primary Account".into(),
            password_hash: None,
            static_token_sha256: opts
                .default_token_sha256
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase()),
            db_path: opts.default_db_path,
            blob_dir: opts.default_blob_dir,
            snapshot_path: default_snap,
            quota_bytes: opts.default_quota_bytes,
            enabled: true,
        };
        specs.insert("default".into(), default_spec);

        if let Some(cfg) = file_cfg {
            for acc in cfg.accounts {
                let clean_id = acc.id.trim().to_ascii_lowercase();
                if !is_valid_tenant_id(&clean_id) {
                    return Err(anyhow!("Invalid tenant id in tenants config: {}", acc.id));
                }
                let quota_bytes = acc
                    .quota_mb
                    .filter(|&m| m > 0)
                    .map(|m| m * 1024 * 1024)
                    .unwrap_or(opts.default_quota_bytes);
                let token_hash = acc
                    .token_sha256
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_ascii_lowercase());

                if clean_id == "default" {
                    if let Some(def) = specs.get_mut("default") {
                        if let Some(u) = acc.username.filter(|s| !s.trim().is_empty()) {
                            def.username = u.trim().to_string();
                        }
                        if let Some(l) = acc.label.filter(|s| !s.trim().is_empty()) {
                            def.label = l.trim().to_string();
                        }
                        if let Some(ph) = acc.password_hash.filter(|s| !s.trim().is_empty()) {
                            def.password_hash = Some(ph);
                        }
                        // Preserve env static token if present; otherwise take file token.
                        if def.static_token_sha256.is_none() {
                            def.static_token_sha256 = token_hash;
                        } else if let Some(extra_tok) = token_hash {
                            if def.static_token_sha256.as_deref() != Some(extra_tok.as_str()) {
                                token_index.insert(extra_tok, ("default".into(), true));
                            }
                        }
                        def.quota_bytes = quota_bytes;
                        def.enabled = acc.enabled;
                    }
                    continue;
                }

                if specs.len() >= max_tenants {
                    eprintln!(
                        "ticklite-sync-server: skipping tenant '{clean_id}' (exceeds max_tenants={max_tenants})"
                    );
                    continue;
                }
                let dir = opts.tenants_root.join(&clean_id);
                let spec = TenantSpec {
                    id: clean_id.clone(),
                    username: acc
                        .username
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| clean_id.clone()),
                    label: acc
                        .label
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| clean_id.clone()),
                    password_hash: acc.password_hash.filter(|s| !s.trim().is_empty()),
                    static_token_sha256: token_hash,
                    db_path: dir.join("sync.db"),
                    blob_dir: dir.join("blobs"),
                    snapshot_path: dir.join("latest_snapshot.json.gz"),
                    quota_bytes,
                    enabled: acc.enabled,
                };
                specs.insert(clean_id, spec);
            }
        }

        let has_any_credentials = specs.values().any(|s| {
            s.enabled && (s.static_token_sha256.is_some() || s.password_hash.is_some())
        });
        let open_mode_single_default = specs.len() == 1 && !has_any_credentials;

        // Preload static + active DB session tokens into lightweight in-memory map, keeping pool bounded.
        let mut pool: HashMap<String, PooledConn> = HashMap::new();
        let now_ms = Utc::now().timestamp_millis();
        for spec in specs.values() {
            if let Some(ref th) = spec.static_token_sha256 {
                token_index.insert(th.clone(), (spec.id.clone(), true));
            }
            let conn = open_and_init_tenant_db(spec)?;
            if let Ok(mut stmt) = conn.prepare(
                "SELECT token_sha256 FROM server_auth_tokens WHERE revoked = 0",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                    for row in rows.flatten() {
                        token_index.insert(row.to_ascii_lowercase(), (spec.id.clone(), false));
                    }
                }
            }
            if pool.len() < max_open_dbs {
                pool.insert(
                    spec.id.clone(),
                    PooledConn {
                        conn: Arc::new(Mutex::new(conn)),
                        last_used_ms: now_ms,
                    },
                );
            }
            // Otherwise `conn` is dropped immediately so RAM stays strictly within budget!
        }

        Ok(Self {
            inner: Arc::new(Mutex::new(TenantManagerInner {
                specs,
                token_index,
                pool,
                login_failures: HashMap::new(),
                open_mode_single_default,
            })),
            max_tenants,
            max_open_dbs,
            global_blob_quota_bytes,
        })
    }

    pub fn open_pool_len(&self) -> usize {
        self.inner.lock().map(|g| g.pool.len()).unwrap_or(0)
    }

    fn get_or_open_conn(
        guard: &mut TenantManagerInner,
        max_open_dbs: usize,
        tenant_id: &str,
    ) -> Result<(TenantSpec, Arc<Mutex<Connection>>), StatusCode> {
        let now_ms = Utc::now().timestamp_millis();
        let spec = guard
            .specs
            .get(tenant_id)
            .filter(|s| s.enabled)
            .cloned()
            .ok_or(StatusCode::UNAUTHORIZED)?;

        // Evict idle connections (> 5 min) if pool has spare entries
        guard.pool.retain(|id, entry| {
            id == tenant_id || (now_ms - entry.last_used_ms) <= IDLE_DB_EVICT_MS
        });

        if let Some(entry) = guard.pool.get_mut(tenant_id) {
            entry.last_used_ms = now_ms;
            return Ok((spec, Arc::clone(&entry.conn)));
        }

        // Enforce strict LRU bound
        while guard.pool.len() >= max_open_dbs {
            let lru_key = guard
                .pool
                .iter()
                .min_by_key(|(_, e)| e.last_used_ms)
                .map(|(k, _)| k.clone());
            if let Some(k) = lru_key {
                guard.pool.remove(&k);
            } else {
                break;
            }
        }

        let conn = open_and_init_tenant_db(&spec).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let arc = Arc::new(Mutex::new(conn));
        guard.pool.insert(
            tenant_id.to_string(),
            PooledConn {
                conn: Arc::clone(&arc),
                last_used_ms: now_ms,
            },
        );
        Ok((spec, arc))
    }

    fn authenticate(&self, headers: &HeaderMap) -> Result<AuthenticatedTenant, StatusCode> {
        let mut guard = self.inner.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        if guard.open_mode_single_default {
            let (spec, conn) = Self::get_or_open_conn(&mut guard, self.max_open_dbs, "default")?;
            return Ok(AuthenticatedTenant {
                spec,
                conn,
                token_sha256: None,
                auth_kind: "open".into(),
            });
        }
        let Some(auth) = headers.get(header::AUTHORIZATION) else {
            return Err(StatusCode::UNAUTHORIZED);
        };
        let Ok(auth_str) = auth.to_str() else {
            return Err(StatusCode::UNAUTHORIZED);
        };
        let Some(raw_token) = auth_str.strip_prefix("Bearer ") else {
            return Err(StatusCode::UNAUTHORIZED);
        };
        let token = raw_token.trim();
        if token.is_empty() {
            return Err(StatusCode::UNAUTHORIZED);
        }
        let actual_hex = sha256_hex(token.as_bytes());
        // Constant-time scan over token index (<= a few dozen entries for <=10 tenants)
        let mut matched: Option<(String, String, bool)> = None;
        for (stored_hex, (tid, is_static)) in &guard.token_index {
            if constant_time_eq(actual_hex.as_bytes(), stored_hex.as_bytes()) {
                matched = Some((stored_hex.clone(), tid.clone(), *is_static));
            }
        }
        let Some((matched_hex, tenant_id, is_static)) = matched else {
            return Err(StatusCode::UNAUTHORIZED);
        };
        let (spec, conn) = Self::get_or_open_conn(&mut guard, self.max_open_dbs, &tenant_id)?;
        Ok(AuthenticatedTenant {
            spec,
            conn,
            token_sha256: Some(matched_hex),
            auth_kind: if is_static {
                "static_token".into()
            } else {
                "session".into()
            },
        })
    }

    fn try_authenticate_optional(&self, headers: &HeaderMap) -> Option<AuthenticatedTenant> {
        if headers.get(header::AUTHORIZATION).is_none() {
            return None;
        }
        self.authenticate(headers).ok()
    }

    fn all_blob_dirs(&self) -> Vec<PathBuf> {
        self.inner
            .lock()
            .map(|g| g.specs.values().map(|s| s.blob_dir.clone()).collect())
            .unwrap_or_default()
    }

    fn total_global_blob_usage(&self) -> u64 {
        self.all_blob_dirs()
            .into_iter()
            .map(|dir| compute_blob_usage(&dir).0)
            .fold(0u64, |acc, v| acc.saturating_add(v))
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health_handler))
        .route("/v1/auth/login", post(auth_login_handler))
        .route("/v1/auth/me", get(auth_me_handler))
        .route("/v1/auth/logout", post(auth_logout_handler))
        .route("/v1/sync/push", post(push_handler))
        .route("/v1/sync/pull", get(pull_handler))
        .route("/v1/sync/snapshot", put(put_snapshot_handler).get(get_snapshot_handler))
        .route("/v1/stats/reports", put(put_stats_report_handler).get(get_stats_reports_handler))
        .route("/v1/blobs/quota", get(get_blob_quota_handler))
        .route(
            "/v1/blobs/{sha256}",
            put(put_blob_handler).get(get_blob_handler).delete(delete_blob_handler),
        )
        .route("/v1/share/items", post(create_share_handler).get(list_shares_handler))
        .route("/v1/share/items/{token}", delete(revoke_share_handler))
        .route("/s/{token_or_md}", get(get_public_share_handler))
        .route("/s/{token}/attachments/{att_id}", get(get_public_share_attachment_handler))
        .route("/v1/ai/worker/heartbeat", post(ai_worker_heartbeat_handler))
        .route("/v1/ai/worker/status", get(ai_worker_status_handler))
        .route("/v1/ai/jobs", post(create_ai_job_handler))
        .route("/v1/ai/jobs/claim", get(claim_ai_job_handler))
        .route("/v1/ai/jobs/{id}", get(get_ai_job_handler))
        .route("/v1/ai/jobs/{id}/progress", post(ai_job_progress_handler))
        .route("/v1/ai/jobs/{id}/complete", post(ai_job_complete_handler))
        .route("/v1/ai/jobs/{id}/cancel", post(ai_job_cancel_handler))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(RequestBodyLimitLayer::new(64 * 1024 * 1024))
        .layer(CompressionLayer::new())
        .with_state(state)
}

async fn health_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<HealthResponse>, StatusCode> {
    let active_tenants = state
        .inner
        .lock()
        .map(|g| g.specs.values().filter(|s| s.enabled).count())
        .unwrap_or(1);

    if let Some(tenant) = state.try_authenticate_optional(&headers) {
        let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let ops_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM server_ops", [], |r| r.get(0))
            .unwrap_or(0);
        let snap_seq: i64 = conn
            .query_row(
                "SELECT value FROM server_meta WHERE key = 'snapshot_seq'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let snap_bytes: u64 = conn
            .query_row(
                "SELECT value FROM server_meta WHERE key = 'snapshot_bytes'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let has_snapshot = tenant.spec.snapshot_path.exists() && snap_bytes > 0;
        return Ok(Json(HealthResponse {
            status: "ok".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            ops_count,
            has_snapshot,
            snapshot_seq: snap_seq,
            snapshot_bytes: snap_bytes,
            multi_tenant: true,
            max_tenants: state.max_tenants,
            active_tenants,
        }));
    }

    // Anonymous health check never leaks tenant ops_count or snapshot details.
    Ok(Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        ops_count: 0,
        has_snapshot: false,
        snapshot_seq: 0,
        snapshot_bytes: 0,
        multi_tenant: true,
        max_tenants: state.max_tenants,
        active_tenants,
    }))
}

async fn auth_login_handler(
    State(state): State<AppState>,
    Json(req): Json<AccountLoginRequest>,
) -> Result<Json<AccountLoginResponse>, StatusCode> {
    let user_norm = req.username.trim().to_ascii_lowercase();
    if user_norm.is_empty() || req.password.is_empty() {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let now_ms = Utc::now().timestamp_millis();

    let candidate: Option<TenantSpec> = {
        let mut guard = state.inner.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let fails = guard.login_failures.entry(user_norm.clone()).or_default();
        fails.retain(|&ts| (now_ms - ts) <= LOGIN_RATE_LIMIT_WINDOW_MS);
        if fails.len() >= LOGIN_RATE_LIMIT_MAX_FAILS {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
        guard
            .specs
            .values()
            .find(|s| s.enabled && s.username.eq_ignore_ascii_case(&user_norm))
            .cloned()
    };

    let pw_ok = candidate
        .as_ref()
        .and_then(|s| s.password_hash.as_deref())
        .map(|hash| verify_password(&req.password, hash))
        .unwrap_or(false);

    if !pw_ok {
        if let Ok(mut guard) = state.inner.lock() {
            let fails = guard.login_failures.entry(user_norm).or_default();
            fails.retain(|&ts| (now_ms - ts) <= LOGIN_RATE_LIMIT_WINDOW_MS);
            fails.push(now_ms);
        }
        return Err(StatusCode::UNAUTHORIZED);
    }

    let spec = candidate.ok_or(StatusCode::UNAUTHORIZED)?;
    let raw_token = format!("tlk_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let token_hash = sha256_hex(raw_token.as_bytes());

    let conn_arc = {
        let mut guard = state.inner.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        guard.login_failures.remove(&user_norm);
        let (_, conn) = AppState::get_or_open_conn(&mut guard, state.max_open_dbs, &spec.id)?;
        guard
            .token_index
            .insert(token_hash.clone(), (spec.id.clone(), false));
        conn
    };
    {
        let conn = conn_arc.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        conn.execute(
            "INSERT INTO server_auth_tokens(token_sha256, device_id, device_name, created_at_ms, last_used_ms, revoked)
             VALUES (?1, ?2, ?3, ?4, ?4, 0)",
            params![
                token_hash,
                req.device_id.as_deref().map(str::trim),
                req.device_name.as_deref().map(str::trim),
                now_ms
            ],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    Ok(Json(AccountLoginResponse {
        token: raw_token,
        tenant_id: spec.id,
        username: spec.username,
        label: spec.label,
        quota_bytes: spec.quota_bytes,
    }))
}

async fn auth_me_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<AccountMeResponse>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    Ok(Json(AccountMeResponse {
        tenant_id: tenant.spec.id,
        username: tenant.spec.username,
        label: tenant.spec.label,
        quota_bytes: tenant.spec.quota_bytes,
        auth_kind: tenant.auth_kind,
    }))
}

async fn auth_logout_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if tenant.auth_kind == "session" {
        if let Some(tok_hash) = tenant.token_sha256 {
            {
                let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
                let _ = conn.execute(
                    "UPDATE server_auth_tokens SET revoked = 1 WHERE token_sha256 = ?1",
                    [&tok_hash],
                );
            }
            if let Ok(mut guard) = state.inner.lock() {
                guard.token_index.remove(&tok_hash);
            }
        }
    }
    Ok(StatusCode::OK)
}

async fn push_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<PushRequest>,
) -> Result<Json<PushResponse>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let mut conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut accepted = 0usize;
    let mut deduped = 0usize;

    {
        let mut insert_stmt = tx
            .prepare_cached(
                "INSERT OR IGNORE INTO server_ops(
                    op_id, hlc_wall_ms, hlc_counter, device_id, entity_type, entity_uid, op_kind, payload_json, payload_enc_v1
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

        for op in req.ops {
            let kind_str = match op.op_kind {
                OpKind::Upsert => "upsert",
                OpKind::Delete => "delete",
                OpKind::Patch => "patch",
            };
            let payload_str =
                serde_json::to_string(&op.payload_json).map_err(|_| StatusCode::BAD_REQUEST)?;
            if op.entity_type == "stats_report" {
                if op.op_kind == OpKind::Delete {
                    let _ = tx.execute("DELETE FROM server_stats_reports WHERE id = ?1", [&op.entity_uid]);
                } else {
                    let id = op.payload_json.get("id").and_then(|v| v.as_str()).unwrap_or(&op.entity_uid);
                    let period_key = op.payload_json.get("period_key").and_then(|v| v.as_str()).unwrap_or("month");
                    let scope = op.payload_json.get("scope").and_then(|v| v.as_str()).unwrap_or("all");
                    let title = op.payload_json.get("title").and_then(|v| v.as_str()).unwrap_or("Statistics Report");
                    let summary_json = op.payload_json.get("summary_json").and_then(|v| v.as_str()).unwrap_or("{}");
                    let markdown = op.payload_json.get("markdown").and_then(|v| v.as_str()).unwrap_or("");
                    let created_at = op.payload_json.get("created_at").and_then(|v| v.as_str()).unwrap_or("");
                    let _ = tx.execute(
                        "INSERT INTO server_stats_reports(id, period_key, scope, title, summary_json, markdown, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT(id) DO UPDATE SET
                            period_key = excluded.period_key,
                            scope = excluded.scope,
                            title = excluded.title,
                            summary_json = excluded.summary_json,
                            markdown = excluded.markdown,
                            updated_at = excluded.updated_at",
                        params![id, period_key, scope, title, summary_json, markdown, created_at, created_at],
                    );
                }
            }
            let changed = insert_stmt
                .execute(params![
                    op.op_id,
                    op.hlc.wall_ms,
                    op.hlc.counter,
                    op.hlc.device_id,
                    op.entity_type,
                    op.entity_uid,
                    kind_str,
                    payload_str,
                    op.payload_enc_v1
                ])
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            if changed > 0 {
                accepted += 1;
            } else {
                deduped += 1;
            }
        }
    }

    let accepted_seq: i64 = tx
        .query_row("SELECT COALESCE(MAX(seq), 0) FROM server_ops", [], |r| r.get(0))
        .unwrap_or(0);
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(PushResponse {
        accepted_seq,
        accepted,
        deduped,
    }))
}

#[derive(Deserialize)]
struct PullQuery {
    since_seq: Option<i64>,
    limit: Option<i64>,
}

async fn pull_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PullQuery>,
) -> Result<Json<PullResponse>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let since_seq = q.since_seq.unwrap_or(0);
    let limit = q.limit.unwrap_or(200).clamp(1, 500);
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut stmt = conn
        .prepare(
            "SELECT seq, op_id, hlc_wall_ms, hlc_counter, device_id, entity_type, entity_uid, op_kind, payload_json, payload_enc_v1
             FROM server_ops WHERE seq > ?1 ORDER BY seq ASC LIMIT ?2",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let rows = stmt
        .query_map(params![since_seq, limit + 1], |r| {
            let seq: i64 = r.get(0)?;
            let kind_str: String = r.get(7)?;
            let op_kind = match kind_str.as_str() {
                "delete" => OpKind::Delete,
                "patch" => OpKind::Patch,
                _ => OpKind::Upsert,
            };
            let payload_raw: String = r.get(8)?;
            let payload_json = serde_json::from_str(&payload_raw).unwrap_or(serde_json::Value::Null);
            Ok((
                seq,
                SyncOp {
                    op_id: r.get(1)?,
                    hlc: HlcTimestamp::new(r.get(2)?, r.get(3)?, r.get::<_, String>(4)?),
                    entity_type: r.get(5)?,
                    entity_uid: r.get(6)?,
                    op_kind,
                    payload_json,
                    payload_enc_v1: r.get(9)?,
                },
            ))
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut all: Vec<(i64, SyncOp)> = rows
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let has_more = all.len() > limit as usize;
    if has_more {
        all.truncate(limit as usize);
    }
    let server_seq = all.last().map(|(s, _)| *s).unwrap_or(since_seq);
    let ops = all.into_iter().map(|(_, op)| op).collect();

    Ok(Json(PullResponse {
        server_seq,
        has_more,
        ops,
    }))
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Serialize)]
struct BlobQuotaResponse {
    used_bytes: u64,
    quota_bytes: u64,
    blob_count: usize,
    free_bytes: u64,
    percent_used: f64,
}

fn compute_blob_usage(blob_dir: &Path) -> (u64, usize) {
    let Ok(entries) = std::fs::read_dir(blob_dir) else {
        return (0, 0);
    };
    let mut total = 0u64;
    let mut count = 0usize;
    for ent in entries.flatten() {
        let p = ent.path();
        if p.is_file() {
            if let Ok(meta) = ent.metadata() {
                total = total.saturating_add(meta.len());
                count += 1;
            }
        }
    }
    (total, count)
}

async fn get_blob_quota_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<BlobQuotaResponse>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let (used_bytes, blob_count) = compute_blob_usage(&tenant.spec.blob_dir);
    let quota_bytes = tenant.spec.quota_bytes.max(1);
    let free_bytes = tenant.spec.quota_bytes.saturating_sub(used_bytes);
    let percent_used = ((used_bytes as f64 / quota_bytes as f64) * 1000.0).round() / 10.0;
    Ok(Json(BlobQuotaResponse {
        used_bytes,
        quota_bytes: tenant.spec.quota_bytes,
        blob_count,
        free_bytes,
        percent_used: percent_used.min(100.0),
    }))
}

async fn put_blob_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(sha256): AxumPath<String>,
    body: Bytes,
) -> Response {
    let Ok(tenant) = state.authenticate(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !is_valid_sha256_hex(&sha256) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let actual = sha256_hex(&body);
    if !actual.eq_ignore_ascii_case(&sha256) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let target = tenant.spec.blob_dir.join(sha256.to_lowercase());
    if !target.exists() {
        let (used, _) = compute_blob_usage(&tenant.spec.blob_dir);
        let next = used.saturating_add(body.len() as u64);
        if next > tenant.spec.quota_bytes {
            return (
                StatusCode::INSUFFICIENT_STORAGE,
                Json(serde_json::json!({
                    "error": "blob_quota_exceeded",
                    "scope": "tenant",
                    "used_bytes": used,
                    "incoming_bytes": body.len(),
                    "quota_bytes": tenant.spec.quota_bytes
                })),
            )
                .into_response();
        }
        let global_used = state.total_global_blob_usage();
        if global_used.saturating_add(body.len() as u64) > state.global_blob_quota_bytes {
            return (
                StatusCode::INSUFFICIENT_STORAGE,
                Json(serde_json::json!({
                    "error": "global_blob_quota_exceeded",
                    "scope": "global",
                    "used_bytes": global_used,
                    "incoming_bytes": body.len(),
                    "quota_bytes": state.global_blob_quota_bytes
                })),
            )
                .into_response();
        }
        if std::fs::write(target, &body).is_err() {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    StatusCode::CREATED.into_response()
}

async fn get_blob_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(sha256): AxumPath<String>,
) -> Result<Bytes, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if !is_valid_sha256_hex(&sha256) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let target = tenant.spec.blob_dir.join(sha256.to_lowercase());
    let data = std::fs::read(target).map_err(|_| StatusCode::NOT_FOUND)?;
    Ok(Bytes::from(data))
}

async fn delete_blob_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(sha256): AxumPath<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if !is_valid_sha256_hex(&sha256) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let target = tenant.spec.blob_dir.join(sha256.to_lowercase());
    let deleted = if target.is_file() {
        std::fs::remove_file(target).is_ok()
    } else {
        false
    };
    let (used_bytes, blob_count) = compute_blob_usage(&tenant.spec.blob_dir);
    Ok(Json(serde_json::json!({
        "deleted": deleted,
        "used_bytes": used_bytes,
        "blob_count": blob_count,
        "quota_bytes": tenant.spec.quota_bytes
    })))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SharedAttachmentMeta {
    id: String,
    sha256: String,
    file_name: String,
    #[serde(default)]
    file_type: String,
    #[serde(default)]
    size_bytes: u64,
}

#[derive(Deserialize)]
struct CreateShareReq {
    item_uid: String,
    title: String,
    markdown: String,
    ttl_days: Option<i64>,
    #[serde(default = "default_true_bool")]
    reuse_existing: bool,
    #[serde(default)]
    attachments: Vec<SharedAttachmentMeta>,
}

fn default_true_bool() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct ShareItemResp {
    token: String,
    item_uid: String,
    title: String,
    url_path: String,
    md_path: String,
    created_at: String,
    updated_at: String,
    expires_at: Option<String>,
}

fn is_share_token_valid(s: &str) -> bool {
    let n = s.len();
    n >= 16 && n <= 96 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

async fn create_share_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateShareReq>,
) -> Result<Json<ShareItemResp>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if req.item_uid.trim().is_empty() || req.markdown.is_empty() || req.markdown.len() > 2 * 1024 * 1024 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let now = Utc::now();
    let now_iso = now.to_rfc3339();
    let expires_at = req
        .ttl_days
        .filter(|&d| d > 0)
        .map(|d| (now + Duration::days(d.min(3650))).to_rfc3339());
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let existing_token: Option<(String, String)> = if req.reuse_existing {
        conn.query_row(
            "SELECT token, created_at FROM server_shared_items
             WHERE item_uid = ?1 AND revoked = 0 AND (expires_at IS NULL OR expires_at > ?2)
             ORDER BY updated_at DESC LIMIT 1",
            params![req.item_uid.trim(), now_iso],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    } else {
        None
    };

    let att_json = serde_json::to_string(&req.attachments).unwrap_or_else(|_| "[]".into());
    let (token, created_at) = if let Some((tok, cr)) = existing_token {
        conn.execute(
            "UPDATE server_shared_items SET title = ?2, markdown = ?3, updated_at = ?4, expires_at = ?5, attachments_json = ?6 WHERE token = ?1",
            params![tok, req.title.trim(), req.markdown, now_iso, expires_at, att_json],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        (tok, cr)
    } else {
        let tok = if tenant.spec.id == "default" {
            Uuid::new_v4().simple().to_string()
        } else {
            format!("{}_{}", tenant.spec.id, Uuid::new_v4().simple())
        };
        conn.execute(
            "INSERT INTO server_shared_items(token, item_uid, title, markdown, created_at, updated_at, expires_at, revoked, attachments_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, 0, ?7)",
            params![
                tok,
                req.item_uid.trim(),
                req.title.trim(),
                req.markdown,
                now_iso,
                expires_at,
                att_json
            ],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        (tok, now_iso.clone())
    };

    Ok(Json(ShareItemResp {
        url_path: format!("/s/{token}"),
        md_path: format!("/s/{token}.md"),
        token,
        item_uid: req.item_uid.trim().to_string(),
        title: req.title.trim().to_string(),
        created_at,
        updated_at: now_iso,
        expires_at,
    }))
}

async fn list_shares_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ShareItemResp>>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let now_iso = Utc::now().to_rfc3339();
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut stmt = conn
        .prepare(
            "SELECT token, item_uid, title, created_at, updated_at, expires_at
             FROM server_shared_items
             WHERE revoked = 0 AND (expires_at IS NULL OR expires_at > ?1)
             ORDER BY updated_at DESC LIMIT 200",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([now_iso], |r| {
            let tok: String = r.get(0)?;
            Ok(ShareItemResp {
                url_path: format!("/s/{tok}"),
                md_path: format!("/s/{tok}.md"),
                token: tok,
                item_uid: r.get(1)?,
                title: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
                expires_at: r.get(5)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

async fn revoke_share_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if !is_share_token_valid(&token) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let changed = conn
        .execute("UPDATE server_shared_items SET revoked = 1 WHERE token = ?1", [&token])
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(serde_json::json!({ "revoked": changed > 0 })))
}

async fn get_public_share_handler(
    State(state): State<AppState>,
    AxumPath(token_or_md): AxumPath<String>,
) -> Response {
    let (token, want_raw_md) = if let Some(stripped) = token_or_md.strip_suffix(".md") {
        (stripped, true)
    } else {
        (token_or_md.as_str(), false)
    };
    if !is_share_token_valid(token) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let target_tenant_id = if let Some((prefix, rest)) = token.split_once('_') {
        if is_valid_tenant_id(prefix) && !rest.is_empty() {
            prefix.to_string()
        } else {
            "default".to_string()
        }
    } else {
        "default".to_string()
    };

    let conn_arc = {
        let Ok(mut guard) = state.inner.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        match AppState::get_or_open_conn(&mut guard, state.max_open_dbs, &target_tenant_id) {
            Ok((_, c)) => c,
            Err(_) => {
                return (
                    StatusCode::NOT_FOUND,
                    [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                    "Shared note not found or expired",
                )
                    .into_response();
            }
        }
    };

    let now_iso = Utc::now().to_rfc3339();
    let row: Option<(String, String, String, Option<String>, String)> = {
        let Ok(conn) = conn_arc.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        conn.query_row(
            "SELECT title, markdown, updated_at, expires_at, COALESCE(attachments_json, '[]') FROM server_shared_items
             WHERE token = ?1 AND revoked = 0 AND (expires_at IS NULL OR expires_at > ?2)",
            params![token, now_iso],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .unwrap_or(None)
    };
    let Some((title, markdown, updated_at, _expires_at, attachments_json)) = row else {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "Shared note not found or expired",
        )
            .into_response();
    };
    if want_raw_md {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            markdown,
        )
            .into_response();
    }

    let atts: Vec<SharedAttachmentMeta> = serde_json::from_str(&attachments_json).unwrap_or_default();
    let html = render_public_share_html(token, &title, &markdown, &updated_at, &atts);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response()
}

fn guess_public_mime(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "pdf" => "application/pdf",
        "md" | "txt" => "text/plain; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn is_public_image(name: &str, file_type: &str) -> bool {
    if file_type.to_ascii_lowercase().starts_with("image/") {
        return true;
    }
    matches!(
        Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp")
    )
}

async fn get_public_share_attachment_handler(
    State(state): State<AppState>,
    AxumPath((token, att_id)): AxumPath<(String, String)>,
) -> Response {
    if !is_share_token_valid(&token) || att_id.trim().is_empty() || att_id.len() > 128 {
        return StatusCode::NOT_FOUND.into_response();
    }
    let target_tenant_id = if let Some((prefix, rest)) = token.split_once('_') {
        if is_valid_tenant_id(prefix) && !rest.is_empty() {
            prefix.to_string()
        } else {
            "default".to_string()
        }
    } else {
        "default".to_string()
    };
    let (spec, conn_arc) = {
        let Ok(mut guard) = state.inner.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        match AppState::get_or_open_conn(&mut guard, state.max_open_dbs, &target_tenant_id) {
            Ok(pair) => pair,
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        }
    };
    let now_iso = Utc::now().to_rfc3339();
    let att_json: Option<String> = {
        let Ok(conn) = conn_arc.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        };
        conn.query_row(
            "SELECT COALESCE(attachments_json, '[]') FROM server_shared_items
             WHERE token = ?1 AND revoked = 0 AND (expires_at IS NULL OR expires_at > ?2)",
            params![token, now_iso],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None)
    };
    let Some(att_json) = att_json else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let atts: Vec<SharedAttachmentMeta> = serde_json::from_str(&att_json).unwrap_or_default();
    let Some(meta) = atts.into_iter().find(|a| a.id == att_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !is_valid_sha256_hex(&meta.sha256) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let blob_path = spec.blob_dir.join(meta.sha256.to_ascii_lowercase());
    let Ok(bytes) = std::fs::read(&blob_path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let safe_name: String = meta
        .file_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .take(96)
        .collect();
    let disp_name = if safe_name.is_empty() { "attachment.bin" } else { safe_name.as_str() };
    let mime = guess_public_mime(&meta.file_name);
    let disp = if is_public_image(&meta.file_name, &meta.file_type) {
        format!("inline; filename=\"{disp_name}\"")
    } else {
        format!("attachment; filename=\"{disp_name}\"")
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::CONTENT_DISPOSITION, disp),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        bytes,
    )
        .into_response()
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn render_inline_md(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Inline `code`
        if chars[i] == '`' {
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == '`') {
                let code_str: String = chars[i + 1..i + 1 + rel].iter().collect();
                out.push_str(&format!("<code>{}</code>", escape_html(&code_str)));
                i += rel + 2;
                continue;
            }
        }
        // Bold **text**
        if i + 1 < chars.len() && chars[i] == '*' && chars[i + 1] == '*' {
            if let Some(rel) = (i + 2..chars.len().saturating_sub(1))
                .find(|&j| chars[j] == '*' && chars[j + 1] == '*')
            {
                let inner: String = chars[i + 2..rel].iter().collect();
                out.push_str(&format!("<strong>{}</strong>", escape_html(&inner)));
                i = rel + 2;
                continue;
            }
        }
        // Markdown link [label](https://...)
        if chars[i] == '[' {
            if let Some(close_br) = chars[i + 1..].iter().position(|&c| c == ']') {
                let after_br = i + 1 + close_br + 1;
                if after_br < chars.len() && chars[after_br] == '(' {
                    if let Some(close_par) = chars[after_br + 1..].iter().position(|&c| c == ')') {
                        let label: String = chars[i + 1..i + 1 + close_br].iter().collect();
                        let url: String = chars[after_br + 1..after_br + 1 + close_par].iter().collect();
                        let trimmed_url = url.trim();
                        if trimmed_url.starts_with("https://") || trimmed_url.starts_with("http://") {
                            let su = escape_html(trimmed_url);
                            let sl = escape_html(&label);
                            out.push_str(&format!("<a href=\"{su}\" target=\"_blank\" rel=\"noopener noreferrer\">{sl}</a>"));
                            i = after_br + 1 + close_par + 1;
                            continue;
                        }
                    }
                }
            }
        }
        // Bare URL
        let rest: String = chars[i..].iter().collect();
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | ')'))
                .unwrap_or(rest.len());
            let url = &rest[..end];
            let su = escape_html(url);
            out.push_str(&format!("<a href=\"{su}\" target=\"_blank\" rel=\"noopener noreferrer\">{su}</a>"));
            i += url.chars().count();
            continue;
        }
        match chars[i] {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

fn format_human_date(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso.trim())
        .map(|dt| dt.format("%d.%m.%Y %H:%M UTC").to_string())
        .unwrap_or_else(|_| iso.trim().to_string())
}

fn render_public_share_html(
    token: &str,
    title: &str,
    markdown: &str,
    updated_at: &str,
    attachments: &[SharedAttachmentMeta],
) -> String {
    let norm = markdown.replace("\r\n", "\n");
    let body_slice = if let Some(after) = norm.strip_prefix("---\n") {
        if let Some(end) = after.find("\n---\n") {
            &after[end + 5..]
        } else {
            norm.as_str()
        }
    } else {
        norm.as_str()
    };

    // Extract clean metadata pills from lines like "**Список:** foo"
    let mut meta_pills: Vec<String> = Vec::new();
    let mut body_html = String::new();
    let mut in_code = false;
    for line in body_slice.lines() {
        let tr = line.trim_end();
        if tr.trim_start().starts_with("```") {
            if in_code {
                body_html.push_str("</code></pre>");
                in_code = false;
            } else {
                body_html.push_str("<pre><code>");
                in_code = true;
            }
            continue;
        }
        if in_code {
            body_html.push_str(&escape_html(tr));
            body_html.push('\n');
            continue;
        }
        let t = tr.trim();
        if t.is_empty() {
            body_html.push_str("<div class=\"sp\"></div>");
            continue;
        }
        if let Some(kv) = t
            .strip_prefix("**")
            .and_then(|s| s.split_once(":** "))
        {
            let k = kv.0.trim();
            let v_raw = kv.1.trim();
            let v_fmt = if v_raw.contains('T') && (v_raw.ends_with('Z') || v_raw.contains('+')) {
                format_human_date(v_raw)
            } else {
                v_raw.to_string()
            };
            meta_pills.push(format!(
                "<span class=\"mpill\"><span class=\"mk\">{}</span> {}</span>",
                escape_html(k),
                escape_html(&v_fmt)
            ));
            continue;
        }
        if let Some(h) = t.strip_prefix("# ") {
            body_html.push_str(&format!("<h1>{}</h1>", render_inline_md(h)));
        } else if let Some(h) = t.strip_prefix("## ") {
            body_html.push_str(&format!("<h2>{}</h2>", render_inline_md(h)));
        } else if let Some(h) = t.strip_prefix("### ") {
            body_html.push_str(&format!("<h3>{}</h3>", render_inline_md(h)));
        } else if let Some(c) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")) {
            body_html.push_str(&format!(
                "<div class=\"chk done\"><span class=\"cbox on\">✓</span><span>{}</span></div>",
                render_inline_md(c)
            ));
        } else if let Some(c) = t.strip_prefix("- [ ] ") {
            body_html.push_str(&format!(
                "<div class=\"chk\"><span class=\"cbox\"></span><span>{}</span></div>",
                render_inline_md(c)
            ));
        } else if let Some(li) = t.strip_prefix("- ") {
            body_html.push_str(&format!("<div class=\"li\">• {}</div>", render_inline_md(li)));
        } else if let Some(qt) = t.strip_prefix("> ") {
            body_html.push_str(&format!("<blockquote>{}</blockquote>", render_inline_md(qt)));
        } else {
            body_html.push_str(&format!("<p>{}</p>", render_inline_md(tr)));
        }
    }
    if in_code {
        body_html.push_str("</code></pre>");
    }

    let safe_token = escape_html(token);
    let att_html = if attachments.is_empty() {
        String::new()
    } else {
        let mut cards = String::new();
        for att in attachments {
            let url = format!("/s/{}/attachments/{}", safe_token, escape_html(&att.id));
            let sname = escape_html(&att.file_name);
            let kb = (att.size_bytes as f64 / 1024.0).max(0.1);
            if is_public_image(&att.file_name, &att.file_type) {
                cards.push_str(&format!(
                    "<div class=\"acard\"><a class=\"aimg-link\" href=\"{url}\" target=\"_blank\" rel=\"noopener\"><img class=\"aimg\" src=\"{url}\" alt=\"{sname}\" loading=\"lazy\" /></a><div class=\"ameta\"><div class=\"aname\" title=\"{sname}\">{sname}</div><div class=\"asize\">{kb:.1} KB</div></div><a class=\"btn sm\" href=\"{url}\" download=\"{sname}\">Скачать</a></div>"
                ));
            } else {
                cards.push_str(&format!(
                    "<div class=\"acard\"><div class=\"abadge\">FILE</div><div class=\"ameta\"><div class=\"aname\" title=\"{sname}\">{sname}</div><div class=\"asize\">{kb:.1} KB</div></div><a class=\"btn sm\" href=\"{url}\" download=\"{sname}\">Скачать</a></div>"
                ));
            }
        }
        format!("<section class=\"atts\"><h2>Вложения ({})</h2><div class=\"agrid\">{cards}</div></section>", attachments.len())
    };

    let meta_html = if meta_pills.is_empty() {
        String::new()
    } else {
        format!("<div class=\"mpills\">{}</div>", meta_pills.join(""))
    };
    let safe_title = escape_html(title);
    let safe_updated = escape_html(&format_human_date(updated_at));
    let raw_json = serde_json::to_string(markdown)
        .unwrap_or_else(|_| "\"\"".into())
        .replace("</", "\\u003c/");

    format!(
        r#"<!doctype html>
<html lang="ru">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>{safe_title} — TickLite</title>
<style>
  :root {{ color-scheme: dark; }}
  * {{ box-sizing: border-box; }}
  body {{ margin:0; background:#070708; color:#fff; font-family:Inter,"Segoe UI Variable","Segoe UI",system-ui,sans-serif; line-height:1.58; padding:28px 14px; }}
  .wrap {{ max-width:820px; margin:0 auto; background:#121116; border:1px solid rgba(255,255,255,.10); border-radius:16px; padding:26px 28px; box-shadow:0 20px 54px rgba(0,0,0,.55); }}
  .top {{ display:flex; align-items:center; justify-content:space-between; gap:12px; flex-wrap:wrap; border-bottom:1px solid rgba(255,255,255,.08); padding-bottom:14px; margin-bottom:16px; }}
  .brand {{ display:inline-flex; align-items:center; gap:8px; font-weight:700; font-size:13.5px; color:#e0c2ff; }}
  .bdot {{ width:24px; height:24px; border-radius:7px; background:linear-gradient(135deg,#8a04ed,#412566); display:grid; place-items:center; color:#fff; font-size:13px; }}
  .acts {{ display:flex; gap:8px; }}
  .btn {{ background:#1a1922; color:#fff; border:1px solid rgba(255,255,255,.14); border-radius:8px; padding:6px 12px; font-size:12.5px; text-decoration:none; cursor:pointer; white-space:nowrap; }}
  .btn.sm {{ padding:5px 10px; font-size:12px; }}
  .btn:hover {{ border-color:rgba(199,139,255,.55); background:rgba(138,4,237,.2); }}
  .mpills {{ display:flex; flex-wrap:wrap; gap:6px; margin-bottom:16px; }}
  .mpill {{ font-size:12px; background:#0b0b0f; border:1px solid rgba(255,255,255,.10); border-radius:99px; padding:3px 10px; color:#e5e5ea; }}
  .mk {{ color:#a1a1aa; margin-right:4px; }}
  h1 {{ font-size:24px; margin:8px 0 12px; color:#fff; }}
  h2 {{ font-size:16px; margin:20px 0 10px; color:#e0c2ff; border-bottom:1px solid rgba(255,255,255,.07); padding-bottom:5px; }}
  h3 {{ font-size:14.5px; margin:14px 0 6px; color:#d4d4df; }}
  p {{ margin:6px 0; color:#e7e7ee; white-space:pre-wrap; word-break:break-word; }}
  a {{ color:#7dd3fc; text-decoration:none; }}
  a:hover {{ text-decoration:underline; }}
  code {{ background:#0b0b0f; border:1px solid rgba(255,255,255,.08); padding:1px 5px; border-radius:5px; font-family:"JetBrains Mono",Consolas,monospace; font-size:12.5px; color:#e0c2ff; }}
  .sp {{ height:8px; }}
  .chk {{ display:flex; align-items:flex-start; gap:9px; padding:5px 0; color:#e7e7ee; }}
  .chk.done {{ color:#8b8b9d; text-decoration:line-through; }}
  .cbox {{ width:16px; height:16px; border-radius:4px; border:1.5px solid rgba(255,255,255,.32); display:inline-grid; place-items:center; font-size:11px; flex-shrink:0; margin-top:3px; }}
  .cbox.on {{ background:#8b5cf6; border-color:#8b5cf6; color:#fff; }}
  .li {{ padding:2px 0 2px 10px; color:#dddde8; }}
  blockquote {{ margin:10px 0; padding:8px 12px; border-left:3px solid #8a04ed; background:#0d0d12; color:#c8c8d8; border-radius:0 8px 8px 0; }}
  pre {{ background:#0b0b0f; border:1px solid rgba(255,255,255,.08); border-radius:10px; padding:12px 14px; overflow-x:auto; }}
  pre code {{ border:none; background:transparent; padding:0; color:#e5e5ea; }}
  .atts {{ margin-top:22px; }}
  .agrid {{ display:grid; grid-template-columns:repeat(auto-fill,minmax(230px,1fr)); gap:10px; }}
  .acard {{ display:flex; align-items:center; gap:10px; padding:8px; border-radius:10px; background:#0d0d12; border:1px solid rgba(255,255,255,.09); overflow:hidden; }}
  .aimg-link {{ flex-shrink:0; }}
  .aimg {{ width:64px; height:48px; object-fit:cover; border-radius:7px; border:1px solid rgba(255,255,255,.10); display:block; }}
  .abadge {{ width:44px; height:44px; border-radius:8px; background:rgba(138,4,237,.18); color:#e0c2ff; display:grid; place-items:center; font-size:11px; font-weight:700; flex-shrink:0; }}
  .ameta {{ flex:1; min-width:0; overflow:hidden; }}
  .aname {{ font-size:12.5px; color:#fff; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }}
  .asize {{ font-size:11px; color:#8b8b9d; }}
  .foot {{ margin-top:24px; padding-top:12px; border-top:1px solid rgba(255,255,255,.07); font-size:11.5px; color:#8b8b9d; display:flex; justify-content:space-between; flex-wrap:wrap; gap:8px; }}
</style>
</head>
<body>
  <div class="wrap">
    <div class="top">
      <div class="brand"><span class="bdot">✓</span><span>TickLite</span></div>
      <div class="acts">
        <button class="btn" id="copyMdBtn" type="button">Копировать Markdown</button>
        <a class="btn" href="/s/{safe_token}.md" download="note.md">Скачать .md</a>
      </div>
    </div>
    {meta_html}
    {body_html}
    {att_html}
    <div class="foot"><span>Обновлено: {safe_updated}</span><span>Local-First · MIT</span></div>
  </div>
  <script type="application/json" id="raw-md">{raw_json}</script>
  <script>
    document.getElementById("copyMdBtn").addEventListener("click", async function() {{
      try {{
        var raw = JSON.parse(document.getElementById("raw-md").textContent || "\"\"");
        await navigator.clipboard.writeText(raw);
        this.textContent = "Скопировано!";
      }} catch (e) {{}}
    }});
  </script>
</body>
</html>"#
    )
}

async fn put_snapshot_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<SnapshotPushResponse>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if body.len() < 10 || body[0] != 0x1f || body[1] != 0x8b {
        return Err(StatusCode::BAD_REQUEST);
    }
    let sha_hex = sha256_hex(&body);
    let size_bytes = body.len() as u64;

    let snap_path = &tenant.spec.snapshot_path;
    let tmp_path = snap_path.with_extension("json.gz.tmp");
    std::fs::write(&tmp_path, &body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    std::fs::rename(&tmp_path, snap_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let max_seq: i64 = conn
        .query_row("SELECT COALESCE(MAX(seq), 0) FROM server_ops", [], |r| r.get(0))
        .unwrap_or(0);
    // BL-158: Store uploader's atomic base_seq (clamped <= max_seq); legacy clients without header fall back to max_seq.
    let snapshot_seq: i64 = headers
        .get("x-base-seq")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|&v| v >= 0)
        .map(|v| v.min(max_seq))
        .unwrap_or(max_seq);
    let device_id = headers
        .get("x-device-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown");
    for (k, v) in [
        ("snapshot_seq", snapshot_seq.to_string()),
        ("snapshot_sha256", sha_hex.clone()),
        ("snapshot_bytes", size_bytes.to_string()),
        ("snapshot_device_id", device_id.to_string()),
    ] {
        conn.execute(
            "INSERT INTO server_meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![k, v],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }

    Ok(Json(SnapshotPushResponse {
        snapshot_seq,
        size_bytes,
        sha256: sha_hex,
    }))
}

async fn get_snapshot_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, HeaderMap, Bytes), StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if !tenant.spec.snapshot_path.exists() {
        return Ok((StatusCode::NO_CONTENT, HeaderMap::new(), Bytes::new()));
    }
    let data = std::fs::read(&tenant.spec.snapshot_path).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let seq_str = conn
        .query_row("SELECT value FROM server_meta WHERE key = 'snapshot_seq'", [], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_else(|| "0".to_string());
    let sha_str = conn
        .query_row("SELECT value FROM server_meta WHERE key = 'snapshot_sha256'", [], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_default();

    let mut out_headers = HeaderMap::new();
    out_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/gzip"));
    if let Ok(v) = HeaderValue::from_str(&seq_str) {
        out_headers.insert("x-server-seq", v);
    }
    if let Ok(v) = HeaderValue::from_str(&sha_str) {
        out_headers.insert("x-snapshot-sha256", v);
    }
    Ok((StatusCode::OK, out_headers, Bytes::from(data)))
}

async fn put_stats_report_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut report): Json<StatsReportRecord>,
) -> Result<Json<StatsReportRecord>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    if report.id.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if report.updated_at.trim().is_empty() {
        report.updated_at = report.created_at.clone();
    }
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    conn.execute(
        "INSERT INTO server_stats_reports(id, period_key, scope, title, summary_json, markdown, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(id) DO UPDATE SET
            period_key = excluded.period_key,
            scope = excluded.scope,
            title = excluded.title,
            summary_json = excluded.summary_json,
            markdown = excluded.markdown,
            updated_at = excluded.updated_at",
        params![
            report.id,
            report.period_key,
            report.scope,
            report.title,
            report.summary_json,
            report.markdown,
            report.created_at,
            report.updated_at
        ],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(report))
}

async fn get_stats_reports_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<StatsReportRecord>>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, period_key, scope, title, summary_json, markdown, created_at, updated_at
             FROM server_stats_reports ORDER BY created_at DESC LIMIT 100",
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(StatsReportRecord {
                id: r.get(0)?,
                period_key: r.get(1)?,
                scope: r.get(2)?,
                title: r.get(3)?,
                summary_json: r.get(4)?,
                markdown: r.get(5)?,
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
            })
        })
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(rows))
}

const AI_WORKER_ONLINE_TTL_MS: i64 = 45_000;
const AI_JOB_RETENTION_MS: i64 = 86_400_000;
const AI_JOB_QUEUE_TIMEOUT_MS: i64 = 600_000;

fn row_to_remote_ai_job(
    id: String,
    requester_device_id: String,
    worker_device_id: Option<String>,
    status: String,
    payload_json: String,
    progress_json: String,
    result_json: Option<String>,
    error: Option<String>,
    created_at_ms: i64,
    updated_at_ms: i64,
) -> RemoteAiJobDto {
    let payload: serde_json::Value = serde_json::from_str(&payload_json).unwrap_or_default();
    let progress_lines: Vec<String> = serde_json::from_str(&progress_json).unwrap_or_default();
    RemoteAiJobDto {
        id,
        requester_device_id,
        worker_device_id,
        status,
        scope: payload.get("scope").and_then(|v| v.as_str()).unwrap_or("all").to_string(),
        scope_id: payload.get("scope_id").and_then(|v| v.as_str()).map(String::from),
        prompt: payload.get("prompt").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        model_id: payload.get("model_id").and_then(|v| v.as_str()).map(String::from),
        effort: payload.get("effort").and_then(|v| v.as_str()).map(String::from),
        exclude_protected: payload.get("exclude_protected").and_then(|v| v.as_bool()).unwrap_or(true),
        custom_system_prompt: payload.get("custom_system_prompt").and_then(|v| v.as_str()).map(String::from),
        context_fallback_json: payload.get("context_fallback_json").and_then(|v| v.as_str()).map(String::from),
        progress_lines,
        result_json,
        error,
        created_at_ms,
        updated_at_ms,
    }
}

async fn ai_worker_heartbeat_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let req: AiWorkerHeartbeatReq =
        serde_json::from_slice(&body).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    if req.device_id.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let now_ms = Utc::now().timestamp_millis();
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    conn.execute(
        "INSERT INTO server_ai_workers(device_id, device_name, provider_kind, model_id, models_json, last_seen_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(device_id) DO UPDATE SET
            device_name = excluded.device_name,
            provider_kind = excluded.provider_kind,
            model_id = excluded.model_id,
            models_json = excluded.models_json,
            last_seen_ms = excluded.last_seen_ms",
        params![
            req.device_id.trim(),
            req.device_name.trim(),
            req.provider_kind.trim(),
            req.model_id.trim(),
            req.models_json,
            now_ms
        ],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::OK)
}

async fn ai_worker_status_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<AiWorkerStatusResp>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let now_ms = Utc::now().timestamp_millis();
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let row = conn
        .query_row(
            "SELECT device_id, device_name, provider_kind, model_id, models_json, last_seen_ms
             FROM server_ai_workers ORDER BY last_seen_ms DESC LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(match row {
        Some((did, dname, pkind, mid, mjson, seen)) => AiWorkerStatusResp {
            online: (now_ms - seen) <= AI_WORKER_ONLINE_TTL_MS,
            device_id: Some(did),
            device_name: Some(dname),
            provider_kind: Some(pkind),
            model_id: Some(mid),
            models_json: Some(mjson),
            last_seen_ms: Some(seen),
        },
        None => AiWorkerStatusResp::default(),
    }))
}

async fn create_ai_job_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<RemoteAiJobDto>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let req: CreateRemoteAiJobReq =
        serde_json::from_slice(&body).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    if req.prompt.trim().is_empty() || req.requester_device_id.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let now_ms = Utc::now().timestamp_millis();
    let job_id = req
        .job_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 80)
        .map(String::from)
        .unwrap_or_else(|| format!("aijob_{}", Uuid::new_v4().simple()));
    let payload_val = serde_json::json!({
        "scope": req.scope,
        "scope_id": req.scope_id,
        "prompt": req.prompt,
        "model_id": req.model_id,
        "effort": req.effort,
        "exclude_protected": req.exclude_protected,
        "custom_system_prompt": req.custom_system_prompt,
        "context_fallback_json": req.context_fallback_json,
    });
    let payload_json = serde_json::to_string(&payload_val).map_err(|_| StatusCode::BAD_REQUEST)?;
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = conn.execute(
        "DELETE FROM server_ai_jobs WHERE created_at_ms < ?1",
        params![now_ms - AI_JOB_RETENTION_MS],
    );
    conn.execute(
        "INSERT INTO server_ai_jobs(id, requester_device_id, worker_device_id, status, payload_json, progress_json, result_json, error, created_at_ms, updated_at_ms)
         VALUES (?1, ?2, NULL, 'queued', ?3, '[]', NULL, NULL, ?4, ?4)",
        params![job_id, req.requester_device_id.trim(), payload_json, now_ms],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(row_to_remote_ai_job(
        job_id,
        req.requester_device_id.trim().to_string(),
        None,
        "queued".into(),
        payload_json,
        "[]".into(),
        None,
        None,
        now_ms,
        now_ms,
    )))
}

#[derive(Deserialize)]
struct ClaimAiJobQuery {
    worker_device_id: Option<String>,
}

async fn claim_ai_job_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ClaimAiJobQuery>,
) -> Result<Response, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let worker_id = q
        .worker_device_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("desktop-worker");
    let now_ms = Utc::now().timestamp_millis();
    let mut conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let tx = conn.transaction().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let _ = tx.execute(
        "UPDATE server_ai_jobs SET status = 'failed', error = 'Timed out waiting for desktop worker', updated_at_ms = ?1
         WHERE status = 'queued' AND created_at_ms < ?2",
        params![now_ms, now_ms - AI_JOB_QUEUE_TIMEOUT_MS],
    );
    let cand = tx
        .query_row(
            "SELECT id, requester_device_id, payload_json, progress_json, created_at_ms
             FROM server_ai_jobs WHERE status = 'queued' ORDER BY created_at_ms ASC LIMIT 1",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((id, req_dev, payload_json, progress_json, created_at_ms)) = cand else {
        let _ = tx.commit();
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let changed = tx
        .execute(
            "UPDATE server_ai_jobs SET status = 'running', worker_device_id = ?2, updated_at_ms = ?3
             WHERE id = ?1 AND status = 'queued'",
            params![id, worker_id, now_ms],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    tx.commit().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if changed == 0 {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let job = row_to_remote_ai_job(
        id,
        req_dev,
        Some(worker_id.to_string()),
        "running".into(),
        payload_json,
        progress_json,
        None,
        None,
        created_at_ms,
        now_ms,
    );
    Ok((StatusCode::OK, Json(job)).into_response())
}

async fn get_ai_job_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<RemoteAiJobDto>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let row = conn
        .query_row(
            "SELECT id, requester_device_id, worker_device_id, status, payload_json, progress_json, result_json, error, created_at_ms, updated_at_ms
             FROM server_ai_jobs WHERE id = ?1",
            [id.trim()],
            |r| {
                Ok(row_to_remote_ai_job(
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            },
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    row.map(Json).ok_or(StatusCode::NOT_FOUND)
}

async fn ai_job_progress_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Result<Json<RemoteAiJobProgressResp>, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let req: RemoteAiJobProgressReq =
        serde_json::from_slice(&body).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let now_ms = Utc::now().timestamp_millis();
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let row = conn
        .query_row(
            "SELECT status, progress_json FROM server_ai_jobs WHERE id = ?1",
            [id.trim()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some((status, prog_raw)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };
    if status == "cancelled" {
        return Ok(Json(RemoteAiJobProgressResp { cancelled: true }));
    }
    let mut lines: Vec<String> = serde_json::from_str(&prog_raw).unwrap_or_default();
    let line = req.line.trim();
    if !line.is_empty() {
        lines.push(line.chars().take(400).collect());
        if lines.len() > 60 {
            let drain = lines.len() - 60;
            lines.drain(0..drain);
        }
    }
    let updated_json = serde_json::to_string(&lines).unwrap_or_else(|_| "[]".into());
    conn.execute(
        "UPDATE server_ai_jobs SET progress_json = ?2, updated_at_ms = ?3 WHERE id = ?1",
        params![id.trim(), updated_json, now_ms],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(RemoteAiJobProgressResp { cancelled: false }))
}

async fn ai_job_complete_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
    body: Bytes,
) -> Result<StatusCode, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let req: RemoteAiJobCompleteReq =
        serde_json::from_slice(&body).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    let next_status = if req.status == "failed" { "failed" } else { "completed" };
    let now_ms = Utc::now().timestamp_millis();
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let existing: Option<String> = conn
        .query_row("SELECT status FROM server_ai_jobs WHERE id = ?1", [id.trim()], |r| r.get(0))
        .optional()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let Some(cur) = existing else {
        return Err(StatusCode::NOT_FOUND);
    };
    if cur != "cancelled" {
        conn.execute(
            "UPDATE server_ai_jobs SET status = ?2, result_json = ?3, error = ?4, updated_at_ms = ?5 WHERE id = ?1",
            params![id.trim(), next_status, req.result_json, req.error, now_ms],
        )
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    Ok(StatusCode::OK)
}

async fn ai_job_cancel_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Result<StatusCode, StatusCode> {
    let tenant = state.authenticate(&headers)?;
    let now_ms = Utc::now().timestamp_millis();
    let conn = tenant.conn.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    conn.execute(
        "UPDATE server_ai_jobs SET status = 'cancelled', updated_at_ms = ?2
         WHERE id = ?1 AND status IN ('queued', 'running')",
        params![id.trim(), now_ms],
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn two_devices_converge_via_sync_server() {
        let tmp = std::env::temp_dir().join(format!("ticklite_sync_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let state = AppState::open(tmp.join("server.db"), tmp.join("blobs"), None).unwrap();
        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let base = format!("http://{addr}");
        let mut pc = ticklite_core::Database::open_in_memory("windows-pc").unwrap();
        pc.ensure_default_inbox().unwrap();
        let created = pc
            .upsert_item(ticklite_core::db::UpsertItemInput {
                uid: None,
                kind: None,
                title: "Синхронизировать с Android".into(),
                desc: None,
                content: None,
                list_uid: "inbox".into(),
                section_uid: None,
                parent_uid: None,
                priority: Some("high".into()),
                pinned: None,
                tags: vec!["android".into()],
                start_at: None,
                due_at: None,
                all_day: None,
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();

        let r1 = ticklite_core::sync_client::run_sync_cycle(&mut pc, &base, "")
            .await
            .unwrap();
        assert_eq!(r1.pushed_ops, 1);

        let mut phone = ticklite_core::Database::open_in_memory("android-phone").unwrap();
        phone.ensure_default_inbox().unwrap();
        let r2 = ticklite_core::sync_client::run_sync_cycle(&mut phone, &base, "")
            .await
            .unwrap();
        assert_eq!(r2.pulled_ops, 1);
        assert_eq!(r2.applied_ops, 1);

        let fetched = phone.get_item_detail(&created.uid).unwrap().expect("synced item");
        assert_eq!(fetched.title, "Синхронизировать с Android");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn snapshot_roundtrip_and_auth_401() {
        let tmp = std::env::temp_dir().join(format!("ticklite_snap_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let token = "secret-test-token-123";
        let token_hash = sha256_hex(token.as_bytes());

        let state = AppState::open(tmp.join("server.db"), tmp.join("blobs"), Some(token_hash)).unwrap();
        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = reqwest::Client::new();
        let base = format!("http://{addr}");

        let unauth_get = client.get(format!("{base}/v1/sync/snapshot")).send().await.unwrap();
        assert_eq!(unauth_get.status(), reqwest::StatusCode::UNAUTHORIZED);
        let unauth_put = client
            .put(format!("{base}/v1/sync/snapshot"))
            .body(vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 0, 0])
            .send()
            .await
            .unwrap();
        assert_eq!(unauth_put.status(), reqwest::StatusCode::UNAUTHORIZED);

        // Anonymous health hides tenant internals
        let anon_health: HealthResponse = client
            .get(format!("{base}/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(!anon_health.has_snapshot);
        assert_eq!(anon_health.ops_count, 0);
        assert!(anon_health.multi_tenant);

        let empty_get = client
            .get(format!("{base}/v1/sync/snapshot"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(empty_get.status(), reqwest::StatusCode::NO_CONTENT);

        let mut fake_gz = vec![0x1f, 0x8b, 0x08, 0x00, 0x01, 0x02, 0x03, 0x04];
        fake_gz.resize(2_600_000, 0xAA);
        let put_res = client
            .put(format!("{base}/v1/sync/snapshot"))
            .bearer_auth(token)
            .body(fake_gz.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(put_res.status(), reqwest::StatusCode::OK);

        let auth_health: HealthResponse = client
            .get(format!("{base}/health"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(auth_health.has_snapshot);
        assert_eq!(auth_health.snapshot_bytes, fake_gz.len() as u64);

        let get_res = client
            .get(format!("{base}/v1/sync/snapshot"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(get_res.status(), reqwest::StatusCode::OK);
        assert_eq!(get_res.bytes().await.unwrap().as_ref(), fake_gz.as_slice());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn multi_account_login_and_strict_isolation() {
        let tmp = std::env::temp_dir().join(format!("ticklite_multi_acc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let cfg = TenantsFileConfig {
            max_tenants: 2,
            global_blob_quota_mb: 100,
            accounts: vec![
                TenantAccountConfig {
                    id: "default".into(),
                    username: Some("alice".into()),
                    label: Some("Alice Pair".into()),
                    password_hash: Some(hash_password("AlicePass!2026")),
                    token_sha256: Some(sha256_hex(b"legacy-alice-static")),
                    quota_mb: Some(50),
                    enabled: true,
                },
                TenantAccountConfig {
                    id: "pair-bob".into(),
                    username: Some("bob".into()),
                    label: Some("Bob Pair".into()),
                    password_hash: Some(hash_password("BobPass!2026")),
                    token_sha256: None,
                    quota_mb: Some(50),
                    enabled: true,
                },
            ],
        };
        let cfg_path = tmp.join("tenants.json");
        std::fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();

        let state = AppState::open_multi(MultiTenantOptions {
            default_db_path: tmp.join("sync.db"),
            default_blob_dir: tmp.join("blobs"),
            default_token_sha256: Some(sha256_hex(b"legacy-alice-static")),
            tenants_root: tmp.join("tenants"),
            tenants_file: Some(cfg_path),
            max_tenants: 2,
            max_open_dbs: 2,
            default_quota_bytes: 50 * 1024 * 1024,
            global_blob_quota_bytes: 100 * 1024 * 1024,
        })
        .unwrap();

        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        // Wrong password -> 401
        let bad = client
            .post(format!("{base}/v1/auth/login"))
            .json(&serde_json::json!({"username":"bob","password":"wrong"}))
            .send()
            .await
            .unwrap();
        assert_eq!(bad.status(), reqwest::StatusCode::UNAUTHORIZED);

        // Login Alice and Bob with distinct credentials
        let alice: AccountLoginResponse = client
            .post(format!("{base}/v1/auth/login"))
            .json(&serde_json::json!({"username":"alice","password":"AlicePass!2026"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let bob: AccountLoginResponse = client
            .post(format!("{base}/v1/auth/login"))
            .json(&serde_json::json!({"username":"bob","password":"BobPass!2026"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_ne!(alice.token, bob.token);
        assert_eq!(alice.tenant_id, "default");
        assert_eq!(bob.tenant_id, "pair-bob");

        // Push Alice task, confirm Bob cannot see it
        let mut alice_db = ticklite_core::Database::open_in_memory("alice-pc").unwrap();
        alice_db.ensure_default_inbox().unwrap();
        alice_db
            .upsert_item(ticklite_core::db::UpsertItemInput {
                uid: Some("alice-secret-1".into()),
                kind: None,
                title: "Alice Private Task".into(),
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
                timezone: None,
                repeat_rrule: None,
                reminders: None,
            })
            .unwrap();
        ticklite_core::sync_client::run_sync_cycle(&mut alice_db, &base, &alice.token)
            .await
            .unwrap();

        let mut bob_db = ticklite_core::Database::open_in_memory("bob-pc").unwrap();
        bob_db.ensure_default_inbox().unwrap();
        let bob_pull = ticklite_core::sync_client::run_sync_cycle(&mut bob_db, &base, &bob.token)
            .await
            .unwrap();
        assert_eq!(bob_pull.pulled_ops, 0);

        // AI job isolation: Alice queues job -> Bob worker MUST get 204
        let job: RemoteAiJobDto = client
            .post(format!("{base}/v1/ai/jobs"))
            .bearer_auth(&alice.token)
            .json(&serde_json::json!({
                "requester_device_id": "alice-phone",
                "scope": "today",
                "prompt": "Plan Alice day"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let bob_claim = client
            .get(format!("{base}/v1/ai/jobs/claim?worker_device_id=bob-pc"))
            .bearer_auth(&bob.token)
            .send()
            .await
            .unwrap();
        assert_eq!(bob_claim.status(), reqwest::StatusCode::NO_CONTENT);
        let alice_claim = client
            .get(format!("{base}/v1/ai/jobs/claim?worker_device_id=alice-pc"))
            .bearer_auth(&alice.token)
            .send()
            .await
            .unwrap();
        assert_eq!(alice_claim.status(), reqwest::StatusCode::OK);
        let claimed: RemoteAiJobDto = alice_claim.json().await.unwrap();
        assert_eq!(claimed.id, job.id);

        // Share token prefix isolation
        let bob_share: ShareItemResp = client
            .post(format!("{base}/v1/share/items"))
            .bearer_auth(&bob.token)
            .json(&serde_json::json!({
                "item_uid": "b1",
                "title": "Bob Note",
                "markdown": "# Hello Bob"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(bob_share.token.starts_with("pair-bob_"));
        let pub_md = client
            .get(format!("{base}{}", bob_share.md_path))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(pub_md, "# Hello Bob");

        // Logout revokes session token immediately
        client
            .post(format!("{base}/v1/auth/logout"))
            .bearer_auth(&bob.token)
            .send()
            .await
            .unwrap();
        let after_logout = client
            .get(format!("{base}/v1/auth/me"))
            .bearer_auth(&bob.token)
            .send()
            .await
            .unwrap();
        assert_eq!(after_logout.status(), reqwest::StatusCode::UNAUTHORIZED);

        // Rate limiter triggers 429 after 10 bad attempts
        for _ in 0..10 {
            let _ = client
                .post(format!("{base}/v1/auth/login"))
                .json(&serde_json::json!({"username":"alice","password":"nope"}))
                .send()
                .await
                .unwrap();
        }
        let rate_limited = client
            .post(format!("{base}/v1/auth/login"))
            .json(&serde_json::json!({"username":"alice","password":"nope"}))
            .send()
            .await
            .unwrap();
        assert_eq!(rate_limited.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);

        // Legacy static token still works
        let legacy_me: AccountMeResponse = client
            .get(format!("{base}/v1/auth/me"))
            .bearer_auth("legacy-alice-static")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(legacy_me.tenant_id, "default");
        assert_eq!(legacy_me.auth_kind, "static_token");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn lru_pool_eviction_and_quota_enforcement() {
        let tmp = std::env::temp_dir().join(format!("ticklite_lru_quota_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let cfg = TenantsFileConfig {
            max_tenants: 3,
            global_blob_quota_mb: 1,
            accounts: vec![
                TenantAccountConfig {
                    id: "default".into(),
                    username: Some("u1".into()),
                    label: None,
                    password_hash: None,
                    token_sha256: Some(sha256_hex(b"tok1")),
                    quota_mb: Some(1),
                    enabled: true,
                },
                TenantAccountConfig {
                    id: "u2".into(),
                    username: Some("u2".into()),
                    label: None,
                    password_hash: None,
                    token_sha256: Some(sha256_hex(b"tok2")),
                    quota_mb: Some(1),
                    enabled: true,
                },
                TenantAccountConfig {
                    id: "u3".into(),
                    username: Some("u3".into()),
                    label: None,
                    password_hash: None,
                    token_sha256: Some(sha256_hex(b"tok3")),
                    quota_mb: Some(1),
                    enabled: true,
                },
            ],
        };
        let cfg_path = tmp.join("tenants.json");
        std::fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();

        let state = AppState::open_multi(MultiTenantOptions {
            default_db_path: tmp.join("sync.db"),
            default_blob_dir: tmp.join("blobs"),
            default_token_sha256: Some(sha256_hex(b"tok1")),
            tenants_root: tmp.join("tenants"),
            tenants_file: Some(cfg_path),
            max_tenants: 3,
            max_open_dbs: 2,
            default_quota_bytes: 1024 * 1024,
            global_blob_quota_bytes: 1024 * 1024,
        })
        .unwrap();
        let state_check = state.clone();
        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        for tok in ["tok1", "tok2", "tok3"] {
            let r = client.get(format!("{base}/v1/sync/pull")).bearer_auth(tok).send().await.unwrap();
            assert_eq!(r.status(), reqwest::StatusCode::OK);
            assert!(state_check.open_pool_len() <= 2);
        }

        // Fill 700 KB on u1, then try 500 KB on u2 -> global quota (1 MB) returns 507
        let b1 = vec![1u8; 700 * 1024];
        let s1 = sha256_hex(&b1);
        let r1 = client.put(format!("{base}/v1/blobs/{s1}")).bearer_auth("tok1").body(b1).send().await.unwrap();
        assert_eq!(r1.status(), reqwest::StatusCode::CREATED);

        let b2 = vec![2u8; 500 * 1024];
        let s2 = sha256_hex(&b2);
        let r2 = client.put(format!("{base}/v1/blobs/{s2}")).bearer_auth("tok2").body(b2).send().await.unwrap();
        assert_eq!(r2.status(), reqwest::StatusCode::INSUFFICIENT_STORAGE);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn test_agent_run_multi_tenant_isolation() {
        let tmp = std::env::temp_dir().join(format!("ticklite_ar_iso_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let cfg = TenantsFileConfig {
            max_tenants: 2,
            global_blob_quota_mb: 10,
            accounts: vec![
                TenantAccountConfig {
                    id: "default".into(),
                    username: Some("alice".into()),
                    label: None,
                    password_hash: None,
                    token_sha256: Some(sha256_hex(b"alice-tok")),
                    quota_mb: Some(5),
                    enabled: true,
                },
                TenantAccountConfig {
                    id: "bob".into(),
                    username: Some("bob".into()),
                    label: None,
                    password_hash: None,
                    token_sha256: Some(sha256_hex(b"bob-tok")),
                    quota_mb: Some(5),
                    enabled: true,
                },
            ],
        };
        let cfg_path = tmp.join("tenants.json");
        std::fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();

        let state = AppState::open_multi(MultiTenantOptions {
            default_db_path: tmp.join("sync.db"),
            default_blob_dir: tmp.join("blobs"),
            default_token_sha256: Some(sha256_hex(b"alice-tok")),
            tenants_root: tmp.join("tenants"),
            tenants_file: Some(cfg_path),
            max_tenants: 2,
            max_open_dbs: 2,
            default_quota_bytes: 5 * 1024 * 1024,
            global_blob_quota_bytes: 10 * 1024 * 1024,
        })
        .unwrap();
        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let base = format!("http://{addr}");

        let mut alice_phone = ticklite_core::Database::open_in_memory("alice-phone").unwrap();
        alice_phone.ensure_default_inbox().unwrap();
        let cs = ticklite_core::AiChangeSetDto {
            summary: "Alice confidential AI proposal".into(),
            ops: vec![],
            ..Default::default()
        };
        let diff = ticklite_core::ai::preview_changeset(&alice_phone, &cs).unwrap();
        ticklite_core::ai::record_proposed_agent_run(
            &mut alice_phone,
            "alice_run_1",
            "desktop_relay",
            "gemini-4-neon-low",
            None,
            "today",
            None,
            "Organize Alice private tasks",
            &cs,
            &diff,
            321,
            Some("alice-phone"),
        )
        .unwrap();
        ticklite_core::sync_client::run_sync_cycle(&mut alice_phone, &base, "alice-tok")
            .await
            .unwrap();

        // Alice's desktop sees alice_run_1
        let mut alice_pc = ticklite_core::Database::open_in_memory("alice-pc").unwrap();
        alice_pc.ensure_default_inbox().unwrap();
        ticklite_core::sync_client::run_sync_cycle(&mut alice_pc, &base, "alice-tok")
            .await
            .unwrap();
        let alice_runs = ticklite_core::ai::list_agent_runs(&alice_pc, 20).unwrap();
        assert_eq!(alice_runs.len(), 1);
        assert_eq!(alice_runs[0].id, "alice_run_1");
        assert_eq!(alice_runs[0].source_device.as_deref(), Some("alice-phone"));

        // Bob's desktop MUST NOT see Alice's agent_run
        let mut bob_pc = ticklite_core::Database::open_in_memory("bob-pc").unwrap();
        bob_pc.ensure_default_inbox().unwrap();
        ticklite_core::sync_client::run_sync_cycle(&mut bob_pc, &base, "bob-tok")
            .await
            .unwrap();
        let bob_runs = ticklite_core::ai::list_agent_runs(&bob_pc, 20).unwrap();
        assert!(bob_runs.is_empty(), "Bob must never receive Alice agent_runs");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn test_public_share_renders_markdown_and_scoped_attachments() {
        let tmp = std::env::temp_dir().join(format!("ticklite_share_att_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let state = AppState::open(
            tmp.join("sync.db"),
            tmp.join("blobs"),
            Some(sha256_hex(b"share-tok")),
        )
        .unwrap();
        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let base = format!("http://{addr}");
        let client = reqwest::Client::new();

        let allowed_bytes = b"hello-shared-pdf-bytes".to_vec();
        let allowed_sha = sha256_hex(&allowed_bytes);
        let put_ok = client
            .put(format!("{base}/v1/blobs/{allowed_sha}"))
            .bearer_auth("share-tok")
            .body(allowed_bytes.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(put_ok.status(), reqwest::StatusCode::CREATED);

        let secret_bytes = b"secret-other-note-bytes".to_vec();
        let secret_sha = sha256_hex(&secret_bytes);
        let put_sec = client
            .put(format!("{base}/v1/blobs/{secret_sha}"))
            .bearer_auth("share-tok")
            .body(secret_bytes)
            .send()
            .await
            .unwrap();
        assert_eq!(put_sec.status(), reqwest::StatusCode::CREATED);

        let share: ShareItemResp = client
            .post(format!("{base}/v1/share/items"))
            .bearer_auth("share-tok")
            .json(&serde_json::json!({
                "item_uid": "note-1",
                "title": "Demo Share",
                "markdown": "# Demo\n**List:** Product\nVisit [Docs](https://example.org/docs) and <script>alert(1)</script>",
                "attachments": [{
                    "id": "att-1",
                    "sha256": allowed_sha,
                    "file_name": "report.pdf",
                    "file_type": "application/pdf",
                    "size_bytes": allowed_bytes.len()
                }]
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let html = client
            .get(format!("{base}{}", share.url_path))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(html.contains("mpill"), "metadata pill rendered");
        assert!(html.contains("href=\"https://example.org/docs\""), "link rendered");
        assert!(!html.contains("<script>alert(1)</script>"), "XSS escaped");
        assert!(html.contains("report.pdf"), "attachment card rendered");

        // Scoped attachment allowed
        let dl = client
            .get(format!("{base}/s/{}/attachments/att-1", share.token))
            .send()
            .await
            .unwrap();
        assert_eq!(dl.status(), reqwest::StatusCode::OK);
        assert_eq!(dl.bytes().await.unwrap().as_ref(), allowed_bytes.as_slice());

        // Non-shared attachment denied (404)
        let denied = client
            .get(format!("{base}/s/{}/attachments/att-other", share.token))
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), reqwest::StatusCode::NOT_FOUND);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn bl158_snapshot_base_seq_prevents_boundary_skip() {
        let tmp = std::env::temp_dir().join(format!("ticklite_bl158_{}", uuid::Uuid::now_v7().simple()));
        std::fs::create_dir_all(&tmp).unwrap();

        let state = AppState::open(
            tmp.join("sync.db"),
            tmp.join("blobs"),
            Some(sha256_hex(b"tok-158")),
        )
        .unwrap();
        let app = build_router(state);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let base = format!("http://{addr}");

        // Device A creates task 1 and syncs (server seq = 1)
        let mut dev_a = ticklite_core::Database::open_in_memory("dev-a").unwrap();
        dev_a.ensure_default_inbox().unwrap();
        dev_a.upsert_item(ticklite_core::db::UpsertItemInput {
            uid: Some("t-base".into()),
            kind: Some("task".into()),
            title: "Base task".into(),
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
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        ticklite_core::sync_client::run_sync_cycle(&mut dev_a, &base, "tok-158")
            .await
            .unwrap();

        // Snapshot exported on A at base_seq = 1 BEFORE B pushes task 2
        let (snap_bytes, snap_stats, base_seq) = dev_a.export_sync_snapshot_gz_with_seq().unwrap();
        assert!(base_seq >= 1);
        assert_eq!(snap_stats.server_seq, base_seq);

        // Device B pushes concurrent op "t-tail" advancing server max_seq > base_seq
        let mut dev_b = ticklite_core::Database::open_in_memory("dev-b").unwrap();
        dev_b.ensure_default_inbox().unwrap();
        dev_b.upsert_item(ticklite_core::db::UpsertItemInput {
            uid: Some("t-tail".into()),
            kind: Some("task".into()),
            title: "Concurrent tail task".into(),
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
            timezone: None,
            repeat_rrule: None,
            reminders: None,
        })
        .unwrap();
        ticklite_core::sync_client::run_sync_cycle(&mut dev_b, &base, "tok-158")
            .await
            .unwrap();

        // Device A uploads snapshot carrying x-base-seq = base_seq (stale relative to t-tail)
        let uploaded = ticklite_core::sync_client::push_snapshot_bytes(
            snap_bytes,
            snap_stats,
            dev_a.device_id(),
            &base,
            "tok-158",
        )
        .await
        .unwrap();
        assert_eq!(uploaded.server_seq, base_seq, "server must persist client x-base-seq instead of jumping to max_seq");

        // Fresh Device C pulls snapshot, imports it, then runs delta pull tail
        let mut dev_c = ticklite_core::Database::open_in_memory("dev-c").unwrap();
        dev_c.ensure_default_inbox().unwrap();
        let (pulled_bytes, _meta_seq) = ticklite_core::sync_client::fetch_snapshot_bytes(&base, "tok-158")
            .await
            .unwrap()
            .expect("snapshot must exist");
        dev_c.import_sync_snapshot_gz(&pulled_bytes).unwrap();
        assert!(dev_c.get_item_detail("t-base").unwrap().is_some());
        assert!(dev_c.get_item_detail("t-tail").unwrap().is_none(), "snapshot predates t-tail");

        // Immediate delta sync must fetch t-tail (> base_seq) without skipping it
        ticklite_core::sync_client::run_sync_cycle(&mut dev_c, &base, "tok-158")
            .await
            .unwrap();
        assert!(dev_c.get_item_detail("t-tail").unwrap().is_some(), "tail op must converge after snapshot import");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
