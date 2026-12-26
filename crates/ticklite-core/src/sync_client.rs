use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
pub use ticklite_sync_proto::{
    AccountLoginRequest, AccountLoginResponse, AccountMeResponse, AiWorkerHeartbeatReq,
    AiWorkerStatusResp, CreateRemoteAiJobReq, RemoteAiJobCompleteReq, RemoteAiJobDto,
    RemoteAiJobProgressReq, RemoteAiJobProgressResp, StatsReportRecord,
};
use ticklite_sync_proto::{PullResponse, PushRequest, PushResponse, SnapshotPushResponse};

use crate::db::Database;
use crate::models::{CloudShareDto, SyncSnapshotStats, VpsBlobQuotaDto};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncRunReport {
    pub pushed_ops: usize,
    pub pulled_ops: usize,
    pub applied_ops: usize,
    pub server_seq: i64,
}

fn build_http_client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()?)
}

/// Drains all local `pending_ops` in batches of 200 and pulls all remote ops since `sync_last_seq`.
pub async fn run_sync_cycle(
    db: &mut Database,
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<SyncRunReport> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;

    let mut pushed_ops = 0usize;
    loop {
        let pending = db.pending_ops(200)?;
        if pending.is_empty() {
            break;
        }
        let max_seq = pending.last().map(|(s, _)| *s).unwrap_or(0);
        let ops = pending.into_iter().map(|(_, op)| op).collect();
        let req = PushRequest {
            device_id: db.device_id().to_string(),
            ops,
        };
        let resp = client
            .post(format!("{base}/v1/sync/push"))
            .bearer_auth(bearer_token)
            .json(&req)
            .send()
            .await
            .context("push request failed")?
            .error_for_status()
            .context("push HTTP error")?;
        let push_res: PushResponse = resp.json().await?;
        pushed_ops += push_res.accepted + push_res.deduped;
        db.mark_ops_synced(max_seq)?;
    }

    let mut since_seq: i64 = db
        .get_setting("sync_last_seq")?
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut pulled_ops = 0usize;
    let mut applied_ops = 0usize;

    loop {
        let resp = client
            .get(format!("{base}/v1/sync/pull?since_seq={since_seq}&limit=500"))
            .bearer_auth(bearer_token)
            .send()
            .await
            .context("pull request failed")?
            .error_for_status()
            .context("pull HTTP error")?;
        let pull_res: PullResponse = resp.json().await?;
        pulled_ops += pull_res.ops.len();
        applied_ops += db.apply_remote_ops(&pull_res.ops)?;
        since_seq = pull_res.server_seq;
        db.set_setting("sync_last_seq", &since_seq.to_string())?;
        if !pull_res.has_more {
            break;
        }
    }

    Ok(SyncRunReport {
        pushed_ops,
        pulled_ops,
        applied_ops,
        server_seq: since_seq,
    })
}

