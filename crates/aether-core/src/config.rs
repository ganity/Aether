use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::AetherError;
use crate::persistence::atomic_write;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub terminal: TerminalConfig,
    pub theme: ThemeConfig,
    pub ssh: SshRuntimeConfig,
    pub reconnect: ReconnectConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalConfig {
    pub scrollback_lines: usize,
    pub font_family: String,
    pub font_size: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    pub ansi: [String; 16],
    pub opacity_percent: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SshRuntimeConfig {
    pub server_alive_interval_secs: u64,
    pub server_alive_count_max: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReconnectConfig {
    pub initial_delay_ms: u64,
    pub multiplier: u32,
    pub max_delay_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config: PathBuf,
    pub connections: PathBuf,
    pub workspace: PathBuf,
    pub logs: PathBuf,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            scrollback_lines: 10_000,
            font_family: "Menlo".into(),
            font_size: 16,
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            foreground: "#d8dee9".into(),
            background: "#1e1e1e".into(),
            cursor: "#ffffff".into(),
            ansi: [
                "#000000".into(),
                "#cd3131".into(),
                "#0dbc79".into(),
                "#e5e510".into(),
                "#2472c8".into(),
                "#bc3fbc".into(),
                "#11a8cd".into(),
                "#e5e5e5".into(),
                "#666666".into(),
                "#f14c4c".into(),
                "#23d18b".into(),
                "#f5f543".into(),
                "#3b8eea".into(),
                "#d670d6".into(),
                "#29b8db".into(),
                "#ffffff".into(),
            ],
            opacity_percent: 100,
        }
    }
}

impl Default for SshRuntimeConfig {
    fn default() -> Self {
        Self {
            server_alive_interval_secs: 15,
            server_alive_count_max: 3,
        }
    }
}

impl Default for ReconnectConfig {
    fn default() -> Self {
        Self {
            initial_delay_ms: 1_000,
            multiplier: 2,
            max_delay_ms: 30_000,
        }
    }
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), AetherError> {
        validate_hex_color("theme.foreground", &self.theme.foreground)?;
        validate_hex_color("theme.background", &self.theme.background)?;
        validate_hex_color("theme.cursor", &self.theme.cursor)?;

        for (index, color) in self.theme.ansi.iter().enumerate() {
            validate_hex_color(&format!("theme.ansi[{index}]"), color)?;
        }

        if self.terminal.font_family.trim().is_empty() {
            return Err(AetherError::Config("terminal.font_family".into()));
        }

        if self.terminal.font_size == 0 {
            return Err(AetherError::Config("terminal.font_size".into()));
        }

        if !(20..=100).contains(&self.theme.opacity_percent) {
            return Err(AetherError::Config("theme.opacity_percent".into()));
        }

        if self.ssh.server_alive_interval_secs == 0 {
            return Err(AetherError::Config("ssh.server_alive_interval_secs".into()));
        }

        if self.ssh.server_alive_count_max == 0 {
            return Err(AetherError::Config("ssh.server_alive_count_max".into()));
        }

        if self.reconnect.initial_delay_ms == 0 {
            return Err(AetherError::Config("reconnect.initial_delay_ms".into()));
        }

        if self.reconnect.max_delay_ms == 0 {
            return Err(AetherError::Config("reconnect.max_delay_ms".into()));
        }

        if self.reconnect.multiplier == 0 {
            return Err(AetherError::Config("reconnect.multiplier".into()));
        }

        if self.reconnect.initial_delay_ms > self.reconnect.max_delay_ms {
            return Err(AetherError::Config("reconnect.initial_delay_ms".into()));
        }

        Ok(())
    }
}

impl AppPaths {
    pub fn discover() -> Result<Self, AetherError> {
        let project_dirs = ProjectDirs::from("dev", "Aether", "Aether")
            .ok_or_else(|| AetherError::Platform("project_dirs".into()))?;
        fs::create_dir_all(project_dirs.config_dir()).map_err(|error| {
            AetherError::Persistence(format!(
                "failed to create {}: {error}",
                project_dirs.config_dir().display()
            ))
        })?;
        let logs = project_dirs.data_local_dir().join("logs");
        fs::create_dir_all(&logs).map_err(|error| {
            AetherError::Persistence(format!("failed to create {}: {error}", logs.display()))
        })?;

        Ok(Self {
            config: project_dirs.config_dir().join("config.toml"),
            connections: project_dirs.config_dir().join("connections.toml"),
            workspace: project_dirs.config_dir().join("workspace.json"),
            logs,
        })
    }
}

