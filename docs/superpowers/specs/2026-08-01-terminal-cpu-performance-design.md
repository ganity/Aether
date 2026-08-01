# Aether Terminal CPU Performance Design

**Date:** 2026-08-01

## Goal

Reduce Aether's sustained CPU use without changing terminal behavior or the current pixel-accurate UI layout.

The release-build acceptance targets on the current macOS test machine are:

- idle window: no more than 1% average CPU over 15 seconds;
- two tabs with three continuously updating sessions: no more than 10% average CPU over 15 seconds after a 5-second warmup;
- foreground rendering: at most 60 frames per second;
- output in an inactive tab: no window redraw until that tab becomes visible.

## Confirmed Cause

PTY parsing is not the dominant cost. Each processed PTY read emits `CoreEvent::Wakeup`, and Aether currently requests a redraw for every pane without checking whether the pane belongs to the active tab. Each redraw rebuilds the full visible terminal scene and UI chrome.

UI labels amplify the cost. Every label calls `draw_string` separately, which closes a text batch and overwrites offset zero of the same streaming VBO through `glBufferSubData`. Apple's OpenGL-over-Metal implementation synchronizes these repeated writes with `flushResource` and `flushContext`.

## Architecture

The repair has three bounded parts:

1. A pure redraw scheduler controls dirty state, pending redraws, occlusion, and a 60 FPS deadline.
2. Pane-scoped terminal wakeups request a frame only when their pane is visible.
3. All UI labels in one `UiScene` are converted to pixel-positioned renderable cells and submitted through one `draw_cells` call.

No new runtime dependency, rendering backend, offscreen framebuffer, or terminal-core change is introduced.

## Redraw Scheduler

Add `crates/aether-app/src/redraw.rs` with:

```rust
pub const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);

pub struct RedrawScheduler {
    dirty: bool,
    redraw_pending: bool,
    occluded: bool,
    next_frame_at: Option<Instant>,
}
```

The scheduler exposes operations to mark the window dirty, determine whether `Window::request_redraw` should be called now, return an optional future frame deadline, consume `RedrawRequested`, record frame completion, and update occlusion.

The state rules are:

- the first dirty event requests a frame immediately when no frame is pending;
- repeated dirty events while a frame is pending are coalesced;
- after a frame completes, another application-requested frame cannot start before `FRAME_INTERVAL` has elapsed;
- dirty state is retained while occluded, but no redraw is requested;
- becoming visible makes retained dirty state immediately eligible for redraw;
- an OS-generated `RedrawRequested` is still rendered when visible, even if it did not originate from the scheduler.

`AetherApp::about_to_wait` uses the earlier of the reconnect deadline and redraw deadline. When that deadline is reached, `new_events` or `about_to_wait` requests the due frame.

`WindowEvent::Occluded` updates scheduler state. A redraw skipped because of occlusion remains dirty and is rendered after visibility returns.

## Pane Visibility

`CoreEvent::Wakeup(pane)`, `CursorBlinkingChanged(pane)`, and `MouseCursorDirty(pane)` mark the window dirty only when `pane` belongs to the active tab.

Inactive terminals continue reading and parsing PTY data. Their latest terminal state is already stored in `SharedTerm`; activating the tab performs a normal redraw and presents the accumulated state. Title, exit, reconnect, and other events that affect visible tab chrome retain their existing redraw behavior.

## UI Text Batch

Keep `UiLabel.point` as an arbitrary physical-pixel coordinate. Do not restore the old character-grid positioning.

Add a pure UI-label conversion helper which creates one sequence of `RenderableCell` values for all labels. Rendering uses a full-window `SizeInfo` whose cell width and height are both `1.0`, allowing `RenderableCell.point` to represent physical pixels.

For a label at `(x, y)` with UI cell height `h`:

```text
column = round(x + character_cell_offset * ui_cell_width)
line   = round(y + h - 1)
```

The `h - 1` adjustment preserves the existing glyph baseline because both GLSL3 and GLES2 calculate the glyph baseline from `(line + 1) * cell_height`.

Character advance uses Unicode display width. Wide characters receive `Flags::WIDE_CHAR` and advance by two UI cells. Label foreground and background RGB values are preserved, and generated cells keep `bg_alpha = 1.0`, so GLES2 subpixel blending remains unchanged.

`draw_scene` continues drawing all UI rectangles first. It then opens one full-window viewport, resizes the renderer once to the pixel `SizeInfo`, and calls `draw_cells` exactly once with the cells from every label in the scene. Texture-atlas changes may still split an internal batch, but label boundaries no longer force VBO uploads.

## Failure Handling

Existing renderer recovery remains authoritative. A failed draw enters the current renderer reinitialization path. The scheduler retains dirty state so a rebuilt renderer can request a replacement frame.

No PTY data is dropped or delayed. Only window presentation is coalesced, with a maximum additional visible latency of one 60 Hz frame.

## Verification

Unit tests cover:

- first dirty event requests immediately;
- repeated dirty events coalesce;
- a second frame waits until the 60 FPS deadline;
- occlusion suppresses requests while retaining dirty state;
- visibility restoration requests the retained frame;
- inactive pane wakeups do not schedule a redraw;
- activating a previously inactive tab renders its accumulated terminal state;
- multiple UI labels become one cell stream with exact pixel positions;
- ASCII, wide characters, and label boundaries advance correctly;
- UI label conversion preserves foreground and background colors.

The existing benchmark script is extended with macOS steady-state measurements for idle, visible continuous output, and background-tab-only output. It records average CPU, frame count, and RSS after warmup. The script fails when the agreed CPU or redraw limits are exceeded.

Fresh verification includes focused unit tests, the complete workspace test suite, formatting, Clippy, release build, the existing compatibility matrix, and the steady-state CPU benchmark.

## Non-Goals

This repair does not add per-row terminal damage rendering, cache panes into textures, migrate to Metal, change SSH/plux behavior, suspend inactive PTYs, or alter terminal output cadence.
