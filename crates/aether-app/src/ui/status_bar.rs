use std::time::Instant;

use aether_core::{SessionSpec, SessionState, Workspace};

use crate::render::content::Theme;

use super::{UiScene, label_point, shift_color};

pub fn build(
    geometry: &crate::geometry::UiGeometry,
    workspace: &Workspace,
    theme: &Theme,
    cell_width: f32,
    cell_height: f32,
    snapshot_pending: bool,
    search_visible: bool,
) -> UiScene {
    let mut scene = UiScene::default();
    let bg = shift_color(theme.background, 12);
    let fg = theme.foreground;
    let scale = geometry.scale_factor;
    scene.push_block(geometry.status_bar, bg, 1.0);

    let mut segments = Vec::new();
    if let Some(active) = workspace.active_pane() {
        segments.push(match active.spec {
            SessionSpec::Local(_) => "LOCAL".to_owned(),
            SessionSpec::Ssh(_) => "SSH".to_owned(),
        });
        segments.push(session_state_label(&active.state));
        if matches!(active.state, SessionState::ReconnectPending { .. }) {
            segments.push("Enter retry".into());
            segments.push("Esc cancel".into());
        }
    }
    segments.push(format!(
        "{} panes",
        workspace
            .active_tab()
            .map(|tab| tab.root.leaves().len())
            .unwrap_or(0)
    ));
    segments.push("UTF-8".into());
    if search_visible {
        segments.push("SEARCH".into());
    }
    if snapshot_pending {
        segments.push("SNAPSHOT".into());
    }

    scene.push_label(
        label_point(
            geometry.status_bar,
            cell_width,
            cell_height,
            12.0 * scale,
            7.0 * scale,
        ),
        segments.join(" | "),
        fg,
        bg,
    );

    scene
}

fn session_state_label(state: &SessionState) -> String {
    match state {
        SessionState::Dormant => "dormant".into(),
        SessionState::Starting => "starting".into(),
        SessionState::Running => "running".into(),
        SessionState::ReconnectPending {
            attempt, retry_at, ..
        } => {
            let remaining = retry_at.saturating_duration_since(Instant::now());
            let remaining_secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
            format!(
                "reconnect {} in {}s",
                attempt.saturating_add(1),
                remaining_secs
            )
        }
        SessionState::Exited { code, .. } => match code {
            Some(code) => format!("exit {code}"),
            None => "exit".into(),
        },
        SessionState::Failed(_) => "failed".into(),
    }
}