pub fn load_config(path: &Path) -> Result<AppConfig, AetherError> {
    if !path.exists() {
        return Ok(AppConfig::default());
    }

    let contents = fs::read_to_string(path).map_err(|error| {
        AetherError::Persistence(format!("failed to read {}: {error}", path.display()))
    })?;
    let config: AppConfig = toml::from_str(&contents).map_err(|error| {
        AetherError::Persistence(format!("failed to parse {}: {error}", path.display()))
    })?;
    config.validate()?;
    Ok(config)
}

pub fn load_or_create_config(path: &Path) -> Result<AppConfig, AetherError> {
    if path.exists() {
        return load_config(path);
    }

    let config = AppConfig::default();
    save_config(path, &config)?;
    Ok(config)
}

pub fn save_config(path: &Path, config: &AppConfig) -> Result<(), AetherError> {
    config.validate()?;
    let contents = toml::to_string_pretty(config).map_err(|error| {
        AetherError::Persistence(format!("failed to serialize {}: {error}", path.display()))
    })?;
    atomic_write(path, contents.as_bytes())
}

fn validate_hex_color(field: &str, value: &str) -> Result<(), AetherError> {
    let bytes = value.as_bytes();
    let is_valid = bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..].iter().all(|byte| byte.is_ascii_hexdigit());

    if is_valid {
        Ok(())
    } else {
        Err(AetherError::Config(field.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AetherError;

    #[test]
    fn default_config_matches_product_policy() {
        let config = AppConfig::default();

        assert_eq!(config.terminal.scrollback_lines, 10_000);
        assert_eq!(config.terminal.font_size, 16);
        assert_eq!(config.theme.opacity_percent, 100);
        assert_eq!(config.ssh.server_alive_interval_secs, 15);
        assert_eq!(config.ssh.server_alive_count_max, 3);
        assert_eq!(config.reconnect.initial_delay_ms, 1_000);
        assert_eq!(config.reconnect.max_delay_ms, 30_000);
    }

    #[test]
    fn invalid_config_reports_field_name() {
        let mut config = AppConfig::default();
        config.theme.opacity_percent = 10;

        assert_eq!(
            config.validate(),
            Err(AetherError::Config("theme.opacity_percent".into()))
        );
    }

    #[test]
    fn missing_config_loads_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        assert_eq!(load_config(&path).unwrap(), AppConfig::default());
    }

    #[test]
    fn load_or_create_config_writes_an_editable_default_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let config = load_or_create_config(&path).unwrap();

        assert_eq!(config, AppConfig::default());
        let contents = std::fs::read_to_string(path).unwrap();
        assert!(contents.contains("font_family = \"Menlo\""));
        assert!(contents.contains("font_size = 16"));
        assert!(contents.contains("background = \"#1e1e1e\""));
    }

    #[test]
    fn load_or_create_config_preserves_existing_customization() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            r##"
                [terminal]
                font_family = "JetBrains Mono"
                font_size = 18

                [theme]
                background = "#101418"
            "##,
        )
        .unwrap();

        let config = load_or_create_config(&path).unwrap();

        assert_eq!(config.terminal.font_family, "JetBrains Mono");
        assert_eq!(config.terminal.font_size, 18);
        assert_eq!(config.theme.background, "#101418");
        assert!(
            std::fs::read_to_string(path)
                .unwrap()
                .contains("JetBrains Mono")
        );
    }

    #[test]
    fn invalid_persisted_config_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            r##"
                [theme]
                foreground = "#ffffff"
                background = "#000000"
                cursor = "#ff00ff"
                opacity_percent = 10
            "##,
        )
        .unwrap();

        assert_eq!(
            load_config(&path),
            Err(AetherError::Config("theme.opacity_percent".into()))
        );
    }

    #[test]
    fn save_config_roundtrips_without_leaving_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut config = AppConfig::default();
        config.terminal.font_size = 15;

        save_config(&path, &config).unwrap();
        assert_eq!(load_config(&path).unwrap(), config);
        assert!(!dir.path().join("config.toml.tmp").exists());
    }
}
