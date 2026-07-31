use std::collections::BTreeMap;
use std::path::PathBuf;

use aether_core::{
    LayoutNode, LocalSpec, PaneId, PaneSnapshot, SessionSpec, SessionState, TabId, TabSnapshot,
    WORKSPACE_SCHEMA_VERSION, Workspace, WorkspaceSnapshot,
};

#[test]
fn only_active_tab_starts_after_restore() {
    let snapshot = fixture_two_tab_snapshot();
    let (workspace, effects) = Workspace::restore(snapshot, local_spec("/bin/zsh")).unwrap();

    assert_eq!(
        effects.sessions_to_start.len(),
        workspace.active_tab().unwrap().root.leaves().len()
    );
    assert!(
        workspace
            .tabs
            .iter()
            .filter(|tab| tab.id != workspace.active_tab)
            .all(|tab| tab
                .root
                .leaves()
                .iter()
                .all(|pane| matches!(workspace.panes[pane].state, SessionState::Dormant)))
    );
}

#[test]
fn activating_dormant_tab_starts_only_that_tabs_sessions() {
    let snapshot = fixture_two_tab_snapshot();
    let (mut workspace, _) = Workspace::restore(snapshot, local_spec("/bin/zsh")).unwrap();

    let effects = workspace.activate_dormant_tab(TabId(2)).unwrap();

    assert_eq!(workspace.active_tab, TabId(2));
    assert_eq!(effects.sessions_to_start, vec![PaneId(2)]);
    assert!(matches!(
        workspace.panes[&PaneId(2)].state,
        SessionState::Starting
    ));
}

fn fixture_two_tab_snapshot() -> WorkspaceSnapshot {
    WorkspaceSnapshot {
        version: WORKSPACE_SCHEMA_VERSION,
        active_tab: TabId(1),
        tabs: vec![
            TabSnapshot {
                id: TabId(1),
                title_override: None,
                root: LayoutNode::Leaf(PaneId(1)),
                active_pane: PaneId(1),
            },
            TabSnapshot {
                id: TabId(2),
                title_override: Some("Dormant".into()),
                root: LayoutNode::Leaf(PaneId(2)),
                active_pane: PaneId(2),
            },
        ],
        panes: vec![
            PaneSnapshot {
                id: PaneId(1),
                spec: SessionSpec::Local(local_spec("/bin/zsh")),
                title: "Shell".into(),
                cwd: Some("/tmp/active".into()),
            },
            PaneSnapshot {
                id: PaneId(2),
                spec: SessionSpec::Local(local_spec("/bin/zsh")),
                title: "Dormant".into(),
                cwd: Some("/tmp/dormant".into()),
            },
        ],
    }
}

fn local_spec(program: &str) -> LocalSpec {
    LocalSpec {
        program: PathBuf::from(program),
        args: Vec::new(),
        cwd: None,
        env: BTreeMap::new(),
    }
}
