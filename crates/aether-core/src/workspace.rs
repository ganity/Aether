use std::collections::{HashMap, HashSet};

use crate::persistence::WorkspaceSnapshot;
use crate::{
    AetherError, Axis, Direction, IdAllocator, InsertSide, LayoutNode, LocalSpec, Pane, PaneId,
    SessionSpec, SessionState, SshSpec, TabId,
};

#[derive(Debug, Clone)]
pub struct Tab {
    pub id: TabId,
    pub title_override: Option<String>,
    pub root: LayoutNode,
    pub active_pane: PaneId,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceEffect {
    pub sessions_to_start: Vec<PaneId>,
    pub sessions_to_stop: Vec<PaneId>,
    pub panes_to_resize: Vec<PaneId>,
    pub save_snapshot: bool,
}

#[derive(Debug, Clone)]
pub enum WorkspaceAction {
    NewLocalTab,
    NewSshTab(SshSpec),
    ActivateTab(TabId),
    ActivatePane(PaneId),
    SplitActive(Axis),
    SplitActiveWith(SessionSpec, Axis),
    CloseTab(TabId),
    ClosePane(PaneId),
    ResizeSplit { path: Vec<usize>, ratio: f32 },
    ResizeActive(Direction),
    Focus(Direction),
}

pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active_tab: TabId,
    pub panes: HashMap<PaneId, Pane>,
    ids: IdAllocator,
    default_local_spec: LocalSpec,
}

impl Workspace {
    pub fn with_local_shell(spec: LocalSpec) -> Self {
        let mut ids = IdAllocator::new();
        let pane_id = ids.next_pane();
        let tab_id = ids.next_tab();
        let pane = Pane {
            id: pane_id,
            spec: SessionSpec::Local(spec.clone()),
            state: SessionState::Starting,
            title: "Shell".into(),
            cwd: spec.cwd.clone(),
        };

        Self {
            tabs: vec![Tab {
                id: tab_id,
                title_override: None,
                root: LayoutNode::Leaf(pane_id),
                active_pane: pane_id,
            }],
            active_tab: tab_id,
            panes: HashMap::from([(pane_id, pane)]),
            ids,
            default_local_spec: spec,
        }
    }

    pub fn apply(&mut self, action: WorkspaceAction) -> Result<WorkspaceEffect, AetherError> {
        let mut effect = match action {
            WorkspaceAction::NewLocalTab => {
                self.open_tab(SessionSpec::Local(self.default_local_spec.clone()))
            }
            WorkspaceAction::NewSshTab(spec) => self.open_tab(SessionSpec::Ssh(spec)),
            WorkspaceAction::ActivateTab(tab) => self.activate_tab_internal(tab)?,
            WorkspaceAction::ActivatePane(pane) => self.activate_pane_internal(pane)?,
            WorkspaceAction::SplitActive(axis) => {
                let spec = self.derived_split_spec()?;
                self.split_active_with(spec, axis)?
            }
            WorkspaceAction::SplitActiveWith(spec, axis) => self.split_active_with(spec, axis)?,
            WorkspaceAction::CloseTab(tab) => self.close_tab(tab)?,
            WorkspaceAction::ClosePane(pane) => self.close_pane(pane)?,
            WorkspaceAction::ResizeSplit { path, ratio } => self.resize_split(path, ratio)?,
            WorkspaceAction::ResizeActive(direction) => self.resize_active(direction)?,
            WorkspaceAction::Focus(direction) => self.focus(direction)?,
        };

        dedupe(&mut effect.sessions_to_start);
        dedupe(&mut effect.sessions_to_stop);
        dedupe(&mut effect.panes_to_resize);
        Ok(effect)
    }

    pub fn active_pane(&self) -> Option<&Pane> {
        let pane_id = self.active_tab()?.active_pane;
        self.panes.get(&pane_id)
    }

