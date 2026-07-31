use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::{AetherError, PaneId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertSide {
    Before,
    After,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    fn center(self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LayoutNode {
    Leaf(PaneId),
    Split {
        axis: Axis,
        ratio: f32,
        first: Box<LayoutNode>,
        second: Box<LayoutNode>,
    },
}

impl LayoutNode {
    pub fn split_pair(first: PaneId, second: PaneId, axis: Axis) -> Self {
        Self::Split {
            axis,
            ratio: 0.5,
            first: Box::new(Self::Leaf(first)),
            second: Box::new(Self::Leaf(second)),
        }
    }

    pub fn split(
        &mut self,
        target: PaneId,
        new_pane: PaneId,
        axis: Axis,
        side: InsertSide,
    ) -> Result<(), AetherError> {
        if self.split_inner(target, new_pane, axis, side) {
            Ok(())
        } else {
            Err(AetherError::Layout(format!("pane {target:?} not found")))
        }
    }

    pub fn remove(&mut self, pane: PaneId) -> Result<(), AetherError> {
        if matches!(self, Self::Leaf(id) if *id == pane) {
            return Err(AetherError::Layout("cannot remove the last pane".into()));
        }

        match self.remove_inner(pane) {
            RemoveStatus::NotFound => Err(AetherError::Layout(format!("pane {pane:?} not found"))),
            RemoveStatus::RemovedLeaf => {
                Err(AetherError::Layout("cannot remove the last pane".into()))
            }
            RemoveStatus::Updated => Ok(()),
        }
    }

    pub fn set_ratio(&mut self, path: &[usize], ratio: f32) -> Result<(), AetherError> {
        if !ratio.is_finite() {
            return Err(AetherError::Layout("ratio must be finite".into()));
        }

        let node = self
            .node_mut(path)
            .ok_or_else(|| AetherError::Layout("invalid layout path".into()))?;

        match node {
            Self::Split { ratio: current, .. } => {
                *current = clamp_ratio(ratio);
                Ok(())
            }
            Self::Leaf(_) => Err(AetherError::Layout(
                "path does not reference a split".into(),
            )),
        }
    }

    pub fn ratio(&self) -> Option<f32> {
        match self {
            Self::Leaf(_) => None,
            Self::Split { ratio, .. } => Some(*ratio),
        }
    }

    pub fn leaves(&self) -> Vec<PaneId> {
        let mut leaves = Vec::new();
        self.collect_leaves(&mut leaves);
        leaves
    }

    pub fn pane_rects(&self, bounds: Rect) -> HashMap<PaneId, Rect> {
        let mut rects = HashMap::new();
        self.fill_rects(bounds, &mut rects);
        rects
    }

    pub fn neighbor(&self, pane: PaneId, direction: Direction, bounds: Rect) -> Option<PaneId> {
        let rects = self.pane_rects(bounds);
        let current = rects.get(&pane)?;
        let (current_x, current_y) = current.center();

        rects
            .into_iter()
            .filter(|(candidate, _)| *candidate != pane)
            .filter_map(|(candidate, rect)| {
                let (center_x, center_y) = rect.center();
                let matches_direction = match direction {
                    Direction::Left => center_x < current_x,
                    Direction::Right => center_x > current_x,
                    Direction::Up => center_y < current_y,
                    Direction::Down => center_y > current_y,
                };

                if !matches_direction {
                    return None;
                }

                let (primary, secondary) = match direction {
                    Direction::Left | Direction::Right => {
                        ((center_x - current_x).abs(), (center_y - current_y).abs())
                    }
                    Direction::Up | Direction::Down => {
                        ((center_y - current_y).abs(), (center_x - current_x).abs())
                    }
                };

                Some((candidate, primary, secondary))
            })
            .min_by(|left, right| {
                left.1
                    .total_cmp(&right.1)
                    .then_with(|| left.2.total_cmp(&right.2))
            })
            .map(|(candidate, _, _)| candidate)
    }

    pub fn expand_toward(
        &mut self,
        pane: PaneId,
        direction: Direction,
        delta: f32,
    ) -> Result<bool, AetherError> {
        let path = self
            .path_to_pane(pane)
            .ok_or_else(|| AetherError::Layout(format!("pane {pane:?} not found")))?;
        let delta = delta.abs();

        for depth in (0..path.len()).rev() {
            let side = path[depth];
            let ancestor_path = &path[..depth];
            let node = self
                .node_mut(ancestor_path)
                .ok_or_else(|| AetherError::Layout("invalid layout path".into()))?;

            let Self::Split { axis, ratio, .. } = node else {
                continue;
            };

            let adjustment = match (*axis, side, direction) {
                (Axis::Horizontal, 0, Direction::Right) => Some(delta),
                (Axis::Horizontal, 1, Direction::Left) => Some(-delta),
                (Axis::Vertical, 0, Direction::Down) => Some(delta),
                (Axis::Vertical, 1, Direction::Up) => Some(-delta),
                _ => None,
            };

            if let Some(adjustment) = adjustment {
                *ratio = clamp_ratio(*ratio + adjustment);
                return Ok(true);
            }
        }

        Ok(false)
    }

    pub fn validate_ratios(&self) -> bool {
        match self {
            Self::Leaf(_) => true,
            Self::Split {
                ratio,
                first,
                second,
                ..
            } => {
                ratio.is_finite()
                    && (0.1..=0.9).contains(ratio)
                    && first.validate_ratios()
                    && second.validate_ratios()
            }
        }
    }

    fn split_inner(
        &mut self,
        target: PaneId,
        new_pane: PaneId,
        axis: Axis,
        side: InsertSide,
    ) -> bool {
        match self {
            Self::Leaf(id) if *id == target => {
                let existing = *id;
                let (first, second) = match side {
                    InsertSide::Before => (new_pane, existing),
                    InsertSide::After => (existing, new_pane),
                };

                *self = Self::split_pair(first, second, axis);
                true
            }
            Self::Leaf(_) => false,
            Self::Split { first, second, .. } => {
                first.split_inner(target, new_pane, axis, side)
                    || second.split_inner(target, new_pane, axis, side)
            }
        }
    }

    fn remove_inner(&mut self, pane: PaneId) -> RemoveStatus {
        match self {
            Self::Leaf(id) if *id == pane => RemoveStatus::RemovedLeaf,
            Self::Leaf(_) => RemoveStatus::NotFound,
            Self::Split { first, second, .. } => match first.remove_inner(pane) {
                RemoveStatus::RemovedLeaf => {
                    *self = (**second).clone();
                    RemoveStatus::Updated
                }
                RemoveStatus::Updated => RemoveStatus::Updated,
                RemoveStatus::NotFound => match second.remove_inner(pane) {
                    RemoveStatus::RemovedLeaf => {
                        *self = (**first).clone();
                        RemoveStatus::Updated
                    }
                    status => status,
                },
            },
        }
    }

    fn collect_leaves(&self, leaves: &mut Vec<PaneId>) {
        match self {
            Self::Leaf(id) => leaves.push(*id),
            Self::Split { first, second, .. } => {
                first.collect_leaves(leaves);
                second.collect_leaves(leaves);
            }
        }
    }

    fn fill_rects(&self, bounds: Rect, rects: &mut HashMap<PaneId, Rect>) {
        match self {
            Self::Leaf(id) => {
                rects.insert(*id, bounds);
            }
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => match axis {
                Axis::Horizontal => {
                    let first_width = bounds.width * *ratio;
                    let second_width = bounds.width - first_width;
                    first.fill_rects(
                        Rect::new(bounds.x, bounds.y, first_width, bounds.height),
                        rects,
                    );
                    second.fill_rects(
                        Rect::new(
                            bounds.x + first_width,
                            bounds.y,
                            second_width,
                            bounds.height,
                        ),
                        rects,
                    );
                }
                Axis::Vertical => {
                    let first_height = bounds.height * *ratio;
                    let second_height = bounds.height - first_height;
                    first.fill_rects(
                        Rect::new(bounds.x, bounds.y, bounds.width, first_height),
                        rects,
                    );
                    second.fill_rects(
                        Rect::new(
                            bounds.x,
                            bounds.y + first_height,
                            bounds.width,
                            second_height,
                        ),
                        rects,
                    );
                }
            },
        }
    }

    fn path_to_pane(&self, pane: PaneId) -> Option<Vec<usize>> {
        let mut path = Vec::new();
        if self.collect_path(pane, &mut path) {
            Some(path)
        } else {
            None
        }
    }

    fn collect_path(&self, pane: PaneId, path: &mut Vec<usize>) -> bool {
        match self {
            Self::Leaf(id) => *id == pane,
            Self::Split { first, second, .. } => {
                path.push(0);
                if first.collect_path(pane, path) {
                    return true;
                }
                path.pop();

                path.push(1);
                if second.collect_path(pane, path) {
                    return true;
                }
                path.pop();

                false
            }
        }
    }

    fn node_mut(&mut self, path: &[usize]) -> Option<&mut LayoutNode> {
        let mut current = self;

        for index in path {
            current = match current {
                Self::Split { first, second, .. } => match index {
                    0 => first.as_mut(),
                    1 => second.as_mut(),
                    _ => return None,
                },
                Self::Leaf(_) => return None,
            };
        }

        Some(current)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RemoveStatus {
    NotFound,
    RemovedLeaf,
    Updated,
}

fn clamp_ratio(ratio: f32) -> f32 {
    ratio.clamp(0.1, 0.9)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::PaneId;

    #[test]
    fn split_and_remove_collapses_parent() {
        let mut root = LayoutNode::Leaf(PaneId(1));
        root.split(PaneId(1), PaneId(2), Axis::Horizontal, InsertSide::After)
            .unwrap();
        assert_eq!(root.leaves(), vec![PaneId(1), PaneId(2)]);

        root.remove(PaneId(2)).unwrap();
        assert_eq!(root, LayoutNode::Leaf(PaneId(1)));
    }

    #[test]
    fn ratio_is_clamped() {
        let mut root = LayoutNode::split_pair(PaneId(1), PaneId(2), Axis::Vertical);
        root.set_ratio(&[], 0.99).unwrap();
        assert_eq!(root.ratio(), Some(0.9));
    }

    #[test]
    fn neighbor_uses_computed_rectangles() {
        let root = LayoutNode::split_pair(PaneId(1), PaneId(2), Axis::Horizontal);
        assert_eq!(
            root.neighbor(
                PaneId(1),
                Direction::Right,
                Rect::new(0.0, 0.0, 1000.0, 600.0)
            ),
            Some(PaneId(2)),
        );
    }

    #[test]
    fn active_pane_expands_toward_adjacent_divider() {
        let mut root = LayoutNode::split_pair(PaneId(1), PaneId(2), Axis::Horizontal);
        assert!(
            root.expand_toward(PaneId(2), Direction::Left, 0.05)
                .unwrap()
        );
        assert_eq!(root.ratio(), Some(0.45));
    }

    #[test]
    fn layout_operations_preserve_unique_leaves_and_valid_ratios() {
        let mut root = LayoutNode::split_pair(PaneId(1), PaneId(2), Axis::Horizontal);
        root.split(PaneId(1), PaneId(3), Axis::Vertical, InsertSide::After)
            .unwrap();
        root.split(PaneId(2), PaneId(4), Axis::Vertical, InsertSide::Before)
            .unwrap();
        root.remove(PaneId(3)).unwrap();

        let bounds = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let mut unique = HashSet::new();

        assert!(root.leaves().iter().all(|id| unique.insert(*id)));
        assert!(root.validate_ratios());
        assert_eq!(root.pane_rects(bounds).len(), root.leaves().len());
    }
}
