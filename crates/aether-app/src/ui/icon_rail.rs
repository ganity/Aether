use aether_core::Rect;

use crate::geometry::UiGeometry;
use crate::render::content::Theme;

use super::{UiScene, label_point, shift_color};

pub fn build(geometry: &UiGeometry, theme: &Theme, cell_width: f32, cell_height: f32) -> UiScene {
    let mut scene = UiScene::default();
    let rail_bg = shift_color(theme.background, 4);
    let active_bg = shift_color(theme.background, 22);
    let button_bg = shift_color(theme.background, 12);
    let fg = theme.foreground;
    let scale = geometry.scale_factor;

    scene.push_block(geometry.icon_rail, rail_bg, 1.0);

    let button_height = geometry.ssh_toggle_button.height;
    let terminal_button = Rect::new(
        geometry.ssh_toggle_button.x,
        geometry.tab_bar.height + 8.0 * scale,
        geometry.ssh_toggle_button.width,
        button_height,
    );

    scene.push_block(terminal_button, active_bg, 1.0);
    scene.push_label(
        label_point(
            terminal_button,
            cell_width,
            cell_height,
            17.0 * scale,
            18.0 * scale,
        ),
        ">_",
        fg,
        active_bg,
    );

    scene.push_block(geometry.ssh_toggle_button, button_bg, 1.0);
    scene.push_label(
        label_point(
            geometry.ssh_toggle_button,
            cell_width,
            cell_height,
            13.0 * scale,
            18.0 * scale,
        ),
        "SSH",
        fg,
        button_bg,
    );

    scene.push_block(geometry.settings_button, button_bg, 1.0);
    scene.push_label(
        label_point(
            geometry.settings_button,
            cell_width,
            cell_height,
            13.0 * scale,
            18.0 * scale,
        ),
        "CFG",
        fg,
        button_bg,
    );

    scene
}
