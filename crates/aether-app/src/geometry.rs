use aether_core::Rect;

pub const DEFAULT_WINDOW_WIDTH: f32 = 1280.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 820.0;
pub const DEFAULT_PADDING_X: f32 = 8.0;
pub const DEFAULT_PADDING_Y: f32 = 8.0;
pub const TAB_BAR_HEIGHT: f32 = 48.0;
pub const ICON_RAIL_WIDTH: f32 = 56.0;
pub const STATUS_BAR_HEIGHT: f32 = 28.0;
pub const SSH_DRAWER_WIDTH: f32 = 280.0;
pub const SPLIT_DIVIDER_WIDTH: f32 = 1.0;
const TAB_GAP: f32 = 4.0;
const TAB_MAX_WIDTH: f32 = 220.0;
const TOOL_BUTTON_SIZE: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeTarget {
    NewTab,
    ActivateTab(usize),
    CloseTab(usize),
    SplitHorizontal,
    SplitVertical,
    ToggleSshDrawer,
    OpenConfigDirectory,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabItem {
    pub rect: Rect,
    pub close_button: Rect,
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
    pub scale_factor: f32,
    pub window: Rect,
    pub terminal_area: Rect,
    pub icon_rail: Rect,
    pub tab_bar: Rect,
    pub tabs_area: Rect,
    pub status_bar: Rect,
    pub new_tab_button: Rect,
    pub split_horizontal_button: Rect,
    pub split_vertical_button: Rect,
    pub ssh_toggle_button: Rect,
    pub settings_button: Rect,
    pub ssh_drawer: Option<Rect>,
}

impl UiGeometry {
    #[cfg(test)]
    pub fn compute(size: Size, ssh_drawer_open: bool) -> Self {
        Self::compute_scaled(size, ssh_drawer_open, 1, 1.0)
    }

    pub fn compute_scaled(
        size: Size,
        ssh_drawer_open: bool,
        tab_count: usize,
        scale_factor: f32,
    ) -> Self {
        let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let scaled = |value: f32| value * scale_factor;
        let window = Rect::new(0.0, 0.0, size.width.max(0.0), size.height.max(0.0));
        let tab_bar = Rect::new(
            0.0,
            0.0,
            window.width,
            scaled(TAB_BAR_HEIGHT).min(window.height),
        );
        let status_bar_height =
            scaled(STATUS_BAR_HEIGHT).min((window.height - tab_bar.height).max(0.0));
        let status_bar = Rect::new(
            0.0,
            (window.height - status_bar_height).max(0.0),
            window.width,
            status_bar_height,
        );
        let content_height = (window.height - tab_bar.height - status_bar.height).max(0.0);
        let icon_rail_width = scaled(ICON_RAIL_WIDTH).min(window.width);
        let icon_rail = Rect::new(0.0, tab_bar.height, icon_rail_width, content_height);
        let terminal_area = Rect::new(
            icon_rail.width,
            tab_bar.height,
            (window.width - icon_rail.width).max(0.0),
            content_height,
        );

        let button_size = scaled(TOOL_BUTTON_SIZE)
            .min(window.width)
            .min((tab_bar.height - scaled(12.0)).max(0.0));
        let top_button_y = ((tab_bar.height - button_size) / 2.0).max(0.0);
        let split_vertical_button = Rect::new(
            (window.width - button_size - scaled(10.0)).max(0.0),
            top_button_y,
            button_size,
            button_size,
        );
        let split_horizontal_button = Rect::new(
            (split_vertical_button.x - button_size - scaled(8.0)).max(0.0),
            top_button_y,
            button_size,
            button_size,
        );

        let tabs_x = icon_rail.width + scaled(16.0);
        let tabs_width = (split_horizontal_button.x - tabs_x - button_size - scaled(18.0)).max(0.0);
        let tabs_area = Rect::new(
            tabs_x,
            scaled(6.0),
            tabs_width,
            (tab_bar.height - scaled(12.0)).max(0.0),
        );
        let tab_count = tab_count.max(1);
        let tab_slot_width = (tabs_area.width / tab_count as f32).min(scaled(TAB_MAX_WIDTH));
        let new_tab_button = Rect::new(
            (tabs_area.x + tab_slot_width * tab_count as f32 + scaled(6.0))
                .min(split_horizontal_button.x - button_size - scaled(8.0))
                .max(tabs_area.x),
            top_button_y,
            button_size,
            button_size,
        );

        let rail_button_size = (icon_rail.width - scaled(12.0)).clamp(0.0, scaled(44.0));
        let ssh_toggle_button = Rect::new(
            scaled(6.0).min(icon_rail.width),
            tab_bar.height + scaled(58.0),
            rail_button_size,
            rail_button_size,
        );
        let settings_button = Rect::new(
            ssh_toggle_button.x,
            (status_bar.y - rail_button_size - scaled(8.0))
                .max(ssh_toggle_button.y + rail_button_size + scaled(8.0)),
            ssh_toggle_button.width,
            ssh_toggle_button.height,
        );

        let ssh_drawer = ssh_drawer_open.then(|| {
            let drawer_width = scaled(SSH_DRAWER_WIDTH).min(terminal_area.width).max(0.0);
            Rect::new(
                terminal_area.x + terminal_area.width - drawer_width,
                terminal_area.y,
                drawer_width,
                terminal_area.height,
            )
        });

        Self {
            scale_factor,
            window,
            terminal_area,
            icon_rail,
            tab_bar,
            tabs_area,
            status_bar,
            new_tab_button,
            split_horizontal_button,
            split_vertical_button,
            ssh_toggle_button,
            settings_button,
            ssh_drawer,
        }
    }

    pub fn tab_items(&self, tab_count: usize) -> Vec<TabItem> {
        if tab_count == 0 || self.tabs_area.width <= 0.0 {
            return Vec::new();
        }

        let scaled = |value: f32| value * self.scale_factor;
        let slot_width = (self.tabs_area.width / tab_count as f32).min(scaled(TAB_MAX_WIDTH));
        (0..tab_count)
            .map(|index| {
                let rect = Rect::new(
                    self.tabs_area.x + index as f32 * slot_width,
                    self.tabs_area.y,
                    (slot_width - scaled(TAB_GAP)).max(0.0),
                    self.tabs_area.height,
                );
                let close_size = scaled(24.0).min(rect.height - scaled(8.0)).min(rect.width);
                let close_button = Rect::new(
                    rect.x + (rect.width - close_size - scaled(4.0)).max(0.0),
                    rect.y + (rect.height - close_size) / 2.0,
                    close_size,
                    close_size,
                );
                TabItem { rect, close_button }
            })
            .collect()
    }

    pub fn hit_target(&self, x: f32, y: f32, tab_count: usize) -> Option<ChromeTarget> {
        if contains(self.new_tab_button, x, y) {
            return Some(ChromeTarget::NewTab);
        }

        if contains(self.split_horizontal_button, x, y) {
            return Some(ChromeTarget::SplitHorizontal);
        }

        if contains(self.split_vertical_button, x, y) {
            return Some(ChromeTarget::SplitVertical);
        }

        if contains(self.ssh_toggle_button, x, y) {
            return Some(ChromeTarget::ToggleSshDrawer);
        }

        if contains(self.settings_button, x, y) {
            return Some(ChromeTarget::OpenConfigDirectory);
        }

        for (index, item) in self.tab_items(tab_count).into_iter().enumerate() {
            if contains(item.close_button, x, y) {
                return Some(ChromeTarget::CloseTab(index));
            }
            if contains(item.rect, x, y) {
                return Some(ChromeTarget::ActivateTab(index));
            }
        }

        None
    }

    pub fn is_titlebar_background(&self, x: f32, y: f32, tab_count: usize) -> bool {
        contains(self.tab_bar, x, y) && self.hit_target(x, y, tab_count).is_none()
    }
}

pub fn pane_close_button(pane: Rect, scale_factor: f32) -> Rect {
    let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let inset = 8.0 * scale_factor;
    let size = (28.0 * scale_factor)
        .min((pane.width - 2.0 * inset).max(0.0))
        .min((pane.height - 2.0 * inset).max(0.0));
    Rect::new(
        pane.x + (pane.width - inset - size).max(0.0),
        pane.y + inset,
        size,
        size,
    )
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
        assert_eq!(DEFAULT_WINDOW_WIDTH, 1280.0);
        assert_eq!(DEFAULT_WINDOW_HEIGHT, 820.0);
        assert_eq!(geometry.icon_rail.width, 56.0);
        assert_eq!(geometry.tab_bar.height, 48.0);
        assert_eq!(geometry.status_bar.height, 28.0);
        assert_eq!(geometry.split_horizontal_button.width, 32.0);
        assert_eq!(geometry.split_vertical_button.width, 32.0);
    }

    #[test]
    fn retina_scale_preserves_logical_chrome_dimensions() {
        let geometry = UiGeometry::compute_scaled(Size::new(2560.0, 1640.0), false, 1, 2.0);

        assert_eq!(geometry.scale_factor, 2.0);
        assert_eq!(geometry.icon_rail.width, 112.0);
        assert_eq!(geometry.tab_bar.height, 96.0);
        assert_eq!(geometry.status_bar.height, 56.0);
        assert_eq!(geometry.split_horizontal_button.width, 64.0);
        assert_eq!(geometry.split_vertical_button.width, 64.0);
    }

    #[test]
    fn hit_regions_use_button_geometry() {
        let geometry = UiGeometry::compute_scaled(Size::new(1200.0, 800.0), false, 2, 1.0);
        let tabs = geometry.tab_items(2);
        assert_eq!(tabs.len(), 2);
        assert!(tabs[0].close_button.x >= tabs[0].rect.x);
        assert!(
            tabs[0].close_button.x + tabs[0].close_button.width
                <= tabs[0].rect.x + tabs[0].rect.width
        );
        assert_eq!(
            geometry.hit_target(tabs[0].rect.x + 8.0, tabs[0].rect.y + 8.0, 2),
            Some(ChromeTarget::ActivateTab(0))
        );
        assert_eq!(
            geometry.hit_target(
                tabs[0].close_button.x + 1.0,
                tabs[0].close_button.y + 1.0,
                2
            ),
            Some(ChromeTarget::CloseTab(0))
        );
        assert_eq!(
            geometry.hit_target(
                geometry.new_tab_button.x + 1.0,
                geometry.new_tab_button.y + 1.0,
                2
            ),
            Some(ChromeTarget::NewTab)
        );
        assert_eq!(
            geometry.hit_target(
                geometry.split_horizontal_button.x + 1.0,
                geometry.split_horizontal_button.y + 1.0,
                2
            ),
            Some(ChromeTarget::SplitHorizontal)
        );
        assert_eq!(
            geometry.hit_target(
                geometry.split_vertical_button.x + 1.0,
                geometry.split_vertical_button.y + 1.0,
                2
            ),
            Some(ChromeTarget::SplitVertical)
        );
        assert_eq!(
            geometry.hit_target(
                geometry.ssh_toggle_button.x + 1.0,
                geometry.ssh_toggle_button.y + 1.0,
                2
            ),
            Some(ChromeTarget::ToggleSshDrawer)
        );
        assert_eq!(
            geometry.hit_target(
                geometry.settings_button.x + 1.0,
                geometry.settings_button.y + 1.0,
                2
            ),
            Some(ChromeTarget::OpenConfigDirectory)
        );
    }

    #[test]
    fn titlebar_background_excludes_tabs_and_toolbar_buttons() {
        let geometry = UiGeometry::compute_scaled(Size::new(1200.0, 800.0), false, 1, 1.0);
        let tab = geometry.tab_items(1)[0];

        assert!(!geometry.is_titlebar_background(tab.rect.x + 4.0, tab.rect.y + 4.0, 1));
        assert!(!geometry.is_titlebar_background(
            geometry.split_horizontal_button.x + 1.0,
            geometry.split_horizontal_button.y + 1.0,
            1
        ));
        assert!(geometry.is_titlebar_background(
            geometry.new_tab_button.x + geometry.new_tab_button.width + 20.0,
            geometry.tab_bar.height / 2.0,
            1
        ));
    }

    #[test]
    fn pane_close_button_stays_inside_pane_top_right() {
        let pane = Rect::new(100.0, 120.0, 480.0, 320.0);
        let button = pane_close_button(pane, 2.0);

        assert_eq!(button.width, 56.0);
        assert_eq!(button.height, 56.0);
        assert!(button.x >= pane.x);
        assert!(button.y >= pane.y);
        assert!(button.x + button.width <= pane.x + pane.width);
        assert!(button.y + button.height <= pane.y + pane.height);
    }
}
