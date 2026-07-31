use aether_core::Rect;

pub const DEFAULT_WINDOW_WIDTH: f32 = 1200.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 800.0;
pub const DEFAULT_PADDING_X: f32 = 8.0;
pub const DEFAULT_PADDING_Y: f32 = 8.0;
pub const TAB_BAR_HEIGHT: f32 = 34.0;
pub const ICON_RAIL_WIDTH: f32 = 40.0;
pub const STATUS_BAR_HEIGHT: f32 = 24.0;
pub const SSH_DRAWER_WIDTH: f32 = 280.0;
pub const SPLIT_DIVIDER_WIDTH: f32 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeTarget {
    NewTab,
    CloseActive,
    ToggleSshDrawer,
    OpenConfigDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiGeometry {
    pub window: Rect,
    pub terminal_area: Rect,
    pub icon_rail: Rect,
    pub tab_bar: Rect,
    pub status_bar: Rect,
    pub new_tab_button: Rect,
    pub close_button: Rect,
    pub ssh_toggle_button: Rect,
    pub settings_button: Rect,
    pub ssh_drawer: Option<Rect>,
}

impl UiGeometry {
    pub fn compute(size: Size, ssh_drawer_open: bool) -> Self {
        let window = Rect::new(0.0, 0.0, size.width.max(0.0), size.height.max(0.0));
        let tab_bar = Rect::new(0.0, 0.0, window.width, TAB_BAR_HEIGHT.min(window.height));
        let status_bar_height = STATUS_BAR_HEIGHT.min((window.height - tab_bar.height).max(0.0));
        let status_bar = Rect::new(
            0.0,
            (window.height - status_bar_height).max(0.0),
            window.width,
            status_bar_height,
        );
        let content_height = (window.height - tab_bar.height - status_bar.height).max(0.0);
        let icon_rail_width = ICON_RAIL_WIDTH.min(window.width);
        let icon_rail = Rect::new(0.0, tab_bar.height, icon_rail_width, content_height);
        let terminal_area = Rect::new(
            icon_rail.width,
            tab_bar.height,
            (window.width - icon_rail.width).max(0.0),
            content_height,
        );

        let button_height = (TAB_BAR_HEIGHT - 8.0).max(0.0);
        let button_width = 28.0_f32.min(window.width.max(0.0));
        let top_button_y = ((TAB_BAR_HEIGHT - button_height) / 2.0).max(0.0);
        let new_tab_button = Rect::new(
            (window.width - button_width - 8.0).max(0.0),
            top_button_y,
            button_width,
            button_height,
        );
        let close_button = Rect::new(
            (new_tab_button.x - button_width - 6.0).max(0.0),
            top_button_y,
            button_width,
            button_height,
        );

        let rail_button_size = (icon_rail.width - 8.0).max(0.0);
        let ssh_toggle_button = Rect::new(
            4.0_f32.min(icon_rail.width),
            tab_bar.height + 4.0,
            rail_button_size,
            rail_button_size.min(32.0),
        );
        let settings_button = Rect::new(
            ssh_toggle_button.x,
            ssh_toggle_button.y + ssh_toggle_button.height + 8.0 + ssh_toggle_button.height + 8.0,
            ssh_toggle_button.width,
            ssh_toggle_button.height,
        );

        let ssh_drawer = ssh_drawer_open.then(|| {
            let drawer_width = SSH_DRAWER_WIDTH.min(terminal_area.width).max(0.0);
            Rect::new(
                terminal_area.x + terminal_area.width - drawer_width,
                terminal_area.y,
                drawer_width,
                terminal_area.height,
            )
        });

        Self {
            window,
            terminal_area,
            icon_rail,
            tab_bar,
            status_bar,
            new_tab_button,
            close_button,
            ssh_toggle_button,
            settings_button,
            ssh_drawer,
        }
    }

    pub fn hit_target(&self, x: f32, y: f32) -> Option<ChromeTarget> {
        if contains(self.new_tab_button, x, y) {
            return Some(ChromeTarget::NewTab);
        }

        if contains(self.close_button, x, y) {
            return Some(ChromeTarget::CloseActive);
        }

        if contains(self.ssh_toggle_button, x, y) {
            return Some(ChromeTarget::ToggleSshDrawer);
        }

        if contains(self.settings_button, x, y) {
            return Some(ChromeTarget::OpenConfigDirectory);
        }

        None
    }
}

pub fn terminal_rect(window_width: f32, window_height: f32) -> Rect {
    UiGeometry::compute(Size::new(window_width, window_height), false).terminal_area
}

fn contains(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_drawer_does_not_change_terminal_bounds() {
        let closed = UiGeometry::compute(Size::new(1200.0, 800.0), false);
        let open = UiGeometry::compute(Size::new(1200.0, 800.0), true);
        assert_eq!(closed.terminal_area, open.terminal_area);
        assert!(open.ssh_drawer.is_some());
    }

    #[test]
    fn chrome_reserves_fixed_bands() {
        let geometry = UiGeometry::compute(Size::new(1200.0, 800.0), false);
        assert_eq!(geometry.icon_rail.width, 40.0);
        assert_eq!(geometry.tab_bar.height, 34.0);
        assert_eq!(geometry.status_bar.height, 24.0);
    }

    #[test]
    fn hit_regions_use_button_geometry() {
        let geometry = UiGeometry::compute(Size::new(1200.0, 800.0), false);
        assert_eq!(
            geometry.hit_target(
                geometry.new_tab_button.x + 1.0,
                geometry.new_tab_button.y + 1.0
            ),
            Some(ChromeTarget::NewTab)
        );
        assert_eq!(
            geometry.hit_target(geometry.close_button.x + 1.0, geometry.close_button.y + 1.0),
            Some(ChromeTarget::CloseActive)
        );
        assert_eq!(
            geometry.hit_target(
                geometry.ssh_toggle_button.x + 1.0,
                geometry.ssh_toggle_button.y + 1.0
            ),
            Some(ChromeTarget::ToggleSshDrawer)
        );
        assert_eq!(
            geometry.hit_target(
                geometry.settings_button.x + 1.0,
                geometry.settings_button.y + 1.0
            ),
            Some(ChromeTarget::OpenConfigDirectory)
        );
    }
}
