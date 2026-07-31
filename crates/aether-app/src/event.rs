use std::ops::RangeInclusive;
use std::path::PathBuf;

use alacritty_terminal::index::Point;

use aether_core::event::CoreEvent;

#[derive(Debug, Clone)]
pub enum AppEvent {
    Core(CoreEvent),
    PersistenceFinished {
        path: PathBuf,
        error: Option<String>,
    },
}

#[derive(Debug, Clone, Default)]
pub struct TerminalMatchState {
    matches: Vec<RangeInclusive<Point<usize>>>,
}

impl TerminalMatchState {
    pub fn new(matches: Vec<RangeInclusive<Point<usize>>>) -> Self {
        Self { matches }
    }

    pub fn contains(&self, point: &Point<usize>) -> bool {
        self.matches
            .iter()
            .any(|candidate| candidate.contains(point))
    }
}
