use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use copypasta::{ClipboardContext, ClipboardProvider};
use crossbeam_channel::Sender;
use crossfont::{Rasterize, Rasterizer};
use glutin::context::PossiblyCurrentContext;
use glutin::prelude::*;
use glutin::surface::{GlSurface, Surface, WindowSurface};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::{Window, WindowId};

#[cfg(target_os = "macos")]
use winit::platform::macos::WindowAttributesExtMacOS;

use aether_core::config::AppConfig;
use aether_core::event::CoreEvent;
use aether_core::session::{DisconnectReason, SessionFailure, SessionState};
use aether_core::terminal::{SharedTerm, TerminalRuntime, prepare_term_for_reconnect};
use aether_core::{
    AppPaths, Axis, ConnectionsFile, PaneId, ReconnectDecision, ReconnectPolicy, Rect, SessionSpec,
    Workspace, WorkspaceAction, WorkspaceEffect, WorkspaceSnapshot, classify_ssh_exit,
    terminal_tail,
};

use crate::benchmark::BenchmarkRuntime;
use crate::event::{AppEvent, TerminalMatchState};
use crate::geometry::{
    ChromeTarget, DEFAULT_PADDING_X, DEFAULT_PADDING_Y, DEFAULT_WINDOW_HEIGHT,
    DEFAULT_WINDOW_WIDTH, SPLIT_DIVIDER_WIDTH, Size, UiGeometry, pane_close_button,
};
use crate::input::keyboard::terminal_key_bytes;
use crate::input::mouse::{cell_side, mouse_report, viewport_point};
use crate::input::shortcuts::{ShortcutAction, map_shortcut};
use crate::persistence_worker::{PersistenceRequest, PersistenceWorker};
use crate::platform;
use crate::render::alacritty::platform as gl_platform;
use crate::render::alacritty::rects::{RenderLines, RenderRect};
use crate::render::content::{RenderableContent, RenderableCursor, Theme};
use crate::render::{FontConfig, GlyphCache, PaneViewport, SharedRenderer, SizeInfo};
use crate::ui::search_overlay::{SearchDirection, SearchState};
use crate::ui::{UiScene, icon_rail, search_overlay, ssh_drawer, status_bar, tab_bar};

const CURSOR_THICKNESS_RATIO: f32 = 0.15;
const CLICK_THRESHOLD: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClickKind {
    Single,
    Double,
    Triple,
}

#[derive(Debug, Default)]
struct MouseUiState {
    selecting: bool,
    last_click_at: Option<Instant>,
    last_click_button: Option<MouseButton>,
    last_click_kind: Option<ClickKind>,
    titlebar_last_click_at: Option<Instant>,
    titlebar_last_click_kind: Option<ClickKind>,
    left_button_pressed: bool,
    middle_button_pressed: bool,
    right_button_pressed: bool,
}

impl MouseUiState {
    fn register_titlebar_click_at(&mut self, now: Instant) -> ClickKind {
        let elapsed = self
            .titlebar_last_click_at
            .map(|instant| now.saturating_duration_since(instant))
            .unwrap_or(CLICK_THRESHOLD + Duration::from_millis(1));
        let next_kind = if elapsed < CLICK_THRESHOLD {
            match self.titlebar_last_click_kind.unwrap_or(ClickKind::Single) {
                ClickKind::Single => ClickKind::Double,
                ClickKind::Double => ClickKind::Triple,
                ClickKind::Triple => ClickKind::Single,
            }
        } else {
            ClickKind::Single
        };

        self.titlebar_last_click_at = Some(now);
        self.titlebar_last_click_kind = Some(next_kind);
        next_kind
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneActionKind {
    Retry,
    ClosePane,
    OpenConfigDirectory,
    Connect,
}

#[derive(Debug, Clone, Copy)]
struct PaneActionButton {
    rect: Rect,
    action: PaneActionKind,
    label: &'static str,
}

#[derive(Debug, Clone)]
enum RendererState {
    Ready,
    Reinitializing,
    Failed(String),
}

pub struct AetherApp {
    pub window: Option<Window>,
    pub renderer: Option<SharedRenderer>,
    renderer_state: RendererState,
    pub workspace: Workspace,
    pub terminals: HashMap<PaneId, TerminalRuntime>,
    pub pending_exit_codes: HashMap<PaneId, Option<i32>>,
    pub core_tx: Sender<CoreEvent>,
    reconnect_policy: ReconnectPolicy,
    reconnect_attempts: HashMap<PaneId, u32>,
    paths: AppPaths,
    persistence_worker: Option<PersistenceWorker>,
    surface: Option<Surface<WindowSurface>>,
    context: Option<PossiblyCurrentContext>,
    glyph_cache: Option<GlyphCache>,
    ui_glyph_cache: Option<GlyphCache>,
    config: AppConfig,
    theme: Theme,
    font: FontConfig,
    ui_font: FontConfig,
    cell_width: Option<f32>,
    cell_height: Option<f32>,
    ui_cell_width: Option<f32>,
    ui_cell_height: Option<f32>,
    pane_sizes: HashMap<PaneId, alacritty_terminal::event::WindowSize>,
    clipboard: Option<ClipboardContext>,
    modifiers: ModifiersState,
    ssh_drawer_open: bool,
    ssh_drawer_query: String,
    ssh_connections: ConnectionsFile,
    ssh_discovered_hosts: Vec<String>,
    ssh_drawer_selected: usize,
    startup_errors: Vec<String>,
    error_overlay_visible: bool,
    benchmark: Option<BenchmarkRuntime>,
    search_state: Option<SearchState>,
    ime_preedit: Option<String>,
    workspace_snapshot_dirty: bool,
    pending_workspace_saves: usize,
    is_closing: bool,
    cursor_position: Option<(f32, f32)>,
    mouse_ui: MouseUiState,
}

impl AetherApp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        core_tx: Sender<CoreEvent>,
        config: AppConfig,
        workspace: Workspace,
        paths: AppPaths,
        persistence_worker: PersistenceWorker,
        connections: ConnectionsFile,
        discovered_hosts: Vec<String>,
        benchmark: Option<BenchmarkRuntime>,
        startup_errors: Vec<String>,
    ) -> Self {
        let font = FontConfig::from_terminal_config(&config.terminal);
        let ui_font = FontConfig::from_ui_config_at_scale(&config.terminal, 1.0);
        let theme = Theme::from_config(&config.theme);

        Self {
            window: None,
            renderer: None,
            renderer_state: RendererState::Reinitializing,
            workspace,
            terminals: HashMap::new(),
            pending_exit_codes: HashMap::new(),
            core_tx,
            reconnect_policy: ReconnectPolicy::from(&config.reconnect),
            reconnect_attempts: HashMap::new(),
            paths,
            persistence_worker: Some(persistence_worker),
            surface: None,
            context: None,
            glyph_cache: None,
            ui_glyph_cache: None,
            config,
            theme,
            font,
            ui_font,
            cell_width: None,
            cell_height: None,
            ui_cell_width: None,
            ui_cell_height: None,
            pane_sizes: HashMap::new(),
            clipboard: ClipboardContext::new().ok(),
            modifiers: ModifiersState::default(),
            ssh_drawer_open: false,
            ssh_drawer_query: String::new(),
            ssh_connections: connections,
            ssh_discovered_hosts: discovered_hosts,
            ssh_drawer_selected: 0,
            error_overlay_visible: !startup_errors.is_empty(),
            benchmark,
            startup_errors,
            search_state: None,
            ime_preedit: None,
            workspace_snapshot_dirty: false,
            pending_workspace_saves: 0,
            is_closing: false,
            cursor_position: None,
            mouse_ui: MouseUiState::default(),
        }
    }

    fn ensure_graphics(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        if self.window.is_none() {
            let attributes = Window::default_attributes()
                .with_title("Aether")
                .with_inner_size(LogicalSize::new(
                    f64::from(DEFAULT_WINDOW_WIDTH),
                    f64::from(DEFAULT_WINDOW_HEIGHT),
                ));
            #[cfg(target_os = "macos")]
            let attributes = attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true);
            let window = event_loop
                .create_window(attributes)
                .map_err(|error| error.to_string())?;
            window.set_ime_allowed(true);
            self.window = Some(window);
        }

        if self.renderer.is_some()
            && self.surface.is_some()
            && self.context.is_some()
            && self.glyph_cache.is_some()
            && self.ui_glyph_cache.is_some()
        {
            self.renderer_state = RendererState::Ready;
            return Ok(());
        }

        let scale_factor = self
            .window
            .as_ref()
            .ok_or_else(|| "window missing".to_string())?
            .scale_factor() as f32;
        self.font = FontConfig::from_terminal_config_at_scale(&self.config.terminal, scale_factor);
        self.ui_font = FontConfig::from_ui_config_at_scale(&self.config.terminal, scale_factor);

        let window = self
            .window
            .as_ref()
            .ok_or_else(|| "window missing".to_string())?;

        let raw_display_handle = event_loop
            .display_handle()
            .map_err(|error| error.to_string())?
            .as_raw();
        let raw_window_handle = window
            .window_handle()
            .map_err(|error| error.to_string())?
            .as_raw();

        let gl_display =
            gl_platform::create_gl_display(raw_display_handle, Some(raw_window_handle), false)
                .map_err(|error| error.to_string())?;
        let gl_config = gl_platform::pick_gl_config(&gl_display, Some(raw_window_handle))?;
        let not_current_context =
            gl_platform::create_gl_context(&gl_display, &gl_config, Some(raw_window_handle))
                .map_err(|error| error.to_string())?;
        let surface = gl_platform::create_gl_surface(
            &not_current_context,
            window.inner_size(),
            raw_window_handle,
        )
        .map_err(|error| error.to_string())?;
        let context = not_current_context
            .make_current(&surface)
            .map_err(|error| error.to_string())?;

