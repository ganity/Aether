pub mod config;
pub mod error;
pub mod event;
pub mod ids;
pub mod layout;
pub mod osc7;
pub mod persistence;
pub mod reconnect;
pub mod session;
pub mod ssh;
pub mod ssh_config;
pub mod terminal;
pub mod terminal_io;
pub mod workspace;

pub use config::{
    AppConfig, AppPaths, ReconnectConfig, SshRuntimeConfig, TerminalConfig, ThemeConfig,
    load_config, load_or_create_config, save_config,
};
pub use error::AetherError;
pub use ids::{IdAllocator, PaneId, TabId};
pub use layout::{Axis, Direction, InsertSide, LayoutNode, Rect};
pub use persistence::{
    PaneSnapshot, TabSnapshot, WORKSPACE_SCHEMA_VERSION, WorkspaceSnapshot, WorkspaceStore,
    atomic_write,
};
pub use reconnect::{ReconnectDecision, ReconnectPolicy, classify_ssh_exit, terminal_tail};
pub use session::{
    DisconnectReason, LocalSpec, Pane, SessionFailure, SessionSpec, SessionState, SshSpec,
};
pub use ssh::{
    ConnectionsFile, SshCommand, SshProfile, build_ssh_command, load_connections, save_connections,
};
pub use ssh_config::{discover_hosts, parse_literal_hosts};
pub use workspace::{Tab, Workspace, WorkspaceAction, WorkspaceEffect};
