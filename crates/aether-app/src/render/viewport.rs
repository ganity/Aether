use alacritty_terminal::event::WindowSize;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::Column;

use aether_core::Rect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneViewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PaneViewport {
    pub fn from_top_left(rect: Rect, window_width: f32, window_height: f32) -> Self {
        let _ = window_width;
        let x = rect.x.max(0.0).round() as i32;
        let y = (window_height - rect.y - rect.height).max(0.0).round() as i32;
        let width = rect.width.max(0.0).round() as i32;
        let height = rect.height.max(0.0).round() as i32;

        Self {
            x,
            y,
            width,
            height,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub columns: usize,
    pub lines: usize,
}

impl TerminalSize {
    pub fn from_pixels(width: f32, height: f32, cell_width: f32, cell_height: f32) -> Self {
        let columns = if cell_width > 0.0 {
            (width / cell_width).floor() as usize
        } else {
            0
        };
        let lines = if cell_height > 0.0 {
            (height / cell_height).floor() as usize
        } else {
            0
        };

        Self {
            columns: columns.max(2),
            lines: lines.max(1),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeInfo {
    pub width: f32,
    pub height: f32,
    pub cell_width: f32,
    pub cell_height: f32,
    pub padding_x: f32,
    pub padding_y: f32,
    pub columns: usize,
    pub lines: usize,
}

impl SizeInfo {
    pub fn new(
        width: f32,
        height: f32,
        cell_width: f32,
        cell_height: f32,
        padding_x: f32,
        padding_y: f32,
    ) -> Self {
        let terminal = TerminalSize::from_pixels(
            (width - 2.0 * padding_x).max(0.0),
            (height - 2.0 * padding_y).max(0.0),
            cell_width,
            cell_height,
        );
        Self {
            width,
            height,
            cell_width,
            cell_height,
            padding_x,
            padding_y,
            columns: terminal.columns,
            lines: terminal.lines,
        }
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn cell_width(&self) -> f32 {
        self.cell_width
    }

    pub fn cell_height(&self) -> f32 {
        self.cell_height
    }

    pub fn padding_x(&self) -> f32 {
        self.padding_x
    }

    pub fn padding_y(&self) -> f32 {
        self.padding_y
    }

    pub fn last_column(&self) -> Column {
        Column(self.columns.saturating_sub(1))
    }
}

impl From<SizeInfo> for WindowSize {
    fn from(value: SizeInfo) -> Self {
        Self {
            num_cols: value.columns as u16,
            num_lines: value.lines as u16,
            cell_width: value.cell_width.round() as u16,
            cell_height: value.cell_height.round() as u16,
        }
    }
}

impl Dimensions for SizeInfo {
    fn columns(&self) -> usize {
        self.columns
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn total_lines(&self) -> usize {
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_uses_bottom_left_gl_origin() {
        let pane = Rect::new(40.0, 70.0, 800.0, 500.0);
        let viewport = PaneViewport::from_top_left(pane, 900.0, 700.0);
        assert_eq!(viewport.x, 40);
        assert_eq!(viewport.y, 130);
        assert_eq!(viewport.width, 800);
        assert_eq!(viewport.height, 500);
    }

    #[test]
    fn terminal_size_never_reports_zero_rows_or_columns() {
        let size = TerminalSize::from_pixels(5.0, 5.0, 9.0, 18.0);
        assert!(size.columns >= 2);
        assert!(size.lines >= 1);
    }
}
