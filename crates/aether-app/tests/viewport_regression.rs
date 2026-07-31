#[allow(dead_code)]
#[path = "../src/geometry.rs"]
mod geometry;
#[path = "../src/render/viewport.rs"]
mod viewport;

use aether_core::Rect;

use geometry::{Size, UiGeometry};
use viewport::PaneViewport;

#[test]
fn split_viewports_stay_inside_the_framebuffer() {
    let window = Size::new(1200.0, 800.0);
    let geometry = UiGeometry::compute(window, false);
    let pane_width = ((geometry.terminal_area.width - 1.0) / 2.0).floor();
    let left = Rect::new(
        geometry.terminal_area.x,
        geometry.terminal_area.y,
        pane_width,
        geometry.terminal_area.height,
    );
    let right = Rect::new(left.x + left.width + 1.0, left.y, pane_width, left.height);

    let left_viewport = PaneViewport::from_top_left(left, window.width, window.height);
    let right_viewport = PaneViewport::from_top_left(right, window.width, window.height);

    assert!(left_viewport.x >= 0);
    assert!(left_viewport.y >= 0);
    assert!(right_viewport.x >= 0);
    assert!(right_viewport.y >= 0);
    assert!(left_viewport.x + left_viewport.width <= right_viewport.x);
    assert!(right_viewport.x + right_viewport.width <= window.width as i32);
}

#[test]
fn hidpi_rounding_is_consistent() {
    for scale in [1.0_f32, 1.5, 2.0] {
        let window = Size::new(1200.0 * scale, 800.0 * scale);
        let pane = Rect::new(37.5 * scale, 81.25 * scale, 560.5 * scale, 322.5 * scale);
        let viewport = PaneViewport::from_top_left(pane, window.width, window.height);

        assert_eq!(viewport.x, pane.x.round() as i32);
        assert_eq!(
            viewport.y,
            (window.height - pane.y - pane.height).round() as i32
        );
        assert_eq!(viewport.width, pane.width.round() as i32);
        assert_eq!(viewport.height, pane.height.round() as i32);
    }
}