/// Compresses `Database` state into gzip JSON before HTTP upload so the future stays `Send`.
pub async fn push_snapshot_bytes(
    gz_bytes: Vec<u8>,
    mut stats: SyncSnapshotStats,
    device_id: &str,
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<SyncSnapshotStats> {
    let base_seq = stats.server_seq;
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .put(format!("{base}/v1/sync/snapshot"))
        .bearer_auth(bearer_token)
        .header("content-type", "application/gzip")
        .header("x-device-id", device_id)
        .header("x-base-seq", base_seq.max(0).to_string())
        .body(gz_bytes)
        .send()
        .await
        .context("snapshot PUT failed")?
        .error_for_status()
        .context("snapshot PUT HTTP error")?;
    let push_res: SnapshotPushResponse = resp.json().await?;
    stats.server_seq = push_res.snapshot_seq;
    Ok(stats)
}

/// Downloads the full gzipped snapshot bytes via `GET /v1/sync/snapshot`.
pub async fn fetch_snapshot_bytes(
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<Option<(Vec<u8>, i64)>> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .get(format!("{base}/v1/sync/snapshot"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("snapshot GET failed")?;

    if resp.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(None);
    }
    let resp = resp.error_for_status().context("snapshot GET HTTP error")?;
    let seq: i64 = resp
        .headers()
        .get("x-server-seq")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let gz_bytes = resp.bytes().await?.to_vec();
    Ok(Some((gz_bytes, seq)))
}

/// Uploads an encrypted/raw attachment blob to `/v1/blobs/{sha256}` if missing or mismatched.
pub async fn upload_blob_bytes(
    endpoint_url: &str,
    bearer_token: &str,
    sha256_hex: &str,
    bytes: Vec<u8>,
) -> Result<()> {
    let actual_sha = hex::encode(Sha256::digest(&bytes));
    if !actual_sha.eq_ignore_ascii_case(sha256_hex) {
        anyhow::bail!(
            "blob sha256 mismatch before upload: expected {sha256_hex}, got {actual_sha}"
        );
    }
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .put(format!("{base}/v1/blobs/{actual_sha}"))
        .bearer_auth(bearer_token)
        .header("content-type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .context("blob PUT failed")?;
    if resp.status() == reqwest::StatusCode::INSUFFICIENT_STORAGE {
        anyhow::bail!("Превышен лимит хранилища вложений на VPS (500 МБ). Удалите старые вложения или сократите размер.");
    }
    resp.error_for_status().context("blob PUT HTTP error")?;
    Ok(())
}

/// Downloads an attachment blob from `/v1/blobs/{sha256}` and verifies its SHA-256 digest.
pub async fn download_blob_bytes(
    endpoint_url: &str,
    bearer_token: &str,
    sha256_hex: &str,
) -> Result<Vec<u8>> {
    let clean_sha = sha256_hex.trim().to_ascii_lowercase();
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .get(format!("{base}/v1/blobs/{clean_sha}"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("blob GET failed")?
        .error_for_status()
        .context("blob GET HTTP error")?;
    let bytes = resp.bytes().await?.to_vec();
    let actual_sha = hex::encode(Sha256::digest(&bytes));
    if actual_sha != clean_sha {
        anyhow::bail!(
            "downloaded blob sha256 mismatch: expected {clean_sha}, got {actual_sha}"
        );
    }
    Ok(bytes)
}

pub async fn push_stats_report_to_server(
    endpoint_url: &str,
    bearer_token: &str,
    report: &StatsReportRecord,
) -> Result<()> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    client
        .put(format!("{base}/v1/stats/reports"))
        .bearer_auth(bearer_token)
        .json(report)
        .send()
        .await
        .context("stats report PUT failed")?
        .error_for_status()
        .context("stats report PUT HTTP error")?;
    Ok(())
}

pub async fn fetch_stats_reports_from_server(
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<Vec<StatsReportRecord>> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .get(format!("{base}/v1/stats/reports"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("stats reports GET failed")?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let resp = resp.error_for_status().context("stats reports GET HTTP error")?;
    Ok(resp.json().await?)
}

pub async fn fetch_blob_quota(
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<VpsBlobQuotaDto> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .get(format!("{base}/v1/blobs/quota"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("blob quota GET failed")?
        .error_for_status()
        .context("blob quota GET HTTP error")?;
    let v: serde_json::Value = resp.json().await?;
    let used = v.get("used_bytes").and_then(|x| x.as_u64()).unwrap_or(0);
    let quota = v.get("quota_bytes").and_then(|x| x.as_u64()).unwrap_or(500 * 1024 * 1024);
    let count = v.get("blob_count").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    let free = quota.saturating_sub(used);
    let pct = if quota > 0 {
        ((used as f64 / quota as f64) * 100.0).min(100.0)
    } else {
        0.0
    };
    Ok(VpsBlobQuotaDto {
        used_bytes: used,
        quota_bytes: quota,
        blob_count: count,
        free_bytes: free,
        percent_used: (pct * 10.0).round() / 10.0,
    })
}

pub async fn delete_blob_remote(
    endpoint_url: &str,
    bearer_token: &str,
    sha256_hex: &str,
) -> Result<bool> {
    let clean_sha = sha256_hex.trim().to_ascii_lowercase();
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .delete(format!("{base}/v1/blobs/{clean_sha}"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("blob DELETE failed")?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(false);
    }
    let resp = resp.error_for_status().context("blob DELETE HTTP error")?;
    let v: serde_json::Value = resp.json().await.unwrap_or_default();
    Ok(v.get("deleted").and_then(|x| x.as_bool()).unwrap_or(true))
}

#[derive(Deserialize)]
struct RawServerShareResp {
    token: String,
    item_uid: String,
    title: String,
    url_path: String,
    md_path: String,
    created_at: String,
    updated_at: String,
    expires_at: Option<String>,
}

fn map_share_resp(base: &str, r: RawServerShareResp) -> CloudShareDto {
    let b = base.trim_end_matches('/');
    CloudShareDto {
        token: r.token,
        item_uid: r.item_uid,
        title: r.title,
        url: format!("{b}{}", r.url_path),
        md_url: format!("{b}{}", r.md_path),
        created_at: r.created_at,
        updated_at: r.updated_at,
        expires_at: r.expires_at,
    }
}

pub async fn create_cloud_share(
    endpoint_url: &str,
    bearer_token: &str,
    item_uid: &str,
    title: &str,
    markdown: &str,
) -> Result<CloudShareDto> {
    create_cloud_share_with_attachments(endpoint_url, bearer_token, item_uid, title, markdown, &[]).await
}

pub async fn create_cloud_share_with_attachments(
    endpoint_url: &str,
    bearer_token: &str,
    item_uid: &str,
    title: &str,
    markdown: &str,
    attachments: &[serde_json::Value],
) -> Result<CloudShareDto> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .post(format!("{base}/v1/share/items"))
        .bearer_auth(bearer_token)
        .json(&serde_json::json!({
            "item_uid": item_uid,
            "title": title,
            "markdown": markdown,
            "reuse_existing": true,
            "attachments": attachments
        }))
        .send()
        .await
        .context("share POST failed")?
        .error_for_status()
        .context("share POST HTTP error")?;
    let raw: RawServerShareResp = resp.json().await?;
    Ok(map_share_resp(base, raw))
}

pub async fn list_cloud_shares_remote(
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<Vec<CloudShareDto>> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .get(format!("{base}/v1/share/items"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("share list GET failed")?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let resp = resp.error_for_status().context("share list GET HTTP error")?;
    let rows: Vec<RawServerShareResp> = resp.json().await?;
    Ok(rows.into_iter().map(|r| map_share_resp(base, r)).collect())
}

pub async fn revoke_cloud_share_remote(
    endpoint_url: &str,
    bearer_token: &str,
    token: &str,
) -> Result<bool> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .delete(format!("{base}/v1/share/items/{}", token.trim()))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("share DELETE failed")?
        .error_for_status()
        .context("share DELETE HTTP error")?;
    let v: serde_json::Value = resp.json().await.unwrap_or_default();
    Ok(v.get("revoked").and_then(|x| x.as_bool()).unwrap_or(false))
}

pub async fn post_ai_worker_heartbeat(
    endpoint_url: &str,
    bearer_token: &str,
    req: &AiWorkerHeartbeatReq,
) -> Result<()> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    client
        .post(format!("{base}/v1/ai/worker/heartbeat"))
        .bearer_auth(bearer_token)
        .json(req)
        .send()
        .await
        .context("ai worker heartbeat failed")?
        .error_for_status()
        .context("ai worker heartbeat HTTP error")?;
    Ok(())
}

pub async fn get_ai_worker_status(
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<AiWorkerStatusResp> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()?;
    let resp = client
        .get(format!("{base}/v1/ai/worker/status"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("ai worker status GET failed")?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(AiWorkerStatusResp::default());
    }
    let resp = resp.error_for_status().context("ai worker status HTTP error")?;
    Ok(resp.json().await?)
}

pub async fn create_remote_ai_job(
    endpoint_url: &str,
    bearer_token: &str,
    req: &CreateRemoteAiJobReq,
) -> Result<RemoteAiJobDto> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    let resp = client
        .post(format!("{base}/v1/ai/jobs"))
        .bearer_auth(bearer_token)
        .json(req)
        .send()
        .await
        .context("create remote ai job POST failed")?
        .error_for_status()
        .context("create remote ai job HTTP error")?;
    Ok(resp.json().await?)
}

pub async fn claim_remote_ai_job(
    endpoint_url: &str,
    bearer_token: &str,
    worker_device_id: &str,
) -> Result<Option<RemoteAiJobDto>> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let resp = client
        .get(format!("{base}/v1/ai/jobs/claim"))
        .query(&[("worker_device_id", worker_device_id)])
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("claim remote ai job GET failed")?;
    if resp.status() == reqwest::StatusCode::NO_CONTENT
        || resp.status() == reqwest::StatusCode::NOT_FOUND
    {
        return Ok(None);
    }
    let resp = resp.error_for_status().context("claim remote ai job HTTP error")?;
    Ok(Some(resp.json().await?))
}

pub async fn get_remote_ai_job(
    endpoint_url: &str,
    bearer_token: &str,
    job_id: &str,
) -> Result<RemoteAiJobDto> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let resp = client
        .get(format!("{base}/v1/ai/jobs/{}", job_id.trim()))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("get remote ai job GET failed")?
        .error_for_status()
        .context("get remote ai job HTTP error")?;
    Ok(resp.json().await?)
}

pub async fn push_remote_ai_job_progress(
    endpoint_url: &str,
    bearer_token: &str,
    job_id: &str,
    line: &str,
) -> Result<bool> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()?;
    let resp = client
        .post(format!("{base}/v1/ai/jobs/{}/progress", job_id.trim()))
        .bearer_auth(bearer_token)
        .json(&RemoteAiJobProgressReq {
            line: line.to_string(),
        })
        .send()
        .await
        .context("push remote ai job progress failed")?
        .error_for_status()
        .context("push remote ai job progress HTTP error")?;
    let body: RemoteAiJobProgressResp = resp.json().await?;
    Ok(body.cancelled)
}

pub async fn complete_remote_ai_job(
    endpoint_url: &str,
    bearer_token: &str,
    job_id: &str,
    req: &RemoteAiJobCompleteReq,
) -> Result<()> {
    let base = endpoint_url.trim_end_matches('/');
    let client = build_http_client()?;
    client
        .post(format!("{base}/v1/ai/jobs/{}/complete", job_id.trim()))
        .bearer_auth(bearer_token)
        .json(req)
        .send()
        .await
        .context("complete remote ai job failed")?
        .error_for_status()
        .context("complete remote ai job HTTP error")?;
    Ok(())
}

pub async fn login_account(
    endpoint_url: &str,
    username: &str,
    password: &str,
    device_id: &str,
    device_name: &str,
) -> Result<AccountLoginResponse> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()?;
    let resp = client
        .post(format!("{base}/v1/auth/login"))
        .json(&AccountLoginRequest {
            username: username.trim().to_string(),
            password: password.to_string(),
            device_id: Some(device_id.to_string()),
            device_name: Some(device_name.to_string()),
        })
        .send()
        .await
        .context("account login POST failed")?;
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        anyhow::bail!("Неверный логин или пароль / Invalid username or password");
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        anyhow::bail!("Слишком много попыток входа. Подождите 5 минут. / Too many attempts");
    }
    let resp = resp.error_for_status().context("account login HTTP error")?;
    Ok(resp.json().await?)
}

pub async fn get_account_me(
    endpoint_url: &str,
    bearer_token: &str,
) -> Result<Option<AccountMeResponse>> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let resp = client
        .get(format!("{base}/v1/auth/me"))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("account me GET failed")?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND
        || resp.status() == reqwest::StatusCode::UNAUTHORIZED
    {
        return Ok(None);
    }
    let resp = resp.error_for_status().context("account me HTTP error")?;
    Ok(Some(resp.json().await?))
}

pub async fn logout_account(endpoint_url: &str, bearer_token: &str) -> Result<()> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let _ = client
        .post(format!("{base}/v1/auth/logout"))
        .bearer_auth(bearer_token)
        .send()
        .await;
    Ok(())
}

pub async fn cancel_remote_ai_job(
    endpoint_url: &str,
    bearer_token: &str,
    job_id: &str,
) -> Result<()> {
    let base = endpoint_url.trim_end_matches('/');
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .build()?;
    client
        .post(format!("{base}/v1/ai/jobs/{}/cancel", job_id.trim()))
        .bearer_auth(bearer_token)
        .send()
        .await
        .context("cancel remote ai job failed")?
        .error_for_status()
        .context("cancel remote ai job HTTP error")?;
    Ok(())
}

