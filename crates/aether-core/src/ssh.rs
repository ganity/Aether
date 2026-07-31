use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::persistence::atomic_write;
use crate::session::SshSpec;
use crate::{AetherError, SshRuntimeConfig};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshProfile {
    pub id: String,
    pub label: String,
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub jump_host: Option<String>,
    pub identity_file: Option<PathBuf>,
    pub auto_reconnect: bool,
    pub last_used_unix_ms: Option<u64>,
}

impl SshProfile {
    pub fn to_session_spec(&self) -> SshSpec {
        SshSpec {
            profile_id: self.id.clone(),
            host: self.host.clone(),
            user: self.user.clone(),
            port: self.port,
            jump_host: self.jump_host.clone(),
            identity_file: self.identity_file.clone(),
            auto_reconnect: self.auto_reconnect,
            last_used_unix_ms: self.last_used_unix_ms,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionsFile {
    pub profiles: Vec<SshProfile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshCommand {
    pub program: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

pub fn load_connections(path: &Path) -> Result<ConnectionsFile, AetherError> {
    if !path.exists() {
        return Ok(ConnectionsFile::default());
    }

    let contents = fs::read_to_string(path).map_err(|error| {
        AetherError::Persistence(format!("failed to read {}: {error}", path.display()))
    })?;
    let connections: ConnectionsFile = toml::from_str(&contents).map_err(|error| {
        AetherError::Persistence(format!("failed to parse {}: {error}", path.display()))
    })?;
    validate_connections(&connections).map_err(|field| {
        AetherError::Persistence(format!("invalid {} in {}", field, path.display()))
    })?;

    Ok(connections)
}

pub fn save_connections(path: &Path, connections: &ConnectionsFile) -> Result<(), AetherError> {
    validate_connections(connections).map_err(|field| {
        AetherError::Persistence(format!("invalid {field} in {}", path.display()))
    })?;
    let contents = toml::to_string_pretty(connections).map_err(|error| {
        AetherError::Persistence(format!("failed to serialize {}: {error}", path.display()))
    })?;

    atomic_write(path, contents.as_bytes())
}

pub fn build_ssh_command(
    spec: &SshSpec,
    runtime: &SshRuntimeConfig,
) -> Result<SshCommand, AetherError> {
    validate_ssh_value("ssh.profile_id", &spec.profile_id, true)?;
    validate_ssh_value("ssh.host", &spec.host, true)?;
    if spec.host.trim_start().starts_with('-') {
        return Err(AetherError::Ssh("ssh.host".into()));
    }

    if let Some(user) = &spec.user {
        validate_ssh_value("ssh.user", user, false)?;
    }

    if let Some(jump_host) = &spec.jump_host {
        validate_ssh_value("ssh.jump_host", jump_host, false)?;
        if jump_host.trim_start().starts_with('-') {
            return Err(AetherError::Ssh("ssh.jump_host".into()));
        }
    }

    let mut args = vec![
        "-tt".into(),
        "-S".into(),
        "none".into(),
        "-o".into(),
        format!("ServerAliveInterval={}", runtime.server_alive_interval_secs),
        "-o".into(),
        format!("ServerAliveCountMax={}", runtime.server_alive_count_max),
        "-o".into(),
        "SendEnv=-LC_MESSAGES".into(),
    ];

    if let Some(jump_host) = &spec.jump_host {
        args.push("-J".into());
        args.push(jump_host.clone());
    }
    if let Some(port) = spec.port {
        args.push("-p".into());
        args.push(port.to_string());
    }
    if let Some(identity_file) = &spec.identity_file {
        args.push("-i".into());
        args.push(identity_file.as_os_str().to_string_lossy().into_owned());
    }

    let target = match &spec.user {
        Some(user) if !user.is_empty() => format!("{user}@{}", spec.host),
        _ => spec.host.clone(),
    };
    args.push(target);

    let env = BTreeMap::from([("LC_MESSAGES".into(), "C".into())]);

    Ok(SshCommand {
        program: "ssh".into(),
        args,
        env,
    })
}

fn validate_connections(connections: &ConnectionsFile) -> Result<(), &'static str> {
    let mut seen = BTreeSet::new();
    for profile in &connections.profiles {
        if profile.id.trim().is_empty() {
            return Err("profiles.id");
        }
        if !seen.insert(profile.id.clone()) {
            return Err("profiles.id");
        }
    }

    Ok(())
}

fn validate_ssh_value(
    field: &'static str,
    value: &str,
    reject_leading_empty: bool,
) -> Result<(), AetherError> {
    if (reject_leading_empty && value.trim().is_empty())
        || value.chars().any(|ch| ch.is_ascii_control())
    {
        return Err(AetherError::Ssh(field.into()));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_uses_argv_and_proxy_jump() {
        let spec = SshSpec {
            profile_id: "prod".into(),
            host: "api-prod".into(),
            user: Some("deploy".into()),
            port: Some(2222),
            jump_host: Some("jump-01".into()),
            identity_file: Some("/tmp/id key".into()),
            auto_reconnect: true,
            last_used_unix_ms: Some(42),
        };
        let command = build_ssh_command(&spec, &SshRuntimeConfig::default()).unwrap();

        assert_eq!(command.program, "ssh");
        assert_eq!(
            command.args,
            vec![
                "-tt",
                "-S",
                "none",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
                "-o",
                "SendEnv=-LC_MESSAGES",
                "-J",
                "jump-01",
                "-p",
                "2222",
                "-i",
                "/tmp/id key",
                "deploy@api-prod",
            ]
        );
        assert_eq!(
            command.env.get("LC_MESSAGES").map(String::as_str),
            Some("C")
        );
        assert!(!command.env.contains_key("LC_ALL"));
    }

    #[test]
    fn missing_connections_file_loads_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.toml");

        assert_eq!(load_connections(&path).unwrap(), ConnectionsFile::default());
    }

    #[test]
    fn malformed_connections_file_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.toml");
        std::fs::write(&path, "not = [valid").unwrap();

        let error = load_connections(&path).unwrap_err();
        assert!(matches!(error, AetherError::Persistence(_)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not = [valid");
    }

    #[test]
    fn duplicate_profile_ids_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.toml");
        std::fs::write(
            &path,
            r#"
                [[profiles]]
                id = "prod"
                label = "prod"
                host = "api-prod"
                auto_reconnect = true

                [[profiles]]
                id = "prod"
                label = "prod-2"
                host = "db-prod"
                auto_reconnect = false
            "#,
        )
        .unwrap();

        let error = load_connections(&path).unwrap_err();
        assert!(matches!(error, AetherError::Persistence(_)));
    }

    #[test]
    fn save_connections_roundtrips_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.toml");
        let connections = ConnectionsFile {
            profiles: vec![SshProfile {
                id: "prod".into(),
                label: "Production".into(),
                host: "api-prod".into(),
                user: Some("deploy".into()),
                port: Some(22),
                jump_host: Some("jump-01".into()),
                identity_file: Some("/tmp/id key".into()),
                auto_reconnect: true,
                last_used_unix_ms: Some(123),
            }],
        };

        save_connections(&path, &connections).unwrap();
        assert_eq!(load_connections(&path).unwrap(), connections);
        assert!(!path.with_file_name("connections.toml.tmp").exists());
    }
}
