use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::workspace::{Tab, Workspace};
use crate::{AetherError, LayoutNode, PaneId, SessionSpec, TabId};

pub const WORKSPACE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub version: u32,
    pub active_tab: TabId,
    pub tabs: Vec<TabSnapshot>,
    pub panes: Vec<PaneSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabSnapshot {
    pub id: TabId,
    pub title_override: Option<String>,
    pub root: LayoutNode,
    pub active_pane: PaneId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneSnapshot {
    pub id: PaneId,
    pub spec: SessionSpec,
    pub title: String,
    pub cwd: Option<PathBuf>,
}

impl WorkspaceSnapshot {
    pub fn from_workspace(workspace: &Workspace) -> Self {
        let mut panes: Vec<_> = workspace
            .panes
            .values()
            .map(|pane| PaneSnapshot {
                id: pane.id,
                spec: pane.spec.clone(),
                title: pane.title.clone(),
                cwd: pane.cwd.clone(),
            })
            .collect();
        panes.sort_by_key(|pane| pane.id.0);

        Self {
            version: WORKSPACE_SCHEMA_VERSION,
            active_tab: workspace.active_tab,
            tabs: workspace
                .tabs
                .iter()
                .map(|tab| TabSnapshot::from(tab.clone()))
                .collect(),
            panes,
        }
    }
}

pub struct WorkspaceStore {
    path: PathBuf,
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), AetherError> {
    let parent = path
        .parent()
        .ok_or_else(|| AetherError::Persistence(format!("invalid path: {}", path.display())))?;
    fs::create_dir_all(parent).map_err(|error| {
        AetherError::Persistence(format!("failed to create {}: {error}", parent.display()))
    })?;

    let temp_path = temp_path(path);
    let result = (|| {
        let mut file = File::create(&temp_path).map_err(|error| {
            AetherError::Persistence(format!("failed to create {}: {error}", temp_path.display()))
        })?;
        file.write_all(bytes).map_err(|error| {
            AetherError::Persistence(format!("failed to write {}: {error}", temp_path.display()))
        })?;
        file.sync_all().map_err(|error| {
            AetherError::Persistence(format!("failed to sync {}: {error}", temp_path.display()))
        })?;

        replace_destination(path, &temp_path)?;
        sync_parent_directory(parent)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }

    result
}

impl WorkspaceStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Result<Option<WorkspaceSnapshot>, AetherError> {
        if !self.path.exists() {
            return Ok(None);
        }

        let bytes = fs::read(&self.path).map_err(|error| {
            AetherError::Persistence(format!("failed to read {}: {error}", self.path.display()))
        })?;
        let snapshot: WorkspaceSnapshot = serde_json::from_slice(&bytes).map_err(|error| {
            AetherError::Persistence(format!("failed to parse {}: {error}", self.path.display()))
        })?;

        if snapshot.version != WORKSPACE_SCHEMA_VERSION {
            return Err(AetherError::Persistence(format!(
                "unsupported workspace version in {}",
                self.path.display()
            )));
        }

        Ok(Some(snapshot))
    }

    pub fn save(&self, snapshot: &WorkspaceSnapshot) -> Result<(), AetherError> {
        let bytes = serde_json::to_vec_pretty(snapshot).map_err(|error| {
            AetherError::Persistence(format!(
                "failed to serialize {}: {error}",
                self.path.display()
            ))
        })?;
        atomic_write(&self.path, &bytes)
    }
}

impl From<Tab> for TabSnapshot {
    fn from(tab: Tab) -> Self {
        Self {
            id: tab.id,
            title_override: tab.title_override,
            root: tab.root,
            active_pane: tab.active_pane,
        }
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let mut file_name: OsString = path
        .file_name()
        .map(OsString::from)
        .unwrap_or_else(|| OsString::from("workspace"));
    file_name.push(".tmp");
    path.with_file_name(file_name)
}

#[cfg(unix)]
fn replace_destination(path: &Path, temp_path: &Path) -> Result<(), AetherError> {
    fs::rename(temp_path, path).map_err(|error| {
        AetherError::Persistence(format!(
            "failed to replace {} with {}: {error}",
            path.display(),
            temp_path.display()
        ))
    })
}

#[cfg(unix)]
fn sync_parent_directory(path: &Path) -> Result<(), AetherError> {
    let dir = File::open(path).map_err(|error| {
        AetherError::Persistence(format!("failed to open {}: {error}", path.display()))
    })?;
    dir.sync_all().map_err(|error| {
        AetherError::Persistence(format!("failed to sync {}: {error}", path.display()))
    })
}

#[cfg(windows)]
fn replace_destination(path: &Path, temp_path: &Path) -> Result<(), AetherError> {
    use std::iter::once;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW, REPLACEFILE_WRITE_THROUGH,
        ReplaceFileW,
    };

    let path_wide: Vec<u16> = path.as_os_str().encode_wide().chain(once(0)).collect();
    let temp_wide: Vec<u16> = temp_path.as_os_str().encode_wide().chain(once(0)).collect();
    let result = unsafe {
        if path.exists() {
            ReplaceFileW(
                path_wide.as_ptr(),
                temp_wide.as_ptr(),
                std::ptr::null(),
                REPLACEFILE_WRITE_THROUGH,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } else {
            MoveFileExW(
                temp_wide.as_ptr(),
                path_wide.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
    };

    if result == 0 {
        Err(AetherError::Persistence(format!(
            "failed to replace {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        )))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn sync_parent_directory(_path: &Path) -> Result<(), AetherError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use super::*;
    use crate::{LocalSpec, Workspace};

    #[test]
    fn snapshot_roundtrips() {
        let workspace = Workspace::with_local_shell(local_spec("/bin/zsh"));
        let snapshot = WorkspaceSnapshot::from_workspace(&workspace);
        let json = serde_json::to_vec_pretty(&snapshot).unwrap();
        let decoded: WorkspaceSnapshot = serde_json::from_slice(&json).unwrap();
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn corrupt_snapshot_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        std::fs::write(&path, b"{not-json").unwrap();

        let error = WorkspaceStore::new(path.clone()).load().unwrap_err();
        assert!(path.exists());
        assert!(error.to_string().contains("workspace.json"));
    }

    #[test]
    fn atomic_save_replaces_an_existing_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = WorkspaceStore::new(path.clone());
        let first =
            WorkspaceSnapshot::from_workspace(&Workspace::with_local_shell(local_spec("/bin/sh")));
        let mut second = first.clone();
        second.tabs[0].title_override = Some("second".into());

        store.save(&first).unwrap();
        store.save(&second).unwrap();
        assert_eq!(store.load().unwrap().unwrap(), second);
        assert!(!dir.path().join("workspace.json.tmp").exists());
    }

    fn local_spec(program: &str) -> LocalSpec {
        LocalSpec {
            program: PathBuf::from(program),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
        }
    }
}
