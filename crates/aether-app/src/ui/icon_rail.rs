use aether_core::Rect;

use crate::geometry::UiGeometry;
use crate::render::content::Theme;

use super::{UiScene, label_point, shift_color};

pub fn build(geometry: &UiGeometry, theme: &Theme, cell_width: f32, cell_height: f32) -> UiScene {
    let mut scene = UiScene::default();
    let rail_bg = shift_color(theme.background, 6);
    let active_bg = shift_color(theme.background, 28);
    let button_bg = shift_color(theme.background, 18);
    let fg = theme.foreground;

    scene.push_block(geometry.icon_rail, rail_bg, 1.0);

    let button_height = geometry.ssh_toggle_button.height;
    let gap = 8.0;
    let terminal_button = Rect::new(
        geometry.ssh_toggle_button.x,
        geometry.ssh_toggle_button.y + button_height + gap,
        geometry.ssh_toggle_button.width,
        button_height,
    );

    scene.push_block(geometry.ssh_toggle_button, active_bg, 1.0);
    scene.push_label(
        label_point(
            geometry.ssh_toggle_button,
            cell_width,
            cell_height,
            5.0,
            6.0,
        ),
        "SSH",
        fg,
        active_bg,
    );

    scene.push_block(terminal_button, button_bg, 1.0);
    scene.push_label(
        label_point(terminal_button, cell_width, cell_height, 4.0, 6.0),
        ">_",
        fg,
        button_bg,
    );

    scene.push_block(geometry.settings_button, button_bg, 1.0);
    scene.push_label(
        label_point(geometry.settings_button, cell_width, cell_height, 4.0, 6.0),
        "CFG",
        fg,
        button_bg,
    );

    scene
}
