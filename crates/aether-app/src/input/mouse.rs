use std::cmp::min;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::term::{self, TermMode};
use winit::event::ElementState;
use winit::keyboard::ModifiersState;

use crate::render::SizeInfo;

pub fn viewport_point(size: &SizeInfo, display_offset: usize, x: f32, y: f32) -> Point {
    let x = x.max(0.0) as usize;
    let y = y.max(0.0) as usize;

    let column = x.saturating_sub(size.padding_x() as usize) / (size.cell_width() as usize);
    let column = min(Column(column), size.last_column());

    let line = y.saturating_sub(size.padding_y() as usize) / (size.cell_height() as usize);
    let line = min(line, size.bottommost_line().0 as usize);

    term::viewport_to_point(display_offset, Point::new(line, column))
}

pub fn cell_side(size: &SizeInfo, x: f32) -> Side {
    let offset = (x.max(0.0) - size.padding_x()).max(0.0) % size.cell_width().max(1.0);
    if offset > size.cell_width() / 2.0 {
        Side::Right
    } else {
        Side::Left
    }
}

pub fn mouse_report(
    mode: TermMode,
    point: Point,
    button: u8,
    state: ElementState,
    modifiers: ModifiersState,
) -> Option<Vec<u8>> {
    if point.line < 0 {
        return None;
    }

    let mut modifier_bits = 0;
    if modifiers.shift_key() {
        modifier_bits += 4;
    }
    if modifiers.alt_key() {
        modifier_bits += 8;
    }
    if modifiers.control_key() {
        modifier_bits += 16;
    }

    if mode.contains(TermMode::SGR_MOUSE) {
        Some(sgr_mouse_report(point, button + modifier_bits, state))
    } else if state == ElementState::Released {
        normal_mouse_report(
            point,
            3 + modifier_bits,
            mode.contains(TermMode::UTF8_MOUSE),
        )
    } else {
        normal_mouse_report(
            point,
            button + modifier_bits,
            mode.contains(TermMode::UTF8_MOUSE),
        )
    }
}

fn normal_mouse_report(point: Point, button: u8, utf8: bool) -> Option<Vec<u8>> {
    let Point { line, column } = point;
    let max_point = if utf8 { 2015 } else { 223 };
    if line >= max_point || column >= max_point {
        return None;
    }

    let mut msg = vec![b'\x1b', b'[', b'M', 32 + button];

    let mouse_pos_encode = |pos: usize| -> Vec<u8> {
        let pos = 32 + 1 + pos;
        let first = 0xC0 + pos / 64;
        let second = 0x80 + (pos & 63);
        vec![first as u8, second as u8]
    };

    if utf8 && column >= Column(95) {
        msg.extend(mouse_pos_encode(column.0));
    } else {
        msg.push(32 + 1 + column.0 as u8);
    }

    if utf8 && line >= 95 {
        msg.extend(mouse_pos_encode(line.0 as usize));
    } else {
        msg.push(32 + 1 + line.0 as u8);
    }

    Some(msg)
}

fn sgr_mouse_report(point: Point, button: u8, state: ElementState) -> Vec<u8> {
    let suffix = match state {
        ElementState::Pressed => 'M',
        ElementState::Released => 'm',
    };

    format!(
        "\x1b[<{};{};{}{}",
        button,
        point.column + 1,
        point.line + 1,
        suffix
    )
    .into_bytes()
}