        let mut renderer =
            SharedRenderer::new(&context, None).map_err(|error| error.to_string())?;
        let rasterizer = Rasterizer::new().map_err(|error| error.to_string())?;
        let mut glyph_cache =
            GlyphCache::new(rasterizer, &self.font).map_err(|error| error.to_string())?;
        let ui_rasterizer = Rasterizer::new().map_err(|error| error.to_string())?;
        let mut ui_glyph_cache =
            GlyphCache::new(ui_rasterizer, &self.ui_font).map_err(|error| error.to_string())?;
        renderer.with_loader(|mut api| {
            glyph_cache.reset_glyph_cache(&mut api);
            ui_glyph_cache.reset_glyph_cache(&mut api);
        });

        let metrics = glyph_cache.font_metrics();
        let (cell_width, cell_height) = compute_cell_size(&self.font, &metrics);
        self.cell_width = Some(cell_width);
        self.cell_height = Some(cell_height);
        let ui_metrics = ui_glyph_cache.font_metrics();
        let (ui_cell_width, ui_cell_height) = compute_cell_size(&self.ui_font, &ui_metrics);
        self.ui_cell_width = Some(ui_cell_width);
        self.ui_cell_height = Some(ui_cell_height);

        renderer.clear(self.theme.background, self.theme.opacity);
        surface
            .swap_buffers(&context)
            .map_err(|error| error.to_string())?;

        self.renderer = Some(renderer);
        self.surface = Some(surface);
        self.context = Some(context);
        self.glyph_cache = Some(glyph_cache);
        self.ui_glyph_cache = Some(ui_glyph_cache);
        self.renderer_state = RendererState::Ready;

