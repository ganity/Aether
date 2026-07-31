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
    let bar_bg = shift_color(theme.background, 10);
    let active_bg = shift_color(theme.background, 26);
    let inactive_bg = shift_color(theme.background, 18);
    let button_bg = shift_color(theme.background, 32);
    let fg = theme.foreground;

    scene.push_block(geometry.tab_bar, bar_bg, 1.0);
    scene.push_block(geometry.close_button, button_bg, 1.0);
    scene.push_label(
        label_point(geometry.close_button, cell_width, cell_height, 9.0, 6.0),
        "x",
        fg,
        button_bg,
    );
    scene.push_block(geometry.new_tab_button, button_bg, 1.0);
    scene.push_label(
        label_point(geometry.new_tab_button, cell_width, cell_height, 8.0, 6.0),
        "+",
        fg,
        button_bg,
    );

    let tabs_start = geometry.icon_rail.width + 8.0;
    let tabs_end = (geometry.close_button.x - 8.0).max(tabs_start);
    let available_width = (tabs_end - tabs_start).max(0.0);
    let tab_count = workspace.tabs.len().max(1);
    let slot_width = (available_width / tab_count as f32).clamp(72.0, 180.0);

    for (index, tab) in workspace.tabs.iter().enumerate() {
        let x = tabs_start + index as f32 * slot_width;
        if x >= tabs_end {
            break;
        }

        let width = (tabs_end - x).min(slot_width - 6.0).max(0.0);
        let rect = aether_core::Rect::new(x, 4.0, width, geometry.tab_bar.height - 8.0);
        let is_active = tab.id == workspace.active_tab;
        let color = if is_active { active_bg } else { inactive_bg };
        scene.push_block(rect, color, 1.0);
        scene.push_label(
            label_point(rect, cell_width, cell_height, 10.0, 6.0),
            tab_label(workspace, tab, index, rect.width, cell_width),
            fg,
            color,
        );
    }

    scene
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
