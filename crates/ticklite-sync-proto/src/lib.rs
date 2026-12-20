use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;

/// Hybrid Logical Clock timestamp for deterministic conflict-free sync
/// across Windows desktop, Android, and VPS relay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HlcTimestamp {
    pub wall_ms: i64,
    pub counter: u32,
    pub device_id: String,
}

impl HlcTimestamp {
    pub fn new(wall_ms: i64, counter: u32, device_id: impl Into<String>) -> Self {
        Self {
            wall_ms,
            counter,
            device_id: device_id.into(),
        }
    }

    /// Advances the local HLC on a local mutation given current physical time `now_ms`.
    pub fn tick(&mut self, now_ms: i64) -> Self {
        if now_ms > self.wall_ms {
            self.wall_ms = now_ms;
            self.counter = 0;
        } else {
            self.counter = self.counter.saturating_add(1);
        }
        self.clone()
    }

    /// Merges a remote HLC timestamp on pull/push receipt.
    pub fn receive(&mut self, remote: &HlcTimestamp, now_ms: i64) -> Self {
        let max_wall = self.wall_ms.max(remote.wall_ms).max(now_ms);
        if max_wall == self.wall_ms && max_wall == remote.wall_ms {
            self.counter = self.counter.max(remote.counter).saturating_add(1);
        } else if max_wall == self.wall_ms {
            self.counter = self.counter.saturating_add(1);
        } else if max_wall == remote.wall_ms {
            self.wall_ms = remote.wall_ms;
            self.counter = remote.counter.saturating_add(1);
        } else {
            self.wall_ms = max_wall;
            self.counter = 0;
        }
        self.clone()
    }

    /// Encodes as a lexicographically sortable string for SQLite indexing & comparison.
    pub fn to_lex_key(&self) -> String {
        format!("{:016}:{:08}:{}", self.wall_ms.max(0), self.counter, self.device_id)
    }
}

impl Ord for HlcTimestamp {
    fn cmp(&self, other: &Self) -> Ordering {
        self.wall_ms
            .cmp(&other.wall_ms)
            .then_with(|| self.counter.cmp(&other.counter))
            .then_with(|| self.device_id.cmp(&other.device_id))
    }
}

impl PartialOrd for HlcTimestamp {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpKind {
    Upsert,
    Delete,
    Patch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncOp {
    pub op_id: String,
    pub hlc: HlcTimestamp,
    pub entity_type: String,
    pub entity_uid: String,
    pub op_kind: OpKind,
    pub payload_json: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_enc_v1: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushRequest {
    pub device_id: String,
    pub ops: Vec<SyncOp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushResponse {
    pub accepted_seq: i64,
    pub accepted: usize,
    pub deduped: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullResponse {
    pub server_seq: i64,
    pub has_more: bool,
    pub ops: Vec<SyncOp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobMeta {
    pub sha256: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub ops_count: i64,
    #[serde(default)]
    pub has_snapshot: bool,
    #[serde(default)]
    pub snapshot_seq: i64,
    #[serde(default)]
    pub snapshot_bytes: u64,
    #[serde(default)]
    pub multi_tenant: bool,
    #[serde(default)]
    pub max_tenants: usize,
    #[serde(default)]
    pub active_tenants: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountLoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub device_id: Option<String>,
    #[serde(default)]
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountLoginResponse {
    pub token: String,
    pub tenant_id: String,
    pub username: String,
    pub label: String,
    pub quota_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountMeResponse {
    pub tenant_id: String,
    pub username: String,
    pub label: String,
    pub quota_bytes: u64,
    pub auth_kind: String, // "session" | "static_token"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotPushResponse {
    pub snapshot_seq: i64,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct StatsReportRecord {
    pub id: String,
    pub period_key: String,
    pub scope: String,
    pub title: String,
    pub summary_json: String,
    pub markdown: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiWorkerHeartbeatReq {
    pub device_id: String,
    pub device_name: String,
    pub provider_kind: String,
    pub model_id: String,
    pub models_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AiWorkerStatusResp {
    pub online: bool,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub provider_kind: Option<String>,
    pub model_id: Option<String>,
    pub models_json: Option<String>,
    pub last_seen_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRemoteAiJobReq {
    #[serde(default)]
    pub job_id: Option<String>,
    pub requester_device_id: String,
    pub scope: String,
    #[serde(default)]
    pub scope_id: Option<String>,
    pub prompt: String,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default = "default_true_bool")]
    pub exclude_protected: bool,
    #[serde(default)]
    pub custom_system_prompt: Option<String>,
    #[serde(default)]
    pub context_fallback_json: Option<String>,
}

fn default_true_bool() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAiJobDto {
    pub id: String,
    pub requester_device_id: String,
    #[serde(default)]
    pub worker_device_id: Option<String>,
    pub status: String, // "queued" | "running" | "completed" | "failed" | "cancelled"
    pub scope: String,
    #[serde(default)]
    pub scope_id: Option<String>,
    pub prompt: String,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default = "default_true_bool")]
    pub exclude_protected: bool,
    #[serde(default)]
    pub custom_system_prompt: Option<String>,
    #[serde(default)]
    pub context_fallback_json: Option<String>,
    #[serde(default)]
    pub progress_lines: Vec<String>,
    #[serde(default)]
    pub result_json: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAiJobProgressReq {
    pub line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAiJobProgressResp {
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAiJobCompleteReq {
    pub status: String, // "completed" | "failed"
    #[serde(default)]
    pub result_json: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hlc_monotonic_on_skew_and_receive() {
        let mut local = HlcTimestamp::new(1000, 0, "win-pc");
        let t1 = local.tick(1000);
        assert_eq!(t1.wall_ms, 1000);
        assert_eq!(t1.counter, 1);

        // Physical clock jumps backward -> wall_ms stays 1000, counter increments
        let t2 = local.tick(900);
        assert!(t2 > t1);
        assert_eq!(t2.wall_ms, 1000);
        assert_eq!(t2.counter, 2);

        // Remote has ahead clock
        let remote = HlcTimestamp::new(1500, 3, "android-phone");
        let t3 = local.receive(&remote, 1200);
        assert!(t3 > remote);
        assert_eq!(t3.wall_ms, 1500);
        assert_eq!(t3.counter, 4);
    }

    #[test]
    fn sync_op_roundtrip_json() {
        let op = SyncOp {
            op_id: "op-1".into(),
            hlc: HlcTimestamp::new(1797482764065, 2, "android-phone"),
            entity_type: "item".into(),
            entity_uid: "abc123".into(),
            op_kind: OpKind::Upsert,
            payload_json: serde_json::json!({"title": "Купить молоко", "priority": "high"}),
            payload_enc_v1: None,
        };
        let raw = serde_json::to_string(&op).unwrap();
        let back: SyncOp = serde_json::from_str(&raw).unwrap();
        assert_eq!(op, back);
    }
}