        self.spawn_visible_terminals()?;
        self.sync_terminal_sizes()?;
        self.request_redraw();
        Ok(())
    }

    fn spawn_visible_terminals(&mut self) -> Result<(), String> {
        let pane_ids = self.visible_panes();
        for pane in pane_ids {
            if self.terminals.contains_key(&pane) {
                continue;
            }
            if !self
                .workspace
                .panes
                .get(&pane)
                .is_some_and(|pane| matches!(pane.state, SessionState::Starting))
            {
                continue;
            }
            self.spawn_pane_runtime(pane, None);
        }

        Ok(())
    }

    fn spawn_pane_runtime(&mut self, pane: PaneId, existing_term: Option<SharedTerm>) {
        let Some(size) = self
            .pane_window_size(pane)
            .or_else(|| self.pane_sizes.get(&pane).copied())
        else {
            return;
        };
        let Some(spec) = self
            .workspace
            .panes
            .get(&pane)
            .map(|pane| pane.spec.clone())
        else {
            return;
        };

        let result = TerminalRuntime::spawn(
            pane,
            spec,
            size,
            self.config.terminal.clone(),
            self.config.ssh.clone(),
            self.core_tx.clone(),
            existing_term,
        );

        match result {
            Ok(runtime) => {
                self.terminals.insert(pane, runtime);
                self.pane_sizes.insert(pane, size);
                if let Some(state) = self.workspace.panes.get_mut(&pane) {
                    state.state = SessionState::Running;
                }
            }
            Err(error) => {
                if let Some(state) = self.workspace.panes.get_mut(&pane) {
                    state.state = SessionState::Failed(session_failure_from_spawn_error(error));
                }
                self.reconnect_attempts.remove(&pane);
            }
        }
    }

    fn visible_panes(&self) -> Vec<PaneId> {
        self.workspace
            .active_tab()
            .map(|tab| tab.root.leaves())
            .unwrap_or_default()
    }

    fn window_geometry(&self) -> Option<UiGeometry> {
        let window = self.window.as_ref()?;
        Some(UiGeometry::compute_scaled(
            Size::new(
                window.inner_size().width as f32,
                window.inner_size().height as f32,
            ),
            self.ssh_drawer_open,
            self.workspace.tabs.len(),
            window.scale_factor() as f32,
        ))
    }

    fn pane_rects(&self) -> Option<HashMap<PaneId, Rect>> {
        let bounds = self.window_geometry()?.terminal_area;
        let tab = self.workspace.active_tab()?;
        Some(tab.root.pane_rects(bounds))
    }

    fn window_size_info(&self) -> Option<SizeInfo> {
        let geometry = self.window_geometry()?;
        let cell_width = self.ui_cell_width?;
        let cell_height = self.ui_cell_height?;
        Some(SizeInfo::new(
            geometry.window.width,
            geometry.window.height,
            cell_width,
            cell_height,
            0.0,
            0.0,
        ))
    }

    fn pane_size_info(&self, pane: PaneId) -> Option<SizeInfo> {
        let rects = self.pane_rects()?;
        let rect = rects.get(&pane)?;
        let cell_width = self.cell_width?;
        let cell_height = self.cell_height?;
        let scale_factor = self.window_geometry()?.scale_factor;
        Some(SizeInfo::new(
            rect.width,
            rect.height,
            cell_width,
            cell_height,
            DEFAULT_PADDING_X * scale_factor,
            DEFAULT_PADDING_Y * scale_factor,
        ))
    }

    fn pane_window_size(&self, pane: PaneId) -> Option<alacritty_terminal::event::WindowSize> {
        self.pane_size_info(pane).map(Into::into)
    }

    fn sync_terminal_sizes(&mut self) -> Result<(), String> {
        for pane in self.visible_panes() {
            let size = match self.pane_window_size(pane) {
                Some(size) => size,
                None => continue,
            };

            let changed = self
                .pane_sizes
                .get(&pane)
                .copied()
                .map(|current| {
                    current.num_cols != size.num_cols
                        || current.num_lines != size.num_lines
                        || current.cell_width != size.cell_width
                        || current.cell_height != size.cell_height
                })
                .unwrap_or(true);
            if changed {
                let is_live_session = self.workspace.panes.get(&pane).is_some_and(|pane| {
                    matches!(pane.state, SessionState::Starting | SessionState::Running)
                });
                if is_live_session {
                    if let Some(runtime) = self.terminals.get(&pane) {
                        runtime.resize(size).map_err(|error| error.to_string())?;
                    }
                }
                self.pane_sizes.insert(pane, size);
            }
        }

        Ok(())
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn drop_graphics(&mut self) {
        self.renderer = None;
        self.surface = None;
        self.context = None;
        self.glyph_cache = None;
        self.ui_glyph_cache = None;
    }

    fn enter_renderer_reinitializing(&mut self, reason: impl Into<String>) {
        let reason = reason.into();
        eprintln!("renderer reinitializing: {reason}");
        self.renderer_state = RendererState::Reinitializing;
        self.drop_graphics();
        self.request_redraw();
    }

    fn fail_renderer_reinit(&mut self, error: String) {
        self.renderer_state = RendererState::Failed(error.clone());
        self.push_error_message(format!("renderer reinitialization failed: {error}"));
    }

    fn push_error_message(&mut self, message: impl Into<String>) {
        self.startup_errors.push(message.into());
        self.error_overlay_visible = true;
        self.request_redraw();
    }

    fn open_config_file(&mut self) -> Result<(), String> {
        platform::open_path(&self.paths.config).map_err(|error| error.to_string())
    }

    fn dismiss_error_overlay(&mut self) {
        self.error_overlay_visible = false;
        self.request_redraw();
    }

    fn active_pane_id(&self) -> Option<PaneId> {
        self.workspace.active_pane().map(|pane| pane.id)
    }

    fn pane_is_active(&self, pane: PaneId) -> bool {
        self.active_pane_id().is_some_and(|active| active == pane)
    }

    fn active_term_mode(&self) -> Option<TermMode> {
        let pane = self.active_pane_id()?;
        let runtime = self.terminals.get(&pane)?;
        Some(*runtime.term.lock().mode())
    }

    fn input_to_pane(&self, pane: PaneId, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }

        if let Some(runtime) = self.terminals.get(&pane) {
            let _ = runtime.input(bytes);
        }
    }

    fn active_selection_text(&self) -> Option<String> {
        let pane = self.active_pane_id()?;
        let runtime = self.terminals.get(&pane)?;
        runtime
            .term
            .lock()
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }

    fn copy_selection_to_clipboard(&mut self) -> bool {
        let Some(text) = self.active_selection_text() else {
            return false;
        };
        let Some(clipboard) = &mut self.clipboard else {
            return false;
        };

        clipboard.set_contents(text).is_ok()
    }

    fn paste_clipboard_to_active_pane(&mut self) -> bool {
        let Some(clipboard) = &mut self.clipboard else {
            return false;
        };
        let Ok(text) = clipboard.get_contents() else {
            return false;
        };
        let Some(pane) = self.active_pane_id() else {
            return false;
        };
        let mode = self.active_term_mode().unwrap_or_else(TermMode::empty);
        let bytes = if mode.contains(TermMode::BRACKETED_PASTE) {
            let mut bytes = b"\x1b[200~".to_vec();
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
            bytes
        } else {
            text.into_bytes()
        };

        self.input_to_pane(pane, bytes);
        true
    }

    fn refresh_search(&mut self) -> Result<(), String> {
        let Some(pane) = self.active_pane_id() else {
            return Ok(());
        };
        let Some(runtime) = self.terminals.get(&pane) else {
            return Ok(());
        };
        let Some(search_state) = self.search_state.as_mut() else {
            return Ok(());
        };

        let mut term = runtime.term.lock();
        search_overlay::refresh_focused_match(&mut term, search_state)?;
        drop(term);
        self.request_redraw();
        Ok(())
    }

    fn advance_search(&mut self, direction: SearchDirection) -> Result<(), String> {
        let Some(pane) = self.active_pane_id() else {
            return Ok(());
        };
        let Some(runtime) = self.terminals.get(&pane) else {
            return Ok(());
        };
        let Some(search_state) = self.search_state.as_mut() else {
            return Ok(());
        };

        let mut term = runtime.term.lock();
        search_overlay::search_next(&mut term, search_state, direction)?;
        drop(term);
        self.request_redraw();
        Ok(())
    }

    fn append_search_text(&mut self, text: &str) -> Result<(), String> {
        if let Some(search_state) = self.search_state.as_mut() {
            search_state.query.push_str(text);
            self.refresh_search()?;
        }
        Ok(())
    }

    fn pop_search_text(&mut self) -> Result<(), String> {
        if let Some(search_state) = self.search_state.as_mut() {
            search_state.query.pop();
            self.refresh_search()?;
        }
        Ok(())
    }

    fn append_drawer_text(&mut self, text: &str) {
        self.ssh_drawer_query.push_str(text);
        self.ssh_drawer_selected = 0;
        self.request_redraw();
    }

    fn pop_drawer_text(&mut self) {
        self.ssh_drawer_query.pop();
        self.ssh_drawer_selected = 0;
        self.request_redraw();
    }

    fn handle_search_keyboard(&mut self, event: &winit::event::KeyEvent) -> Result<(), String> {
        if event.state != ElementState::Pressed || event.repeat {
            return Ok(());
        }

        match event.logical_key.as_ref() {
            Key::Named(NamedKey::Escape) => {
                self.search_state = None;
                self.request_redraw();
            }
            Key::Named(NamedKey::Backspace) => {
                self.pop_search_text()?;
            }
            Key::Named(NamedKey::Enter) => {
                let direction = if self.modifiers.shift_key() {
                    SearchDirection::Backward
                } else {
                    SearchDirection::Forward
                };
                self.advance_search(direction)?;
            }
            _ if self.ime_preedit.is_none() => {
                if let Some(text) = keyboard_text(event) {
                    self.append_search_text(&text)?;
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn handle_drawer_keyboard(&mut self, event: &winit::event::KeyEvent) -> Result<(), String> {
        if event.state != ElementState::Pressed || event.repeat {
            return Ok(());
        }

        match event.logical_key.as_ref() {
            Key::Named(NamedKey::Escape) => {
                self.close_ssh_drawer();
            }
            Key::Named(NamedKey::Backspace) => self.pop_drawer_text(),
            Key::Named(NamedKey::ArrowUp) => self.move_drawer_selection(-1),
            Key::Named(NamedKey::ArrowDown) => self.move_drawer_selection(1),
            Key::Named(NamedKey::Enter) => {
                self.launch_selected_ssh_entry(self.modifiers.super_key())?;
            }
            _ if self.ime_preedit.is_none() && !self.modifiers.super_key() => {
                if let Some(text) = keyboard_text(event) {
                    self.append_drawer_text(&text);
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn handle_ime(&mut self, ime: Ime) -> Result<(), String> {
        match ime {
            Ime::Enabled => {}
            Ime::Disabled => {
                self.ime_preedit = None;
                self.request_redraw();
            }
            Ime::Preedit(text, _cursor) => {
                self.ime_preedit = (!text.is_empty()).then_some(text);
                self.request_redraw();
            }
            Ime::Commit(text) => {
                self.ime_preedit = None;
                if text.is_empty() {
                    self.request_redraw();
                    return Ok(());
                }

                if self.search_state.is_some() {
                    self.append_search_text(&text)?;
                } else if self.ssh_drawer_open {
                    self.append_drawer_text(&text);
                } else if self.active_pane_is_reconnect_pending() {
                    self.request_redraw();
                } else if let Some(pane) = self.active_pane_id() {
                    self.input_to_pane(pane, text.into_bytes());
                    self.request_redraw();
                }
            }
        }

        Ok(())
    }

    fn pane_at_position(&self, x: f32, y: f32) -> Option<PaneId> {
        let rects = self.pane_rects()?;
        rects
            .iter()
            .find(|(_, rect)| {
                x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
            })
            .map(|(pane, _)| *pane)
    }

    fn pane_pointer_context(&self, pane: PaneId, x: f32, y: f32) -> Option<(Point, Side)> {
        let rects = self.pane_rects()?;
        let rect = rects.get(&pane)?;
        let size_info = self.pane_size_info(pane)?;
        let runtime = self.terminals.get(&pane)?;
        let display_offset = runtime.term.lock().grid().display_offset();
        let local_x = x - rect.x;
        let local_y = y - rect.y;
        Some((
            viewport_point(&size_info, display_offset, local_x, local_y),
            cell_side(&size_info, local_x),
        ))
    }

    fn activate_pane_at_cursor(&mut self) -> Result<Option<PaneId>, String> {
        let Some((x, y)) = self.cursor_position else {
            return Ok(None);
        };
        let Some(pane) = self.pane_at_position(x, y) else {
            return Ok(None);
        };
        if !self.pane_is_active(pane) {
            self.apply_workspace_action(WorkspaceAction::ActivatePane(pane))?;
        }
        Ok(Some(pane))
    }

    fn next_click_kind(&mut self, button: MouseButton) -> ClickKind {
        let now = Instant::now();
        let elapsed = self
            .mouse_ui
            .last_click_at
            .map(|instant| now.saturating_duration_since(instant))
            .unwrap_or(CLICK_THRESHOLD + Duration::from_millis(1));
        let next_kind =
            if self.mouse_ui.last_click_button == Some(button) && elapsed < CLICK_THRESHOLD {
                match self.mouse_ui.last_click_kind.unwrap_or(ClickKind::Single) {
                    ClickKind::Single => ClickKind::Double,
                    ClickKind::Double => ClickKind::Triple,
                    ClickKind::Triple => ClickKind::Single,
                }
            } else {
                ClickKind::Single
            };

        self.mouse_ui.last_click_at = Some(now);
        self.mouse_ui.last_click_button = Some(button);
        self.mouse_ui.last_click_kind = Some(next_kind);
        next_kind
    }

    fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
    ) -> Result<(), String> {
        match button {
            MouseButton::Left => self.mouse_ui.left_button_pressed = state == ElementState::Pressed,
            MouseButton::Middle => {
                self.mouse_ui.middle_button_pressed = state == ElementState::Pressed
            }
            MouseButton::Right => {
                self.mouse_ui.right_button_pressed = state == ElementState::Pressed
            }
            _ => {}
        }

        let Some((x, y)) = self.cursor_position else {
            return Ok(());
        };

        if button == MouseButton::Left && state == ElementState::Pressed {
            let geometry = self.window_geometry();
            if let Some(target) =
                geometry.and_then(|geometry| geometry.hit_target(x, y, self.workspace.tabs.len()))
            {
                match target {
                    ChromeTarget::OpenConfigDirectory => {
                        self.open_config_file()?;
                    }
                    ChromeTarget::NewTab => {
                        self.perform_shortcut(ShortcutAction::NewLocalTab)?;
                    }
                    ChromeTarget::ActivateTab(index) => {
                        if let Some(tab) = self.workspace.tabs.get(index) {
                            self.apply_workspace_action(WorkspaceAction::ActivateTab(tab.id))?;
                        }
                    }
                    ChromeTarget::CloseTab(index) => {
                        if let Some(tab) = self.workspace.tabs.get(index) {
                            self.apply_workspace_action(WorkspaceAction::CloseTab(tab.id))?;
                        }
                    }
                    ChromeTarget::SplitHorizontal => {
                        self.perform_shortcut(ShortcutAction::SplitHorizontal)?;
                    }
                    ChromeTarget::SplitVertical => {
                        self.perform_shortcut(ShortcutAction::SplitVertical)?;
                    }
                    ChromeTarget::ToggleSshDrawer => {
                        self.perform_shortcut(ShortcutAction::ToggleSshDrawer)?;
                    }
                }
                return Ok(());
            }

            if geometry.is_some_and(|geometry| {
                geometry.is_titlebar_background(x, y, self.workspace.tabs.len())
            }) {
                if self.mouse_ui.register_titlebar_click_at(Instant::now()) == ClickKind::Double {
                    if let Some(window) = &self.window {
                        window.set_maximized(!window.is_maximized());
                    }
                }
                return Ok(());
            }

            if let Some(pane) = self.pane_close_at_position(x, y) {
                self.apply_workspace_action(WorkspaceAction::ClosePane(pane))?;
                return Ok(());
            }
        }

        let Some(pane) = self.activate_pane_at_cursor()? else {
            return Ok(());
        };
        if button == MouseButton::Left && state == ElementState::Pressed {
            if let Some(action) = self.pane_action_at_position(pane, x, y) {
                self.perform_pane_action(pane, action)?;
                return Ok(());
            }
        }
        let Some(mode) = self
            .terminals
            .get(&pane)
            .map(|runtime| *runtime.term.lock().mode())
        else {
            return Ok(());
        };

        if mode.contains(TermMode::MOUSE_MODE) && !self.modifiers.shift_key() {
            if let Some(code) = mouse_button_code(button) {
                if let Some((point, _)) = self.pane_pointer_context(pane, x, y) {
                    if let Some(bytes) = mouse_report(mode, point, code, state, self.modifiers) {
                        self.input_to_pane(pane, bytes);
                    }
                }
            }
            self.mouse_ui.selecting = false;
            self.request_redraw();
            return Ok(());
        }

        if button != MouseButton::Left {
            return Ok(());
        }

        match state {
            ElementState::Pressed => {
                let Some((point, side)) = self.pane_pointer_context(pane, x, y) else {
                    return Ok(());
                };
                let click_kind = self.next_click_kind(button);
                let selection_type = match click_kind {
                    ClickKind::Single => SelectionType::Simple,
                    ClickKind::Double => SelectionType::Semantic,
                    ClickKind::Triple => SelectionType::Lines,
                };
                if let Some(runtime) = self.terminals.get(&pane) {
                    let mut term = runtime.term.lock();
                    term.selection = Some(Selection::new(selection_type, point, side));
                    if let Some(selection) = term.selection.as_mut() {
                        selection.update(point, side);
                    }
                }
                self.mouse_ui.selecting = true;
                self.request_redraw();
            }
            ElementState::Released => {
                self.mouse_ui.selecting = false;
                self.request_redraw();
            }
        }

        Ok(())
    }

    fn handle_cursor_moved_event(&mut self, x: f32, y: f32) {
        self.cursor_position = Some((x, y));

        let Some(pane) = self.active_pane_id() else {
            self.request_redraw();
            return;
        };
        let Some(mode) = self
            .terminals
            .get(&pane)
            .map(|runtime| *runtime.term.lock().mode())
        else {
            self.request_redraw();
            return;
        };

        if self.mouse_ui.selecting
            && (self.modifiers.shift_key() || !mode.contains(TermMode::MOUSE_MODE))
        {
            if let Some((point, side)) = self.pane_pointer_context(pane, x, y) {
                if let Some(runtime) = self.terminals.get(&pane) {
                    let mut term = runtime.term.lock();
                    if let Some(selection) = term.selection.as_mut() {
                        selection.update(point, side);
                    }
                }
            }
        } else if mode.intersects(TermMode::MOUSE_MOTION | TermMode::MOUSE_DRAG) {
            let report_code = if self.mouse_ui.left_button_pressed {
                Some(32)
            } else if self.mouse_ui.middle_button_pressed {
                Some(33)
            } else if self.mouse_ui.right_button_pressed {
                Some(34)
            } else if mode.contains(TermMode::MOUSE_MOTION) {
                Some(35)
            } else {
                None
            };

            if let (Some(code), Some((point, _))) =
                (report_code, self.pane_pointer_context(pane, x, y))
            {
                if let Some(bytes) =
                    mouse_report(mode, point, code, ElementState::Pressed, self.modifiers)
                {
                    self.input_to_pane(pane, bytes);
                }
            }
        }

        self.request_redraw();
    }

    fn handle_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        let Some(pane) = self.active_pane_id() else {
            return;
        };
        let Some(mode) = self
            .terminals
            .get(&pane)
            .map(|runtime| *runtime.term.lock().mode())
        else {
            return;
        };

        match delta {
            MouseScrollDelta::LineDelta(columns, lines)
                if mode.contains(TermMode::MOUSE_MODE) && !self.modifiers.shift_key() =>
            {
                if let Some((x, y)) = self.cursor_position {
                    if let Some((point, _)) = self.pane_pointer_context(pane, x, y) {
                        for _ in 0..lines.abs().round() as usize {
                            let code = if lines > 0.0 { 64 } else { 65 };
                            if let Some(bytes) = mouse_report(
                                mode,
                                point,
                                code,
                                ElementState::Pressed,
                                self.modifiers,
                            ) {
                                self.input_to_pane(pane, bytes);
                            }
                        }
                        for _ in 0..columns.abs().round() as usize {
                            let code = if columns > 0.0 { 66 } else { 67 };
                            if let Some(bytes) = mouse_report(
                                mode,
                                point,
                                code,
                                ElementState::Pressed,
                                self.modifiers,
                            ) {
                                self.input_to_pane(pane, bytes);
                            }
                        }
                    }
                }
            }
            MouseScrollDelta::LineDelta(_, lines) => {
                if let Some(runtime) = self.terminals.get(&pane) {
                    runtime
                        .term
                        .lock()
                        .scroll_display(Scroll::Delta(lines.round() as i32));
                }
            }
            MouseScrollDelta::PixelDelta(position) => {
                if let Some(size_info) = self.pane_size_info(pane) {
                    let lines = (position.y as f32 / size_info.cell_height()).round() as i32;
                    if lines != 0 {
                        if let Some(runtime) = self.terminals.get(&pane) {
                            runtime.term.lock().scroll_display(Scroll::Delta(lines));
                        }
                    }
                }
            }
        }

        self.request_redraw();
    }

    fn queue_workspace_snapshot_save(&mut self) {
        self.workspace_snapshot_dirty = true;
        let snapshot = WorkspaceSnapshot::from_workspace(&self.workspace);
        let Some(worker) = self.persistence_worker.as_ref() else {
            self.push_error_message(format!(
                "failed to queue {}: persistence worker unavailable",
                self.paths.workspace.display()
            ));
            return;
        };
        if let Err(error) = worker.send(PersistenceRequest::SaveWorkspace(snapshot)) {
            self.push_error_message(format!(
                "failed to queue {}: {}",
                self.paths.workspace.display(),
                error
            ));
            return;
        }
        self.pending_workspace_saves = self.pending_workspace_saves.saturating_add(1);
    }

    fn active_pane_is_reconnect_pending(&self) -> bool {
        matches!(
            self.workspace.active_pane().map(|pane| &pane.state),
            Some(SessionState::ReconnectPending { .. })
        )
    }

    fn has_pending_reconnects(&self) -> bool {
        self.workspace
            .panes
            .values()
            .any(|pane| matches!(pane.state, SessionState::ReconnectPending { .. }))
    }

    fn next_reconnect_wakeup(&self, now: Instant) -> Option<Instant> {
        let next_retry = self
            .workspace
            .panes
            .values()
            .filter_map(|pane| match pane.state {
                SessionState::ReconnectPending { retry_at, .. } => Some(retry_at),
                _ => None,
            })
            .min()?;

        Some(next_retry.min(now + Duration::from_secs(1)))
    }

    fn retry_due_reconnects(&mut self) -> Result<(), String> {
        let now = Instant::now();
        let due: Vec<_> = self
            .workspace
            .panes
            .iter()
            .filter_map(|(pane, state)| match state.state {
                SessionState::ReconnectPending {
                    attempt, retry_at, ..
                } if retry_at <= now => Some((*pane, attempt)),
                _ => None,
            })
            .collect();

        for (pane, attempt) in due {
            self.retry_ssh_pane(pane, attempt)?;
        }

        Ok(())
    }

    fn retry_ssh_pane(&mut self, pane: PaneId, _attempt: u32) -> Result<(), String> {
        let Some(old_term) = self
            .terminals
            .get(&pane)
            .map(|runtime| runtime.term.clone())
        else {
            return Ok(());
        };

        if let Some(state) = self.workspace.panes.get_mut(&pane) {
            state.state = SessionState::Starting;
        }
        self.spawn_pane_runtime(pane, Some(old_term));

        self.request_redraw();
        Ok(())
    }

    fn retry_active_reconnect_now(&mut self) {
        let Some(pane) = self.active_pane_id() else {
            return;
        };
        let Some(state) = self.workspace.panes.get_mut(&pane) else {
            return;
        };

        if let SessionState::ReconnectPending { retry_at, .. } = &mut state.state {
            *retry_at = Instant::now();
            self.request_redraw();
        }
    }

    fn cancel_active_reconnect(&mut self) {
        let Some(pane) = self.active_pane_id() else {
            return;
        };
        let Some(state) = self.workspace.panes.get_mut(&pane) else {
            return;
        };

        if matches!(state.state, SessionState::ReconnectPending { .. }) {
            state.state = SessionState::Exited {
                code: None,
                expected: true,
            };
            self.reconnect_attempts.remove(&pane);
            self.request_redraw();
        }
    }

    fn ssh_drawer_entries(&self) -> Vec<ssh_drawer::SshDrawerEntry> {
        ssh_drawer::build_entries(
            &self.ssh_connections,
            &self.ssh_discovered_hosts,
            &self.ssh_drawer_query,
        )
    }

    fn open_ssh_drawer(&mut self) {
        self.ssh_drawer_query.clear();
        self.ime_preedit = None;
        if let Err(error) = self.reload_ssh_drawer_data() {
            eprintln!("failed to prepare ssh drawer: {error}");
        }
        self.ssh_drawer_selected = 0;
        self.ssh_drawer_open = true;
        self.request_redraw();
    }

    fn close_ssh_drawer(&mut self) {
        self.ssh_drawer_open = false;
        self.ime_preedit = None;
        self.request_redraw();
    }

    fn reload_ssh_drawer_data(&mut self) -> Result<(), String> {
        let ssh_config_path = ssh_config_path()?;
        self.ssh_connections = aether_core::load_connections(&self.paths.connections)
            .unwrap_or_else(|error| {
                eprintln!(
                    "failed to load {}: {}",
                    self.paths.connections.display(),
                    error
                );
                ConnectionsFile::default()
            });
        self.ssh_discovered_hosts =
            aether_core::discover_hosts(&ssh_config_path).unwrap_or_else(|error| {
                eprintln!("failed to scan {}: {}", ssh_config_path.display(), error);
                Vec::new()
            });
        self.clamp_drawer_selection();
        Ok(())
    }

    fn record_profile_launch(&mut self, profile_index: usize) {
        let Some(profile) = self.ssh_connections.profiles.get_mut(profile_index) else {
            return;
        };
        profile.last_used_unix_ms = Some(unix_timestamp_ms());

        let Some(worker) = self.persistence_worker.as_ref() else {
            self.push_error_message(format!(
                "failed to queue {}: persistence worker unavailable",
                self.paths.connections.display()
            ));
            return;
        };
        if let Err(error) = worker.send(PersistenceRequest::SaveConnections(
            self.ssh_connections.clone(),
        )) {
            self.push_error_message(format!(
                "failed to queue {}: {}",
                self.paths.connections.display(),
                error
            ));
        }
    }

    fn adjust_sessions_to_start_for_manual_connect(
        &mut self,
        effect: &mut WorkspaceEffect,
        dormant_before: &HashSet<PaneId>,
    ) {
        effect.sessions_to_start.retain(|pane| {
            let needs_manual_connect = dormant_before.contains(pane)
                && self.workspace.panes.get(pane).is_some_and(|state| {
                    matches!(
                        state.spec,
                        SessionSpec::Ssh(ref ssh) if !ssh.auto_reconnect
                    )
                });
            if needs_manual_connect {
                if let Some(state) = self.workspace.panes.get_mut(pane) {
                    state.state = SessionState::Exited {
                        code: None,
                        expected: false,
                    };
                }
                false
            } else {
                true
            }
        });
    }

    fn handle_workspace_effect(&mut self, mut effect: WorkspaceEffect) -> Result<(), String> {
        for pane in effect.sessions_to_stop.drain(..) {
            if let Some(runtime) = self.terminals.get(&pane) {
                let _ = runtime.shutdown();
            }
            self.terminals.remove(&pane);
            self.pane_sizes.remove(&pane);
            self.pending_exit_codes.remove(&pane);
            self.reconnect_attempts.remove(&pane);
        }

        if !effect.sessions_to_start.is_empty() {
            self.spawn_visible_terminals()?;
        }

        self.sync_terminal_sizes()?;

        if effect.save_snapshot {
            self.queue_workspace_snapshot_save();
        }

        self.request_redraw();
        Ok(())
    }

    fn apply_workspace_action(&mut self, action: WorkspaceAction) -> Result<(), String> {
        let dormant_before: HashSet<_> = self
            .workspace
            .panes
            .iter()
            .filter_map(|(pane, state)| {
                matches!(state.state, SessionState::Dormant).then_some(*pane)
            })
            .collect();
        let mut effect = self
            .workspace
            .apply(action)
            .map_err(|error| error.to_string())?;
        self.adjust_sessions_to_start_for_manual_connect(&mut effect, &dormant_before);
        self.handle_workspace_effect(effect)
    }

    fn clamp_drawer_selection(&mut self) {
        let len = self.ssh_drawer_entries().len();
        self.ssh_drawer_selected = if len == 0 {
            0
        } else {
            self.ssh_drawer_selected.min(len - 1)
        };
    }

    fn move_drawer_selection(&mut self, delta: isize) {
        let len = self.ssh_drawer_entries().len();
        if len == 0 {
            self.ssh_drawer_selected = 0;
        } else {
            let max = len.saturating_sub(1) as isize;
            let next = (self.ssh_drawer_selected as isize + delta).clamp(0, max);
            self.ssh_drawer_selected = next as usize;
        }
        self.request_redraw();
    }

    fn launch_selected_ssh_entry(&mut self, split: bool) -> Result<(), String> {
        let entries = self.ssh_drawer_entries();
        let Some(entry) = entries.get(self.ssh_drawer_selected).cloned() else {
            return Ok(());
        };

        let action = if split {
            WorkspaceAction::SplitActiveWith(SessionSpec::Ssh(entry.spec.clone()), Axis::Horizontal)
        } else {
            WorkspaceAction::NewSshTab(entry.spec.clone())
        };
        self.apply_workspace_action(action)?;
        self.close_ssh_drawer();

        if let ssh_drawer::SshDrawerEntryKind::Profile { profile_index } = entry.kind {
            self.record_profile_launch(profile_index);
        }

        Ok(())
    }

    fn activate_tab_offset(&mut self, offset: isize) -> Result<(), String> {
        let len = self.workspace.tabs.len();
        if len <= 1 {
            return Ok(());
        }

        let current = self
            .workspace
            .tabs
            .iter()
            .position(|tab| tab.id == self.workspace.active_tab)
            .unwrap_or(0);
        let next = (current as isize + offset).rem_euclid(len as isize) as usize;
        let tab_id = self.workspace.tabs[next].id;
        self.apply_workspace_action(WorkspaceAction::ActivateTab(tab_id))
    }

    fn retry_failed_pane(&mut self, pane: PaneId) {
        let existing_term = self
            .terminals
            .get(&pane)
            .map(|runtime| runtime.term.clone());
        if let Some(state) = self.workspace.panes.get_mut(&pane) {
            state.state = SessionState::Starting;
        }
        self.spawn_pane_runtime(pane, existing_term);
        self.request_redraw();
    }

    fn connect_exited_pane(&mut self, pane: PaneId) {
        if let Some(state) = self.workspace.panes.get_mut(&pane) {
            state.state = SessionState::Starting;
        }
        self.spawn_pane_runtime(pane, None);
        self.request_redraw();
    }

    fn perform_pane_action(&mut self, pane: PaneId, action: PaneActionKind) -> Result<(), String> {
        match action {
            PaneActionKind::Retry => {
                self.retry_failed_pane(pane);
                Ok(())
            }
            PaneActionKind::ClosePane => {
                self.apply_workspace_action(WorkspaceAction::ClosePane(pane))
            }
            PaneActionKind::OpenConfigDirectory => self.open_config_file(),
            PaneActionKind::Connect => {
                self.connect_exited_pane(pane);
                Ok(())
            }
        }
    }

    fn pane_overlay_buttons(&self, pane: PaneId, rect: Rect) -> Vec<PaneActionButton> {
        let Some(state) = self.workspace.panes.get(&pane) else {
            return Vec::new();
        };

        let labels: Vec<(PaneActionKind, &'static str)> = match (&state.state, &state.spec) {
            (SessionState::Failed(SessionFailure::PtyCreation(_)), _) => vec![
                (PaneActionKind::Retry, "Retry"),
                (PaneActionKind::ClosePane, "Close Pane"),
            ],
            (SessionState::Failed(SessionFailure::SshExecutableMissing), _) => vec![
                (PaneActionKind::OpenConfigDirectory, "Open Config Directory"),
                (PaneActionKind::Retry, "Retry"),
                (PaneActionKind::ClosePane, "Close Pane"),
            ],
            (SessionState::Failed(SessionFailure::SshPermanent { .. }), _) => vec![
                (PaneActionKind::Retry, "Retry"),
                (PaneActionKind::ClosePane, "Close Pane"),
            ],
            (
                SessionState::Exited {
                    expected: false, ..
                },
                SessionSpec::Ssh(ssh),
            ) if !ssh.auto_reconnect => vec![
                (PaneActionKind::Connect, "Connect"),
                (PaneActionKind::ClosePane, "Close Pane"),
            ],
            _ => Vec::new(),
        };

        if labels.is_empty() {
            return Vec::new();
        }

        let cell_width = self.cell_width.unwrap_or(8.0);
        let button_height = self.cell_height.unwrap_or(14.0) + 10.0;
        let gap = 8.0;
        let total_width: f32 = labels
            .iter()
            .map(|(_, label)| (*label).len() as f32 * cell_width + 24.0)
            .sum::<f32>()
            + gap * labels.len().saturating_sub(1) as f32;
        let mut x = rect.x + ((rect.width - total_width).max(0.0) / 2.0);
        let y = rect.y + rect.height * 0.6;

        labels
            .into_iter()
            .map(|(action, label)| {
                let width = label.len() as f32 * cell_width + 24.0;
                let button = PaneActionButton {
                    rect: Rect::new(x, y, width, button_height),
                    action,
                    label,
                };
                x += width + gap;
                button
            })
            .collect()
    }

    fn pane_action_at_position(&self, pane: PaneId, x: f32, y: f32) -> Option<PaneActionKind> {
        let rects = self.pane_rects()?;
        let rect = rects.get(&pane).copied()?;
        self.pane_overlay_buttons(pane, rect)
            .into_iter()
            .find(|button| {
                x >= button.rect.x
                    && x <= button.rect.x + button.rect.width
                    && y >= button.rect.y
                    && y <= button.rect.y + button.rect.height
            })
            .map(|button| button.action)
    }

    fn pane_close_at_position(&self, x: f32, y: f32) -> Option<PaneId> {
        let rects = self.pane_rects()?;
        if rects.len() <= 1 {
            return None;
        }
        let scale_factor = self.window_geometry()?.scale_factor;
        rects.into_iter().find_map(|(pane, rect)| {
            point_in_rect(pane_close_button(rect, scale_factor), x, y).then_some(pane)
        })
    }

    fn default_pane_action(&self, pane: PaneId) -> Option<PaneActionKind> {
        let state = self.workspace.panes.get(&pane)?;
        match (&state.state, &state.spec) {
            (SessionState::Failed(_), _) => Some(PaneActionKind::Retry),
            (
                SessionState::Exited {
                    expected: false, ..
                },
                SessionSpec::Ssh(ssh),
            ) if !ssh.auto_reconnect => Some(PaneActionKind::Connect),
            _ => None,
        }
    }

    fn perform_shortcut(&mut self, action: ShortcutAction) -> Result<(), String> {
        match action {
            ShortcutAction::NewLocalTab => {
                self.apply_workspace_action(WorkspaceAction::NewLocalTab)
            }
            ShortcutAction::CloseActive => {
                if let Some(active) = self.workspace.active_pane() {
                    self.apply_workspace_action(WorkspaceAction::ClosePane(active.id))
                } else {
                    Ok(())
                }
            }
            ShortcutAction::SplitHorizontal => {
                self.apply_workspace_action(WorkspaceAction::SplitActive(Axis::Horizontal))
            }
            ShortcutAction::SplitVertical => {
                self.apply_workspace_action(WorkspaceAction::SplitActive(Axis::Vertical))
            }
            ShortcutAction::ToggleSshDrawer => {
                if self.ssh_drawer_open {
                    self.close_ssh_drawer();
                } else {
                    self.open_ssh_drawer();
                }
                Ok(())
            }
            ShortcutAction::Search => {
                self.search_state.get_or_insert_with(SearchState::default);
                self.request_redraw();
                Ok(())
            }
            ShortcutAction::NextTab => self.activate_tab_offset(1),
            ShortcutAction::PreviousTab => self.activate_tab_offset(-1),
            ShortcutAction::Focus(direction) => {
                self.apply_workspace_action(WorkspaceAction::Focus(direction))
            }
            ShortcutAction::ResizeActive(direction) => {
                self.apply_workspace_action(WorkspaceAction::ResizeActive(direction))
            }
        }
    }

    fn build_ui_scene(&self, geometry: &UiGeometry, pane_rects: &HashMap<PaneId, Rect>) -> UiScene {
        let mut scene = UiScene::default();
        let cell_width = self.ui_cell_width.unwrap_or(1.0);
        let cell_height = self.ui_cell_height.unwrap_or(1.0);

        scene.extend(tab_bar::build(
            geometry,
            &self.workspace,
            &self.theme,
            cell_width,
            cell_height,
        ));
        scene.extend(icon_rail::build(
            geometry,
            &self.theme,
            cell_width,
            cell_height,
        ));
        scene.extend(status_bar::build(
            geometry,
            &self.workspace,
            &self.theme,
            cell_width,
            cell_height,
            self.workspace_snapshot_dirty,
            self.search_state.is_some(),
        ));
        let ssh_entries = self.ssh_drawer_entries();
        scene.extend(ssh_drawer::build(
            geometry,
            &self.theme,
            cell_width,
            cell_height,
            &self.ssh_drawer_query,
            self.ssh_drawer_open
                .then_some(self.ime_preedit.as_deref())
                .flatten(),
            &ssh_entries,
            self.ssh_drawer_selected,
        ));

        if let Some(active) = self
            .workspace
            .active_pane()
            .and_then(|pane| pane_rects.get(&pane.id).copied())
        {
            scene.extend(active_pane_scene(
                active,
                self.theme.palette[4],
                pane_rects.len(),
                geometry.scale_factor,
            ));
        }

        if pane_rects.len() > 1 {
            for rect in pane_rects.values().copied() {
                scene.extend(pane_close_scene(
                    rect,
                    self.theme.background,
                    self.theme.foreground,
                    cell_width,
                    cell_height,
                    geometry.scale_factor,
                ));
            }
        }

        for (pane, rect) in pane_rects {
            scene.extend(self.pane_overlay_scene(*pane, *rect, cell_width, cell_height));
        }

        if let Some(search_state) = &self.search_state {
            scene.extend(search_overlay::build(
                geometry,
                &self.theme,
                cell_width,
                cell_height,
                search_state,
                self.search_state.as_ref().and(self.ime_preedit.as_deref()),
            ));
        }

        if let Some((x, y)) = self.cursor_position {
            if let Some(target) = geometry.hit_target(x, y, self.workspace.tabs.len()) {
                scene.extend(tooltip_scene(
                    geometry,
                    target,
                    (x, y),
                    self.theme.background,
                    self.theme.foreground,
                    (cell_width, cell_height),
                ));
            }
        }

        if self.error_overlay_visible && !self.startup_errors.is_empty() {
            scene.extend(error_overlay_scene(
                geometry.window,
                &self.startup_errors,
                self.theme.background,
                self.theme.foreground,
                cell_width,
                cell_height,
            ));
        }

        scene
    }

    fn pane_overlay_scene(
        &self,
        pane: PaneId,
        rect: Rect,
        cell_width: f32,
        cell_height: f32,
    ) -> UiScene {
        let Some(state) = self.workspace.panes.get(&pane) else {
            return UiScene::default();
        };
        let (title, detail) = match (&state.state, &state.spec) {
            (SessionState::Failed(SessionFailure::PtyCreation(detail)), _) => {
                ("PTY creation failure", Some(detail.as_str()))
            }
            (SessionState::Failed(SessionFailure::SshExecutableMissing), _) => (
                "ssh executable missing",
                Some("Check your OpenSSH installation"),
            ),
            (SessionState::Failed(SessionFailure::SshPermanent { detail, .. }), _) => {
                ("Permanent SSH failure", Some(detail.as_str()))
            }
            (
                SessionState::Exited {
                    expected: false, ..
                },
                SessionSpec::Ssh(ssh),
            ) if !ssh.auto_reconnect => (
                "Manual SSH reconnect",
                Some("This restored tab is waiting for Connect"),
            ),
            _ => return UiScene::default(),
        };

        let mut scene = UiScene::default();
        let overlay = Rect::new(
            rect.x + 24.0,
            rect.y + (rect.height * 0.2).max(24.0),
            (rect.width - 48.0).max(80.0),
            (rect.height * 0.52).max(88.0),
        );
        let panel_bg = crate::ui::shift_color(self.theme.background, 18);
        let button_bg = crate::ui::shift_color(self.theme.background, 28);
        scene.push_block(overlay, panel_bg, 0.95);
        scene.push_label(
            crate::ui::label_point(overlay, cell_width, cell_height, 12.0, 12.0),
            title,
            self.theme.foreground,
            panel_bg,
        );
        if let Some(detail) = detail {
            scene.push_label(
                crate::ui::label_point(overlay, cell_width, cell_height, 12.0, 32.0),
                truncate_overlay_text(detail, overlay.width, cell_width),
                self.theme.foreground,
                panel_bg,
            );
        }

        for button in self.pane_overlay_buttons(pane, rect) {
            scene.push_block(button.rect, button_bg, 1.0);
            scene.push_label(
                crate::ui::label_point(button.rect, cell_width, cell_height, 10.0, 6.0),
                button.label,
                self.theme.foreground,
                button_bg,
            );
        }

        scene
    }

    fn draw(&mut self) -> Result<(), String> {
        let window = self
            .window
            .as_ref()
            .ok_or_else(|| "window missing".to_string())?;
        let geometry = self
            .window_geometry()
            .ok_or_else(|| "geometry missing".to_string())?;
        let rects = self
            .pane_rects()
            .ok_or_else(|| "pane rects missing".to_string())?;
        let framebuffer = window.inner_size();
        let panes = self.visible_panes();
        let pane_size_infos: HashMap<_, _> = panes
            .iter()
            .filter_map(|pane| self.pane_size_info(*pane).map(|size| (*pane, size)))
            .collect();
        let ui_size_info = self
            .window_size_info()
            .ok_or_else(|| "ui size missing".to_string())?;
        let ui_scene = self.build_ui_scene(&geometry, &rects);
        let active_pane = self.active_pane_id();
        let active_search_query = self.search_state.as_ref().map(|state| state.query.clone());
        let inline_ime_preedit = (self.search_state.is_none() && !self.ssh_drawer_open)
            .then(|| self.ime_preedit.clone())
            .flatten();
        let renderer = self
            .renderer
            .as_mut()
            .ok_or_else(|| "renderer missing".to_string())?;
        let glyph_cache = self
            .glyph_cache
            .as_mut()
            .ok_or_else(|| "glyph cache missing".to_string())?;
        let ui_glyph_cache = self
            .ui_glyph_cache
            .as_mut()
            .ok_or_else(|| "UI glyph cache missing".to_string())?;
        let surface = self
            .surface
            .as_ref()
            .ok_or_else(|| "surface missing".to_string())?;
        let context = self
            .context
            .as_ref()
            .ok_or_else(|| "context missing".to_string())?;
        let metrics = glyph_cache.font_metrics();

        renderer.clear(self.theme.background, self.theme.opacity);
        if renderer.was_context_reset() {
            return Err("OpenGL context reset".into());
        }

        for pane in panes {
            let rect = match rects.get(&pane).copied() {
                Some(rect) => rect,
                None => continue,
            };
            let size_info = match pane_size_infos.get(&pane).copied() {
                Some(size_info) => size_info,
                None => continue,
            };
            let runtime = match self.terminals.get(&pane) {
                Some(runtime) => runtime,
                None => continue,
            };

            let viewport = PaneViewport::from_top_left(
                rect,
                framebuffer.width as f32,
                framebuffer.height as f32,
            );
            renderer.begin_pane(viewport);
            renderer.resize(&size_info);

            let term = runtime.term.lock();
            let match_state = if active_pane.is_some_and(|active| active == pane) {
                active_search_query
                    .as_deref()
                    .map(|query| search_overlay::visible_match_state(&term, query))
                    .unwrap_or_default()
            } else {
                TerminalMatchState::default()
            };
            let mut content = RenderableContent::new(&self.theme, &term, match_state);
            let mut render_lines = RenderLines::new();
            let cells: Vec<_> = content
                .by_ref()
                .inspect(|cell| render_lines.update(cell))
                .collect();
            let cursor = content.cursor();

            renderer.draw_cells(&size_info, glyph_cache, cells.into_iter());
            if active_pane.is_some_and(|active| active == pane) {
                if let Some(preedit) = inline_ime_preedit.as_deref() {
                    renderer.draw_string(
                        cursor.point(),
                        self.theme.foreground,
                        self.theme.background,
                        preedit.chars(),
                        &size_info,
                        glyph_cache,
                    );
                }

                let cursor_x = rect.x
                    + size_info.padding_x()
                    + cursor.point().column.0 as f32 * size_info.cell_width();
                let cursor_y = rect.y
                    + size_info.padding_y()
                    + cursor.point().line as f32 * size_info.cell_height();
                window.set_ime_cursor_area(
                    PhysicalPosition::new(cursor_x.round() as i32, cursor_y.round() as i32),
                    PhysicalSize::new(
                        size_info.cell_width().round().max(1.0) as u32,
                        size_info.cell_height().round().max(1.0) as u32,
                    ),
                );
            }

            let mut overlays = render_lines.rects(&metrics, &size_info);
            overlays.extend(cursor_rects(cursor, &size_info));
            renderer.draw_rects(&size_info, &metrics, overlays);
            renderer.end_pane();
        }

        Self::draw_scene(
            renderer,
            ui_glyph_cache,
            &ui_size_info,
            geometry.window,
            framebuffer.width as f32,
            framebuffer.height as f32,
            ui_scene,
        );

        window.pre_present_notify();
        surface
            .swap_buffers(context)
            .map_err(|error| error.to_string())?;
        renderer.finish();
        self.maybe_write_benchmark_ready();
        Ok(())
    }

    fn maybe_write_benchmark_ready(&mut self) {
        let Some(benchmark) = self.benchmark.as_mut() else {
            return;
        };
        if let Err(error) = benchmark.maybe_write_ready(&self.workspace) {
            eprintln!("failed to write benchmark ready file: {error}");
        }
    }

    fn handle_core_event(&mut self, event: CoreEvent) {
        match event {
            CoreEvent::Wakeup(_)
            | CoreEvent::CursorBlinkingChanged(_)
            | CoreEvent::MouseCursorDirty(_) => {
                self.request_redraw();
            }
            CoreEvent::Title { pane, title } => {
                if let Some(state) = self.workspace.panes.get_mut(&pane) {
                    state.title = title.clone();
                }
                if self
                    .workspace
                    .active_pane()
                    .is_some_and(|active| active.id == pane)
                {
                    if let Some(window) = &self.window {
                        window.set_title(&title);
                    }
                }
                self.request_redraw();
            }
            CoreEvent::ResetTitle(pane) => {
                if self
                    .workspace
                    .active_pane()
                    .is_some_and(|active| active.id == pane)
                {
                    if let Some(window) = &self.window {
                        window.set_title("Aether");
                    }
                }
                self.request_redraw();
            }
            CoreEvent::PtyWrite { pane, text } => {
                if let Some(runtime) = self.terminals.get(&pane) {
                    let _ = runtime.input(text.into_bytes());
                }
            }
            CoreEvent::TextAreaSizeRequest { pane, formatter } => {
                if let (Some(size), Some(runtime)) =
                    (self.pane_window_size(pane), self.terminals.get(&pane))
                {
                    let _ = runtime.input(formatter(size).into_bytes());
                }
            }
            CoreEvent::ColorRequest {
                pane,
                index,
                formatter,
            } => {
                if let Some(runtime) = self.terminals.get(&pane) {
                    let color = self
                        .theme
                        .palette
                        .get(index)
                        .copied()
                        .unwrap_or(self.theme.foreground);
                    let _ = runtime.input(formatter(color.0).into_bytes());
                }
            }
            CoreEvent::CurrentDirectory { pane, cwd } => {
                if let Some(state) = self.workspace.panes.get_mut(&pane) {
                    let changed = state.cwd.as_ref() != Some(&cwd);
                    state.cwd = Some(cwd);
                    if changed && matches!(state.spec, SessionSpec::Local(_)) {
                        self.queue_workspace_snapshot_save();
                    }
                }
            }
            CoreEvent::ClipboardStore { text, .. } => {
                if let Some(clipboard) = &mut self.clipboard {
                    let _ = clipboard.set_contents(text);
                }
            }
            CoreEvent::ClipboardLoad {
                pane,
                formatter,
                clipboard: _clipboard,
            } => {
                if let (Some(runtime), Some(clipboard)) =
                    (self.terminals.get(&pane), self.clipboard.as_mut())
                {
                    if let Ok(text) = clipboard.get_contents() {
                        let _ = runtime.input(formatter(&text).into_bytes());
                    }
                }
            }
            CoreEvent::ChildExit { pane, code } => {
                self.pending_exit_codes.insert(pane, code);
            }
            CoreEvent::Exit(pane) => {
                let code = self.pending_exit_codes.remove(&pane).flatten();
                if !self.workspace.panes.contains_key(&pane) {
                    self.terminals.remove(&pane);
                    self.pane_sizes.remove(&pane);
                    self.reconnect_attempts.remove(&pane);
                    self.request_redraw();
                    return;
                }

                let spec = self
                    .workspace
                    .panes
                    .get(&pane)
                    .map(|pane| pane.spec.clone());
                if self.workspace.panes.get(&pane).is_some_and(|pane| {
                    matches!(pane.state, SessionState::Exited { expected: true, .. })
                }) {
                    self.reconnect_attempts.remove(&pane);
                    self.request_redraw();
                    return;
                }
                let tail = self
                    .terminals
                    .get(&pane)
                    .map(|runtime| terminal_tail(&runtime.term, 16 * 1024))
                    .unwrap_or_default();

                match spec {
                    Some(SessionSpec::Local(_)) => {
                        if let Some(state) = self.workspace.panes.get_mut(&pane) {
                            state.state = SessionState::Exited {
                                code,
                                expected: false,
                            };
                        }
                        self.reconnect_attempts.remove(&pane);
                    }
                    Some(SessionSpec::Ssh(ssh)) => match classify_ssh_exit(code, &tail) {
                        ReconnectDecision::CleanExit => {
                            if let Some(state) = self.workspace.panes.get_mut(&pane) {
                                state.state = SessionState::Exited {
                                    code,
                                    expected: false,
                                };
                            }
                            self.reconnect_attempts.remove(&pane);
                        }
                        ReconnectDecision::Retry(reason) if ssh.auto_reconnect => {
                            let attempt = self.reconnect_attempts.get(&pane).copied().unwrap_or(0);
                            let retry_at =
                                Instant::now() + self.reconnect_policy.delay_for_attempt(attempt);
                            if let Some(runtime) = self.terminals.get(&pane) {
                                prepare_term_for_reconnect(&runtime.term, attempt);
                            }
                            self.reconnect_attempts
                                .insert(pane, attempt.saturating_add(1));
                            if let Some(state) = self.workspace.panes.get_mut(&pane) {
                                state.state = SessionState::ReconnectPending {
                                    attempt,
                                    retry_at,
                                    reason,
                                };
                            }
                        }
                        ReconnectDecision::Retry(_) => {
                            if let Some(state) = self.workspace.panes.get_mut(&pane) {
                                state.state = SessionState::Exited {
                                    code,
                                    expected: false,
                                };
                            }
                            self.reconnect_attempts.remove(&pane);
                        }
                        ReconnectDecision::Stop(reason) => {
                            if let Some(state) = self.workspace.panes.get_mut(&pane) {
                                state.state = SessionState::Failed(SessionFailure::SshPermanent {
                                    detail: disconnect_reason_detail(&reason),
                                    reason,
                                });
                            }
                            self.reconnect_attempts.remove(&pane);
                        }
                    },
                    None => {}
                }
                self.request_redraw();
            }
            CoreEvent::Bell(_) => {}
        }
    }

    fn handle_keyboard(&mut self, event: winit::event::KeyEvent) -> Result<(), String> {
        if let RendererState::Failed(error) = &self.renderer_state {
            if event.state == ElementState::Pressed
                && !event.repeat
                && matches!(
                    event.logical_key.as_ref(),
                    Key::Character("r") | Key::Character("R")
                )
            {
                eprintln!("retrying renderer after failure: {error}");
                self.renderer_state = RendererState::Reinitializing;
                self.request_redraw();
                return Ok(());
            }
        }

        if self.error_overlay_visible
            && event.state == ElementState::Pressed
            && !event.repeat
            && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Escape))
        {
            self.dismiss_error_overlay();
            return Ok(());
        }

        if event.state == ElementState::Pressed && !event.repeat {
            if let Some(action) = map_shortcut(event.physical_key, self.modifiers) {
                self.perform_shortcut(action)?;
                return Ok(());
            }
        }

        if self.search_state.is_some() {
            return self.handle_search_keyboard(&event);
        }

        if self.ssh_drawer_open {
            return self.handle_drawer_keyboard(&event);
        }

        if self.active_pane_is_reconnect_pending()
            && event.state == ElementState::Pressed
            && !event.repeat
        {
            match event.logical_key.as_ref() {
                Key::Named(NamedKey::Enter) => {
                    self.retry_active_reconnect_now();
                    return Ok(());
                }
                Key::Named(NamedKey::Escape) => {
                    self.cancel_active_reconnect();
                    return Ok(());
                }
                _ => {}
            }
        }

        if event.state == ElementState::Pressed && !event.repeat && self.modifiers.super_key() {
            match event.logical_key.as_ref() {
                Key::Character("c") | Key::Character("C") => {
                    let _ = self.copy_selection_to_clipboard();
                }
                Key::Character("v") | Key::Character("V") => {
                    if !self.active_pane_is_reconnect_pending() {
                        let _ = self.paste_clipboard_to_active_pane();
                    }
                }
                _ => {}
            }
            return Ok(());
        }

        if self.ime_preedit.is_some() && event.state == ElementState::Pressed {
            return Ok(());
        }

        if self.active_pane_is_reconnect_pending() {
            return Ok(());
        }

        let Some(pane) = self.active_pane_id() else {
            return Ok(());
        };
        if event.state == ElementState::Pressed
            && !event.repeat
            && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Enter))
        {
            if let Some(action) = self.default_pane_action(pane) {
                self.perform_pane_action(pane, action)?;
                return Ok(());
            }
        }
        let mode = self.active_term_mode().unwrap_or_else(TermMode::empty);
        let bytes = terminal_key_bytes(event, self.modifiers, mode);
        if !bytes.is_empty() {
            self.input_to_pane(pane, bytes);
        }
        Ok(())
    }

    fn handle_persistence_finished(&mut self, path: std::path::PathBuf, error: Option<String>) {
        if path == self.paths.workspace {
            self.pending_workspace_saves = self.pending_workspace_saves.saturating_sub(1);
            if error.is_none() && self.pending_workspace_saves == 0 {
                self.workspace_snapshot_dirty = false;
            }
        }

        if let Some(error) = error {
            self.workspace_snapshot_dirty |= path == self.paths.workspace;
            self.push_error_message(error);
        }
    }

    fn handle_render_failure(&mut self, error: String) {
        self.enter_renderer_reinitializing(error);
    }

    fn try_reinitialize_renderer(&mut self, event_loop: &ActiveEventLoop) {
        if matches!(self.renderer_state, RendererState::Reinitializing) {
            if let Err(error) = self.ensure_graphics(event_loop) {
                self.fail_renderer_reinit(error);
            }
        }
    }

    fn handle_close_requested(&mut self, event_loop: &ActiveEventLoop) {
        if self.is_closing {
            event_loop.exit();
            return;
        }

        self.is_closing = true;
        self.queue_workspace_snapshot_save();
        for pane in self.workspace.panes.values_mut() {
            pane.state = SessionState::Exited {
                code: None,
                expected: true,
            };
        }
        for runtime in self.terminals.values() {
            let _ = runtime.shutdown();
        }
        if let Some(worker) = self.persistence_worker.take() {
            if let Err(error) = worker.shutdown() {
                eprintln!("failed to shut down persistence worker: {error}");
            }
        }
        event_loop.exit();
    }

    fn draw_scene(
        renderer: &mut SharedRenderer,
        glyph_cache: &mut GlyphCache,
        size_info: &SizeInfo,
        window_rect: Rect,
        framebuffer_width: f32,
        framebuffer_height: f32,
        scene: UiScene,
    ) {
        let viewport =
            PaneViewport::from_top_left(window_rect, framebuffer_width, framebuffer_height);
        renderer.begin_pane(viewport);
        renderer.resize(size_info);

        let metrics = glyph_cache.font_metrics();
        let rects = scene
            .blocks
            .into_iter()
            .map(|block| {
                RenderRect::new(
                    block.rect.x,
                    block.rect.y,
                    block.rect.width,
                    block.rect.height,
                    block.color,
                    block.alpha,
                )
            })
            .collect();
        renderer.draw_rects(size_info, &metrics, rects);

        for label in scene.labels {
            renderer.draw_string(
                label.point,
                label.fg,
                label.bg,
                label.text.chars(),
                size_info,
                glyph_cache,
            );
        }

        renderer.end_pane();
    }
}

impl ApplicationHandler<AppEvent> for AetherApp {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let Err(error) = self.retry_due_reconnects() {
            eprintln!("reconnect handling failed: {error}");
            event_loop.exit();
            return;
        }

        self.try_reinitialize_renderer(event_loop);

        if matches!(cause, StartCause::ResumeTimeReached { .. }) && self.has_pending_reconnects() {
            self.request_redraw();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.ensure_graphics(event_loop) {
            eprintln!("failed to initialize Aether window: {error}");
            self.fail_renderer_reinit(error);
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::Core(event) => self.handle_core_event(event),
            AppEvent::PersistenceFinished { path, error } => {
                self.handle_persistence_finished(path, error)
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.handle_close_requested(event_loop);
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw() {
                    self.handle_render_failure(error);
                }
            }
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    return;
                }

                if let (Some(surface), Some(context)) = (&self.surface, &self.context) {
                    surface.resize(
                        context,
                        NonZeroU32::new(size.width).unwrap(),
                        NonZeroU32::new(size.height).unwrap(),
                    );
                }

                if let Err(error) = self.sync_terminal_sizes() {
                    eprintln!("resize failed: {error}");
                    event_loop.exit();
                    return;
                }

                self.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Err(error) = self.handle_keyboard(event) {
                    eprintln!("keyboard handling failed: {error}");
                    event_loop.exit();
                }
            }
            WindowEvent::Ime(ime) => {
                if let Err(error) = self.handle_ime(ime) {
                    eprintln!("ime handling failed: {error}");
                    event_loop.exit();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Err(error) = self.handle_mouse_input(state, button) {
                    eprintln!("mouse handling failed: {error}");
                    event_loop.exit();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.handle_mouse_wheel(delta);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.handle_cursor_moved_event(position.x as f32, position.y as f32);
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_position = None;
                self.request_redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.try_reinitialize_renderer(event_loop);
        if let Some(deadline) = self.next_reconnect_wakeup(Instant::now()) {
            event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

fn compute_cell_size(font: &FontConfig, metrics: &crossfont::Metrics) -> (f32, f32) {
    let offset_x = f64::from(font.offset.x);
    let offset_y = f64::from(font.offset.y);

    (
        (metrics.average_advance + offset_x).floor().max(1.0) as f32,
        (metrics.line_height + offset_y).floor().max(1.0) as f32,
    )
}

fn keyboard_text(event: &winit::event::KeyEvent) -> Option<String> {
    event
        .text
        .as_deref()
        .map(str::to_owned)
        .or_else(|| event.logical_key.to_text().map(str::to_owned))
}

fn mouse_button_code(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Middle => Some(1),
        MouseButton::Right => Some(2),
        _ => None,
    }
}

fn cursor_rects(cursor: RenderableCursor, size_info: &SizeInfo) -> Vec<RenderRect> {
    let point = cursor.point();
    let x = point.column.0 as f32 * size_info.cell_width() + size_info.padding_x();
    let y = point.line as f32 * size_info.cell_height() + size_info.padding_y();
    let mut width = size_info.cell_width() * cursor.width().get() as f32;
    let height = size_info.cell_height();
    let thickness = (CURSOR_THICKNESS_RATIO * size_info.cell_width())
        .round()
        .max(1.0);
    let color = cursor.color();

    match cursor.shape() {
        alacritty_terminal::vte::ansi::CursorShape::Beam => {
            vec![RenderRect::new(x, y, thickness, height, color, 1.0)]
        }
        alacritty_terminal::vte::ansi::CursorShape::Underline => {
            vec![RenderRect::new(
                x,
                y + height - thickness,
                width,
                thickness,
                color,
                1.0,
            )]
        }
        alacritty_terminal::vte::ansi::CursorShape::HollowBlock => {
            width = width.max(thickness);
            vec![
                RenderRect::new(x, y, width, thickness, color, 1.0),
                RenderRect::new(x, y + height - thickness, width, thickness, color, 1.0),
                RenderRect::new(
                    x,
                    y + thickness,
                    thickness,
                    height - 2.0 * thickness,
                    color,
                    1.0,
                ),
                RenderRect::new(
                    x + width - thickness,
                    y + thickness,
                    thickness,
                    height - 2.0 * thickness,
                    color,
                    1.0,
                ),
            ]
        }
        _ => Vec::new(),
    }
}

fn ssh_config_path() -> Result<std::path::PathBuf, String> {
    directories::BaseDirs::new()
        .map(|dirs| dirs.home_dir().join(".ssh").join("config"))
        .ok_or_else(|| "failed to resolve user home directory".to_string())
}

fn unix_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

fn session_failure_from_spawn_error(error: aether_core::AetherError) -> SessionFailure {
    let detail = error.to_string();
    if matches!(error, aether_core::AetherError::Ssh(_))
        && ssh_error_looks_like_missing_binary(&detail)
    {
        SessionFailure::SshExecutableMissing
    } else {
        SessionFailure::PtyCreation(detail)
    }
}

fn ssh_error_looks_like_missing_binary(detail: &str) -> bool {
    let detail = detail.to_ascii_lowercase();
    detail.contains("no such file")
        || detail.contains("not found")
        || detail.contains("cannot find the file")
}

fn disconnect_reason_detail(reason: &DisconnectReason) -> String {
    match reason {
        DisconnectReason::Network => "SSH 连接已断开".into(),
        DisconnectReason::Authentication => "SSH 认证失败".into(),
        DisconnectReason::HostKey => "SSH 主机密钥校验失败".into(),
        DisconnectReason::Configuration => "SSH 配置错误".into(),
        DisconnectReason::NameResolution => "SSH 主机名解析失败".into(),
        DisconnectReason::Unknown => "SSH 会话已退出".into(),
    }
}

fn active_pane_scene(
    rect: Rect,
    color: crate::render::content::Rgb,
    pane_count: usize,
    scale_factor: f32,
) -> UiScene {
    if pane_count <= 1 || rect.width <= 0.0 || rect.height <= 0.0 {
        return UiScene::default();
    }

    let mut scene = UiScene::default();
    let thickness = (SPLIT_DIVIDER_WIDTH * scale_factor).max(2.0 * scale_factor);
    scene.push_block(
        Rect::new(
            rect.x,
            rect.y,
            thickness,
            rect.height.min(40.0 * scale_factor),
        ),
        color,
        1.0,
    );
    scene
}

fn pane_close_scene(
    pane: Rect,
    background: crate::render::content::Rgb,
    foreground: crate::render::content::Rgb,
    cell_width: f32,
    cell_height: f32,
    scale_factor: f32,
) -> UiScene {
    let mut scene = UiScene::default();
    let button = pane_close_button(pane, scale_factor);
    let button_bg = crate::ui::shift_color(background, 20);
    scene.push_block(button, button_bg, 0.96);
    scene.push_label(
        crate::ui::label_point(
            button,
            cell_width,
            cell_height,
            10.0 * scale_factor,
            6.0 * scale_factor,
        ),
        "x",
        foreground,
        button_bg,
    );
    scene
}

fn point_in_rect(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
}

fn error_overlay_scene(
    rect: Rect,
    errors: &[String],
    background: crate::render::content::Rgb,
    foreground: crate::render::content::Rgb,
    cell_width: f32,
    cell_height: f32,
) -> UiScene {
    let mut scene = UiScene::default();
    let panel = Rect::new(
        rect.x + rect.width * 0.12,
        rect.y + rect.height * 0.12,
        rect.width * 0.76,
        rect.height * 0.76,
    );
    scene.push_block(rect, background, 0.82);
    scene.push_block(panel, crate::ui::shift_color(background, 14), 0.96);
    scene.push_label(
        crate::ui::label_point(panel, cell_width, cell_height, 16.0, 16.0),
        "Startup and persistence errors",
        foreground,
        crate::ui::shift_color(background, 14),
    );

    for (index, error) in errors.iter().enumerate() {
        let y = 40.0 + index as f32 * (cell_height + 8.0);
        if y + cell_height > panel.height - 24.0 {
            break;
        }
        scene.push_label(
            crate::ui::label_point(panel, cell_width, cell_height, 16.0, y),
            truncate_overlay_text(error, panel.width - 32.0, cell_width),
            foreground,
            crate::ui::shift_color(background, 14),
        );
    }
    scene.push_label(
        crate::ui::label_point(panel, cell_width, cell_height, 16.0, panel.height - 28.0),
        "Press Esc to dismiss",
        foreground,
        crate::ui::shift_color(background, 14),
    );

    scene
}

fn truncate_overlay_text(text: &str, width: f32, cell_width: f32) -> String {
    if cell_width <= 0.0 {
        return text.to_owned();
    }
    let max_chars = (width / cell_width).floor().max(8.0) as usize;
    crate::ui::truncate_label(text, max_chars)
}

fn tooltip_scene(
    geometry: &UiGeometry,
    target: ChromeTarget,
    cursor: (f32, f32),
    background: crate::render::content::Rgb,
    foreground: crate::render::content::Rgb,
    cell_size: (f32, f32),
) -> UiScene {
    let mut scene = UiScene::default();
    let text = match target {
        ChromeTarget::NewTab => "New tab",
        ChromeTarget::ActivateTab(_) => "Activate tab",
        ChromeTarget::CloseTab(_) => "Close tab",
        ChromeTarget::SplitHorizontal => "Split left/right (Cmd+D)",
        ChromeTarget::SplitVertical => "Split top/bottom (Cmd+Shift+D)",
        ChromeTarget::ToggleSshDrawer => "Toggle SSH drawer",
        ChromeTarget::OpenConfigDirectory => "Open config file",
    };
    let (cursor_x, cursor_y) = cursor;
    let (cell_width, cell_height) = cell_size;
    let scale = geometry.scale_factor;
    let width = (text.len() as f32 * cell_width + 16.0 * scale).max(80.0 * scale);
    let height = 28.0 * scale;
    let x = (cursor_x + 14.0 * scale).min((geometry.window.width - width - 8.0 * scale).max(0.0));
    let y = (cursor_y + 14.0 * scale).min((geometry.window.height - height - 8.0 * scale).max(0.0));
    let rect = Rect::new(x, y, width, height);

    scene.push_block(rect, background, 1.0);
    scene.push_label(
        crate::ui::label_point(rect, cell_width, cell_height, 8.0 * scale, 6.0 * scale),
        text,
        foreground,
        background,
    );
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titlebar_clicks_do_not_share_terminal_click_sequence() {
        let now = Instant::now();
        let mut state = MouseUiState {
            last_click_at: Some(now),
            last_click_button: Some(MouseButton::Left),
            last_click_kind: Some(ClickKind::Single),
            ..MouseUiState::default()
        };

        assert_eq!(state.register_titlebar_click_at(now), ClickKind::Single);
        assert_eq!(
            state.register_titlebar_click_at(now + Duration::from_millis(100)),
            ClickKind::Double
        );
    }
}
