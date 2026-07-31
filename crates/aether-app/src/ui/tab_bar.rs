use aether_core::{Tab, Workspace};

use crate::geometry::UiGeometry;
use crate::render::content::Theme;

use super::{UiScene, label_point, shift_color, truncate_label};

pub fn build(
    geometry: &UiGeometry,
    workspace: &Workspace,
    theme: &Theme,
    cell_width: f32,
    cell_height: f32,
) -> UiScene {
    let mut scene = UiScene::default();
    let bar_bg = shift_color(theme.background, 5);
    let active_bg = shift_color(theme.background, 24);
    let inactive_bg = shift_color(theme.background, 11);
    let button_bg = shift_color(theme.background, 18);
    let fg = theme.foreground;
    let accent = theme.palette[4];
    let scale = geometry.scale_factor;

    scene.push_block(geometry.tab_bar, bar_bg, 1.0);
    scene.push_block(geometry.new_tab_button, button_bg, 1.0);
    scene.push_label(
        label_point(
            geometry.new_tab_button,
            cell_width,
            cell_height,
            15.0 * scale,
            11.0 * scale,
        ),
        "+",
        fg,
        button_bg,
    );
    push_split_button(
        &mut scene,
        geometry.split_horizontal_button,
        button_bg,
        fg,
        true,
        scale,
    );
    push_split_button(
        &mut scene,
        geometry.split_vertical_button,
        button_bg,
        fg,
        false,
        scale,
    );

    for ((index, tab), item) in workspace
        .tabs
        .iter()
        .enumerate()
        .zip(geometry.tab_items(workspace.tabs.len()))
    {
        let is_active = tab.id == workspace.active_tab;
        let color = if is_active { active_bg } else { inactive_bg };
        scene.push_block(item.rect, color, 1.0);
        if is_active {
            scene.push_block(
                aether_core::Rect::new(
                    item.rect.x,
                    item.rect.y + item.rect.height - 2.0 * scale,
                    item.rect.width,
                    2.0 * scale,
                ),
                accent,
                1.0,
            );
        }
        scene.push_label(
            label_point(
                item.rect,
                cell_width,
                cell_height,
                14.0 * scale,
                14.0 * scale,
            ),
            tab_label(
                workspace,
                tab,
                index,
                (item.rect.width - item.close_button.width - 12.0 * scale).max(0.0),
                cell_width,
            ),
            fg,
            color,
        );
        scene.push_label(
            label_point(
                item.close_button,
                cell_width,
                cell_height,
                9.0 * scale,
                6.0 * scale,
            ),
            "x",
            fg,
            color,
        );
    }

    scene
}

fn push_split_button(
    scene: &mut UiScene,
    rect: aether_core::Rect,
    background: crate::render::content::Rgb,
    foreground: crate::render::content::Rgb,
    left_right: bool,
    scale: f32,
) {
    scene.push_block(rect, background, 1.0);
    let frame = aether_core::Rect::new(
        rect.x + 10.0 * scale,
        rect.y + 10.0 * scale,
        rect.width - 20.0 * scale,
        rect.height - 20.0 * scale,
    );
    let stroke = 1.5 * scale;
    scene.push_block(
        aether_core::Rect::new(frame.x, frame.y, frame.width, stroke),
        foreground,
        1.0,
    );
    scene.push_block(
        aether_core::Rect::new(
            frame.x,
            frame.y + frame.height - stroke,
            frame.width,
            stroke,
        ),
        foreground,
        1.0,
    );
    scene.push_block(
        aether_core::Rect::new(frame.x, frame.y, stroke, frame.height),
        foreground,
        1.0,
    );
    scene.push_block(
        aether_core::Rect::new(
            frame.x + frame.width - stroke,
            frame.y,
            stroke,
            frame.height,
        ),
        foreground,
        1.0,
    );
    let divider = if left_right {
        aether_core::Rect::new(frame.x + frame.width / 2.0, frame.y, stroke, frame.height)
    } else {
        aether_core::Rect::new(frame.x, frame.y + frame.height / 2.0, frame.width, stroke)
    };
    scene.push_block(divider, foreground, 1.0);
}

fn tab_label(
    workspace: &Workspace,
    tab: &Tab,
    index: usize,
    width: f32,
    cell_width: f32,
) -> String {
    let title = tab
        .title_override
        .clone()
        .or_else(|| {
            workspace
                .panes
                .get(&tab.active_pane)
                .map(|pane| pane.title.clone())
        })
        .unwrap_or_else(|| format!("Tab {}", index + 1));

    let max_chars = if cell_width > 0.0 {
        (width / cell_width).floor().max(4.0) as usize
    } else {
        4
    };
    truncate_label(&title, max_chars)
}
