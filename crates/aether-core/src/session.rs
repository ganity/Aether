use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::ids::PaneId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionSpec {
    Local(LocalSpec),
    Ssh(SshSpec),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshSpec {
    pub profile_id: String,
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub jump_host: Option<String>,
    pub identity_file: Option<PathBuf>,
    pub auto_reconnect: bool,
    pub last_used_unix_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisconnectReason {
    Network,
    Authentication,
    HostKey,
    Configuration,
    NameResolution,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionFailure {
    PtyCreation(String),
    SshExecutableMissing,
    SshPermanent {
        reason: DisconnectReason,
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionState {
    Dormant,
    Starting,
    Running,
    ReconnectPending {
        attempt: u32,
        retry_at: Instant,
        reason: DisconnectReason,
    },
    Exited {
        code: Option<i32>,
        expected: bool,
    },
    Failed(SessionFailure),
}

#[derive(Debug, Clone)]
pub struct Pane {
    pub id: PaneId,
    pub spec: SessionSpec,
    pub state: SessionState,
    pub title: String,
    pub cwd: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_spec_roundtrips_without_secret_fields() {
        let spec = SessionSpec::Ssh(SshSpec {
            profile_id: "prod".into(),
            host: "api-prod".into(),
            user: Some("deploy".into()),
            port: Some(22),
            jump_host: Some("jump-01".into()),
            identity_file: None,
            auto_reconnect: true,
            last_used_unix_ms: None,
        });

        let json = serde_json::to_string(&spec).unwrap();
        assert!(!json.contains("password"));
        assert_eq!(serde_json::from_str::<SessionSpec>(&json).unwrap(), spec);
    }
}
