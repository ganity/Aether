use std::path::PathBuf;
use std::thread::JoinHandle;

use crossbeam_channel::Sender;
use winit::event_loop::EventLoopProxy;

use aether_core::{
    AetherError, AppConfig, AppPaths, ConnectionsFile, WorkspaceSnapshot, WorkspaceStore,
    save_config, save_connections,
};

use crate::event::AppEvent;

#[allow(clippy::large_enum_variant)]
pub enum PersistenceRequest {
    SaveWorkspace(WorkspaceSnapshot),
    #[allow(dead_code)]
    SaveConfig(AppConfig),
    SaveConnections(ConnectionsFile),
    Shutdown,
}

pub struct PersistenceWorker {
    tx: Sender<PersistenceRequest>,
    join: Option<JoinHandle<()>>,
}

impl PersistenceWorker {
    pub fn spawn(paths: AppPaths, proxy: EventLoopProxy<AppEvent>) -> Result<Self, AetherError> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let join = std::thread::Builder::new()
            .name("aether-persistence".into())
            .spawn(move || {
                let workspace_store = WorkspaceStore::new(paths.workspace.clone());

                while let Ok(request) = rx.recv() {
                    let (path, error, should_exit): (PathBuf, Option<String>, bool) = match request
                    {
                        PersistenceRequest::SaveWorkspace(snapshot) => (
                            paths.workspace.clone(),
                            workspace_store
                                .save(&snapshot)
                                .err()
                                .map(|error| error.to_string()),
                            false,
                        ),
                        PersistenceRequest::SaveConfig(config) => (
                            paths.config.clone(),
                            save_config(&paths.config, &config)
                                .err()
                                .map(|error| error.to_string()),
                            false,
                        ),
                        PersistenceRequest::SaveConnections(connections) => (
                            paths.connections.clone(),
                            save_connections(&paths.connections, &connections)
                                .err()
                                .map(|error| error.to_string()),
                            false,
                        ),
                        PersistenceRequest::Shutdown => (paths.workspace.clone(), None, true),
                    };

                    let _ = proxy.send_event(AppEvent::PersistenceFinished { path, error });
                    if should_exit {
                        break;
                    }
                }
            })
            .map_err(|error| AetherError::Persistence(error.to_string()))?;

        Ok(Self {
            tx,
            join: Some(join),
        })
    }

    pub fn send(&self, request: PersistenceRequest) -> Result<(), AetherError> {
        self.tx
            .send(request)
            .map_err(|error| AetherError::Persistence(error.to_string()))
    }

    pub fn shutdown(mut self) -> Result<(), AetherError> {
        self.send(PersistenceRequest::Shutdown)?;
        if let Some(join) = self.join.take() {
            join.join()
                .map_err(|_| AetherError::Persistence("worker join failed".into()))?;
        }
        Ok(())
    }
}