    pub fn active_pane_mut(&mut self) -> Option<&mut Pane> {
        let pane_id = self.active_tab()?.active_pane;
        self.panes.get_mut(&pane_id)
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == self.active_tab)
    }

    pub fn activate_dormant_tab(&mut self, tab: TabId) -> Result<WorkspaceEffect, AetherError> {
        self.activate_tab_internal(tab)
    }

    pub fn restore(
        snapshot: WorkspaceSnapshot,
        default_local_spec: LocalSpec,
    ) -> Result<(Self, WorkspaceEffect), AetherError> {
        if snapshot.tabs.is_empty() {
            return Err(AetherError::Persistence(
                "workspace snapshot has no tabs".into(),
            ));
        }

        let active_index = snapshot
            .tabs
            .iter()
            .position(|tab| tab.id == snapshot.active_tab)
            .ok_or_else(|| {
                AetherError::Persistence("workspace snapshot missing active tab".into())
            })?;

        let mut seen_tabs = HashSet::new();
        let mut seen_panes = HashSet::new();
        let mut panes_by_id = HashMap::new();

        for pane in &snapshot.panes {
            if !seen_panes.insert(pane.id) {
                return Err(AetherError::Persistence(
                    "workspace snapshot has duplicate panes".into(),
                ));
            }
            panes_by_id.insert(pane.id, pane);
        }

        let mut referenced = HashSet::new();
        let mut active_leaves = Vec::new();

        for (index, tab) in snapshot.tabs.iter().enumerate() {
            if !seen_tabs.insert(tab.id) {
                return Err(AetherError::Persistence(
                    "workspace snapshot has duplicate tabs".into(),
                ));
            }

            if !tab.root.validate_ratios() {
                return Err(AetherError::Persistence(
                    "workspace snapshot has invalid ratios".into(),
                ));
            }

            let leaves = tab.root.leaves();
            if !leaves.contains(&tab.active_pane) {
                return Err(AetherError::Persistence(
                    "workspace snapshot active pane is not part of its tab".into(),
                ));
            }

            let mut local_seen = HashSet::new();
            for leaf in &leaves {
                if !local_seen.insert(*leaf) || !referenced.insert(*leaf) {
                    return Err(AetherError::Persistence(
                        "workspace snapshot has duplicate pane references".into(),
                    ));
                }
                if !panes_by_id.contains_key(leaf) {
                    return Err(AetherError::Persistence(
                        "workspace snapshot references an unknown pane".into(),
                    ));
                }
            }

            if index == active_index {
                active_leaves = leaves;
            }
        }

        if referenced.len() != snapshot.panes.len() {
            return Err(AetherError::Persistence(
                "workspace snapshot has unreferenced panes".into(),
            ));
        }

        let ids = IdAllocator::from_existing(
            snapshot.panes.iter().map(|pane| pane.id),
            snapshot.tabs.iter().map(|tab| tab.id),
        );
        let active_set: HashSet<_> = active_leaves.iter().copied().collect();
        let mut panes = HashMap::new();

        for pane in snapshot.panes {
            let state = if active_set.contains(&pane.id) {
                SessionState::Starting
            } else {
                SessionState::Dormant
            };

            panes.insert(
                pane.id,
                Pane {
                    id: pane.id,
                    spec: pane.spec,
                    state,
                    title: pane.title,
                    cwd: pane.cwd,
                },
            );
        }

        let workspace = Self {
            tabs: snapshot
                .tabs
                .into_iter()
                .map(|tab| Tab {
                    id: tab.id,
                    title_override: tab.title_override,
                    root: tab.root,
                    active_pane: tab.active_pane,
                })
                .collect(),
            active_tab: snapshot.active_tab,
            panes,
            ids,
            default_local_spec,
        };

        Ok((
            workspace,
            WorkspaceEffect {
                sessions_to_start: active_leaves,
                ..WorkspaceEffect::default()
            },
        ))
    }

    fn open_tab(&mut self, spec: SessionSpec) -> WorkspaceEffect {
        let pane_id = self.ids.next_pane();
        let tab_id = self.ids.next_tab();
        let pane = pane_from_spec(pane_id, spec, SessionState::Starting);

        self.panes.insert(pane_id, pane);
        self.tabs.push(Tab {
            id: tab_id,
            title_override: None,
            root: LayoutNode::Leaf(pane_id),
            active_pane: pane_id,
        });
        self.active_tab = tab_id;

        WorkspaceEffect {
            sessions_to_start: vec![pane_id],
            panes_to_resize: vec![pane_id],
            save_snapshot: true,
            ..WorkspaceEffect::default()
        }
    }

    fn activate_tab_internal(&mut self, tab: TabId) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .tab_index(tab)
            .ok_or_else(|| AetherError::Layout(format!("tab {tab:?} not found")))?;
        self.active_tab = tab;

        let leaves = self.tabs[tab_index].root.leaves();
        let mut effect = WorkspaceEffect::default();

        for leaf in leaves {
            if let Some(pane) = self.panes.get_mut(&leaf) {
                if matches!(pane.state, SessionState::Dormant) {
                    pane.state = SessionState::Starting;
                    effect.sessions_to_start.push(leaf);
                }
            }
        }

        Ok(effect)
    }

    fn activate_pane_internal(&mut self, pane: PaneId) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .tab_index_for_pane(pane)
            .ok_or_else(|| AetherError::Layout(format!("pane {pane:?} not found")))?;
        let tab_id = self.tabs[tab_index].id;
        let mut effect = self.activate_tab_internal(tab_id)?;
        self.tabs[tab_index].active_pane = pane;
        effect.save_snapshot = false;
        Ok(effect)
    }

    fn derived_split_spec(&self) -> Result<SessionSpec, AetherError> {
        let pane = self
            .active_pane()
            .ok_or_else(|| AetherError::Layout("no active pane".into()))?;

        Ok(match &pane.spec {
            SessionSpec::Local(local) => {
                let mut next = local.clone();
                next.cwd = pane.cwd.clone().or_else(|| local.cwd.clone());
                SessionSpec::Local(next)
            }
            SessionSpec::Ssh(_) => SessionSpec::Local(self.default_local_spec.clone()),
        })
    }

    fn split_active_with(
        &mut self,
        spec: SessionSpec,
        axis: Axis,
    ) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .active_tab_index()
            .ok_or_else(|| AetherError::Layout("no active tab".into()))?;
        let active_pane = self.tabs[tab_index].active_pane;
        let new_pane_id = self.ids.next_pane();
        let pane = pane_from_spec(new_pane_id, spec, SessionState::Starting);

        self.tabs[tab_index]
            .root
            .split(active_pane, new_pane_id, axis, InsertSide::After)?;
        self.tabs[tab_index].active_pane = new_pane_id;
        self.panes.insert(new_pane_id, pane);

        Ok(WorkspaceEffect {
            sessions_to_start: vec![new_pane_id],
            panes_to_resize: vec![active_pane, new_pane_id],
            save_snapshot: true,
            ..WorkspaceEffect::default()
        })
    }

    fn close_pane(&mut self, pane: PaneId) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .tab_index_for_pane(pane)
            .ok_or_else(|| AetherError::Layout(format!("pane {pane:?} not found")))?;
        let tab_id = self.tabs[tab_index].id;
        let leaves = self.tabs[tab_index].root.leaves();
        let mut effect = WorkspaceEffect {
            sessions_to_stop: vec![pane],
            save_snapshot: true,
            ..WorkspaceEffect::default()
        };

        if leaves.len() == 1 {
            self.panes.remove(&pane);
            let was_active_tab = self.active_tab == tab_id;
            self.tabs.remove(tab_index);

            if self.tabs.is_empty() {
                let replacement =
                    self.open_tab(SessionSpec::Local(self.default_local_spec.clone()));
                merge_effect(&mut effect, replacement);
                return Ok(effect);
            }

            if was_active_tab {
                let next_index = if tab_index < self.tabs.len() {
                    tab_index
                } else {
                    self.tabs.len() - 1
                };
                let next_tab = self.tabs[next_index].id;
                let activation = self.activate_tab_internal(next_tab)?;
                effect
                    .panes_to_resize
                    .extend(self.tabs[next_index].root.leaves());
                merge_effect(&mut effect, activation);
            }

            return Ok(effect);
        }

        let was_active_pane = self.tabs[tab_index].active_pane == pane;
        let next_active = if was_active_pane {
            next_leaf(&leaves, pane)
        } else {
            None
        };

        self.tabs[tab_index].root.remove(pane)?;
        self.panes.remove(&pane);
        if let Some(next_active) = next_active {
            self.tabs[tab_index].active_pane = next_active;
        }
        effect
            .panes_to_resize
            .extend(self.tabs[tab_index].root.leaves());

        Ok(effect)
    }

    fn close_tab(&mut self, tab: TabId) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .tab_index(tab)
            .ok_or_else(|| AetherError::Layout(format!("tab {tab:?} not found")))?;
        let panes = self.tabs[tab_index].root.leaves();
        let was_active_tab = self.active_tab == tab;
        let mut effect = WorkspaceEffect {
            sessions_to_stop: panes.clone(),
            save_snapshot: true,
            ..WorkspaceEffect::default()
        };

        for pane in panes {
            self.panes.remove(&pane);
        }
        self.tabs.remove(tab_index);

        if self.tabs.is_empty() {
            let replacement = self.open_tab(SessionSpec::Local(self.default_local_spec.clone()));
            merge_effect(&mut effect, replacement);
            return Ok(effect);
        }

        if was_active_tab {
            let next_index = tab_index.min(self.tabs.len() - 1);
            let next_tab = self.tabs[next_index].id;
            let activation = self.activate_tab_internal(next_tab)?;
            effect
                .panes_to_resize
                .extend(self.tabs[next_index].root.leaves());
            merge_effect(&mut effect, activation);
        }

        Ok(effect)
    }

    fn resize_split(
        &mut self,
        path: Vec<usize>,
        ratio: f32,
    ) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .active_tab_index()
            .ok_or_else(|| AetherError::Layout("no active tab".into()))?;
        self.tabs[tab_index].root.set_ratio(&path, ratio)?;

        Ok(WorkspaceEffect {
            panes_to_resize: self.tabs[tab_index].root.leaves(),
            save_snapshot: true,
            ..WorkspaceEffect::default()
        })
    }

    fn resize_active(&mut self, direction: Direction) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .active_tab_index()
            .ok_or_else(|| AetherError::Layout("no active tab".into()))?;
        let active_pane = self.tabs[tab_index].active_pane;
        let changed = self.tabs[tab_index]
            .root
            .expand_toward(active_pane, direction, 0.05)?;

        Ok(if changed {
            WorkspaceEffect {
                panes_to_resize: self.tabs[tab_index].root.leaves(),
                save_snapshot: true,
                ..WorkspaceEffect::default()
            }
        } else {
            WorkspaceEffect::default()
        })
    }

    fn focus(&mut self, direction: Direction) -> Result<WorkspaceEffect, AetherError> {
        let tab_index = self
            .active_tab_index()
            .ok_or_else(|| AetherError::Layout("no active tab".into()))?;
        let active_pane = self.tabs[tab_index].active_pane;

        if let Some(next) = self.tabs[tab_index].root.neighbor(
            active_pane,
            direction,
            crate::Rect::new(0.0, 0.0, 1000.0, 1000.0),
        ) {
            self.tabs[tab_index].active_pane = next;
        }

        Ok(WorkspaceEffect::default())
    }

    fn tab_index(&self, tab: TabId) -> Option<usize> {
        self.tabs.iter().position(|item| item.id == tab)
    }

    fn active_tab_index(&self) -> Option<usize> {
        self.tab_index(self.active_tab)
    }

    fn tab_index_for_pane(&self, pane: PaneId) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.root.leaves().contains(&pane))
    }
}

