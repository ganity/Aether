use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PaneId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

#[derive(Debug, Clone)]
pub struct IdAllocator {
    next_pane: u64,
    next_tab: u64,
}

impl IdAllocator {
    pub fn new() -> Self {
        Self {
            next_pane: 1,
            next_tab: 1,
        }
    }

    pub fn from_existing(
        panes: impl IntoIterator<Item = PaneId>,
        tabs: impl IntoIterator<Item = TabId>,
    ) -> Self {
        let next_pane = panes.into_iter().map(|id| id.0).max().unwrap_or(0) + 1;
        let next_tab = tabs.into_iter().map(|id| id.0).max().unwrap_or(0) + 1;

        Self {
            next_pane,
            next_tab,
        }
    }

    pub fn next_pane(&mut self) -> PaneId {
        let id = PaneId(self.next_pane);
        self.next_pane += 1;
        id
    }

    pub fn next_tab(&mut self) -> TabId {
        let id = TabId(self.next_tab);
        self.next_tab += 1;
        id
    }
}

impl Default for IdAllocator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocator_continues_after_restored_ids() {
        let mut ids = IdAllocator::from_existing([PaneId(2), PaneId(9)], [TabId(3), TabId(7)]);

        assert_eq!(ids.next_pane(), PaneId(10));
        assert_eq!(ids.next_tab(), TabId(8));
    }
}
