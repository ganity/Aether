use alacritty_terminal::index::{Column, Point};

use aether_core::Rect;

use crate::render::content::Rgb;

pub mod icon_rail;
pub mod search_overlay;
pub mod ssh_drawer;
pub mod status_bar;
pub mod tab_bar;

#[derive(Debug, Clone, PartialEq)]
pub struct UiBlock {
    pub rect: Rect,
    pub color: Rgb,
    pub alpha: f32,
}

impl UiBlock {
    pub const fn new(rect: Rect, color: Rgb, alpha: f32) -> Self {
        Self { rect, color, alpha }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiLabel {
    pub point: Point<usize>,
    pub text: String,
    pub fg: Rgb,
    pub bg: Rgb,
}

impl UiLabel {
    pub fn new(point: Point<usize>, text: impl Into<String>, fg: Rgb, bg: Rgb) -> Self {
        Self {
            point,
            text: text.into(),
            fg,
            bg,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct UiScene {
    pub blocks: Vec<UiBlock>,
    pub labels: Vec<UiLabel>,
}

impl UiScene {
    pub fn extend(&mut self, other: Self) {
        self.blocks.extend(other.blocks);
        self.labels.extend(other.labels);
    }

    pub fn push_block(&mut self, rect: Rect, color: Rgb, alpha: f32) {
        self.blocks.push(UiBlock::new(rect, color, alpha));
    }

    pub fn push_label(&mut self, point: Point<usize>, text: impl Into<String>, fg: Rgb, bg: Rgb) {
        self.labels.push(UiLabel::new(point, text, fg, bg));
    }
}

pub fn shift_color(color: Rgb, delta: i16) -> Rgb {
    let (r, g, b) = color.as_tuple();
    let adjust = |channel: u8| -> u8 { (i16::from(channel) + delta).clamp(0, 255) as u8 };

    Rgb::new(adjust(r), adjust(g), adjust(b))
}

pub fn label_point(
    rect: Rect,
    cell_width: f32,
    cell_height: f32,
    inset_x: f32,
    inset_y: f32,
) -> Point<usize> {
    let column = if cell_width > 0.0 {
        ((rect.x + inset_x) / cell_width).floor().max(0.0) as usize
    } else {
        0
    };
    let line = if cell_height > 0.0 {
        ((rect.y + inset_y) / cell_height).floor().max(0.0) as usize
    } else {
        0
    };

    Point::new(line, Column(column))
}

pub fn truncate_label(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }

    let truncated: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{truncated}...")
}