fn pane_from_spec(id: PaneId, spec: SessionSpec, state: SessionState) -> Pane {
    let title = match &spec {
        SessionSpec::Local(_) => "Shell".into(),
        SessionSpec::Ssh(spec) => spec.host.clone(),
    };
    let cwd = match &spec {
        SessionSpec::Local(spec) => spec.cwd.clone(),
        SessionSpec::Ssh(_) => None,
    };

    Pane {
        id,
        spec,
        state,
        title,
        cwd,
    }
}

fn next_leaf(leaves: &[PaneId], current: PaneId) -> Option<PaneId> {
    let index = leaves.iter().position(|pane| *pane == current)?;
    leaves.get(index + 1).copied().or_else(|| {
        index
            .checked_sub(1)
            .and_then(|previous| leaves.get(previous).copied())
    })
}

fn merge_effect(target: &mut WorkspaceEffect, source: WorkspaceEffect) {
    target.sessions_to_start.extend(source.sessions_to_start);
    target.sessions_to_stop.extend(source.sessions_to_stop);
    target.panes_to_resize.extend(source.panes_to_resize);
    target.save_snapshot |= source.save_snapshot;
}

fn dedupe(values: &mut Vec<PaneId>) {
    let mut seen = HashSet::new();
    values.retain(|value| seen.insert(*value));
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::{Axis, LocalSpec, SessionSpec};

    #[test]
    fn closing_last_tab_creates_local_replacement() {
        let mut workspace = Workspace::with_local_shell(local_spec("/bin/zsh"));
        let active = workspace.active_pane().unwrap().id;
        workspace.apply(WorkspaceAction::ClosePane(active)).unwrap();

        assert_eq!(workspace.tabs.len(), 1);
        assert!(matches!(
            &workspace.active_pane().unwrap().spec,
            SessionSpec::Local(_)
        ));
    }

    #[test]
    fn closing_tab_stops_all_of_its_panes_and_activates_neighbor() {
        let mut workspace = Workspace::with_local_shell(local_spec("/bin/zsh"));
        let first_tab = workspace.active_tab;
        workspace.apply(WorkspaceAction::NewLocalTab).unwrap();
        let closing_tab = workspace.active_tab;
        workspace
            .apply(WorkspaceAction::SplitActive(Axis::Horizontal))
            .unwrap();
        let closing_panes = workspace.active_tab().unwrap().root.leaves();

        let effect = workspace
            .apply(WorkspaceAction::CloseTab(closing_tab))
            .unwrap();

        assert_eq!(workspace.tabs.len(), 1);
        assert_eq!(workspace.active_tab, first_tab);
        assert!(
            closing_panes
                .iter()
                .all(|pane| effect.sessions_to_stop.contains(pane))
        );
        assert!(
            closing_panes
                .iter()
                .all(|pane| !workspace.panes.contains_key(pane))
        );
    }

    #[test]
    fn split_inherits_active_pane_cwd() {
        let mut workspace = Workspace::with_local_shell(local_spec("/bin/zsh"));
        workspace.active_pane_mut().unwrap().cwd = Some("/tmp/project".into());
        workspace
            .apply(WorkspaceAction::SplitActive(Axis::Horizontal))
            .unwrap();

        assert_eq!(
            workspace.active_pane().unwrap().cwd.as_deref(),
            Some(Path::new("/tmp/project"))
        );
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
