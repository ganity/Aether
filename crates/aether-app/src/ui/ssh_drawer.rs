use crate::geometry::UiGeometry;
use crate::render::content::Theme;

use super::{UiScene, label_point, shift_color, truncate_label};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshDrawerEntryKind {
    Profile { profile_index: usize },
    Alias,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshDrawerEntry {
    pub kind: SshDrawerEntryKind,
    pub label: String,
    pub host: String,
    pub jump_host: Option<String>,
    pub spec: aether_core::SshSpec,
}

pub fn build_entries(
    connections: &aether_core::ConnectionsFile,
    discovered_aliases: &[String],
    query: &str,
) -> Vec<SshDrawerEntry> {
    let query = query.trim().to_ascii_lowercase();
    let matches_query = |label: &str, host: &str, jump_host: Option<&str>| {
        query.is_empty()
            || label.to_ascii_lowercase().contains(&query)
            || host.to_ascii_lowercase().contains(&query)
            || jump_host.is_some_and(|jump| jump.to_ascii_lowercase().contains(&query))
    };

    let mut entries: Vec<_> = connections
        .profiles
        .iter()
        .enumerate()
        .map(|(profile_index, profile)| SshDrawerEntry {
            kind: SshDrawerEntryKind::Profile { profile_index },
            label: profile.label.clone(),
            host: profile.host.clone(),
            jump_host: profile.jump_host.clone(),
            spec: profile.to_session_spec(),
        })
        .collect();
    entries.sort_by(|left, right| {
        right
            .spec
            .last_used_unix_ms
            .unwrap_or(0)
            .cmp(&left.spec.last_used_unix_ms.unwrap_or(0))
            .then_with(|| {
                left.label
                    .to_ascii_lowercase()
                    .cmp(&right.label.to_ascii_lowercase())
            })
            .then_with(|| {
                left.host
                    .to_ascii_lowercase()
                    .cmp(&right.host.to_ascii_lowercase())
            })
    });

    let mut filtered: Vec<_> = entries
        .into_iter()
        .filter(|entry| matches_query(&entry.label, &entry.host, entry.jump_host.as_deref()))
        .collect();

    filtered.extend(
        discovered_aliases
            .iter()
            .filter(|alias| matches_query(alias, alias, None))
            .map(|alias| SshDrawerEntry {
                kind: SshDrawerEntryKind::Alias,
                label: alias.clone(),
                host: alias.clone(),
                jump_host: None,
                spec: aether_core::SshSpec {
                    profile_id: alias.clone(),
                    host: alias.clone(),
                    user: None,
                    port: None,
                    jump_host: None,
                    identity_file: None,
                    auto_reconnect: true,
                    last_used_unix_ms: None,
                },
            }),
    );

    filtered
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    geometry: &UiGeometry,
    theme: &Theme,
    cell_width: f32,
    cell_height: f32,
    query: &str,
    preedit: Option<&str>,
    entries: &[SshDrawerEntry],
    selected: usize,
) -> UiScene {
    let mut scene = UiScene::default();
    let Some(drawer) = geometry.ssh_drawer else {
        return scene;
    };

    let drawer_bg = shift_color(theme.background, 20);
    let header_bg = shift_color(theme.background, 32);
    let hint_bg = shift_color(theme.background, 26);
    let fg = theme.foreground;

    scene.push_block(drawer, drawer_bg, 0.98);

    let header = aether_core::Rect::new(
        drawer.x,
        drawer.y,
        drawer.width,
        36.0_f32.min(drawer.height),
    );
    scene.push_block(header, header_bg, 1.0);
    scene.push_label(
        label_point(header, cell_width, cell_height, 12.0, 8.0),
        "SSH drawer",
        fg,
        header_bg,
    );

    let body = aether_core::Rect::new(drawer.x + 12.0, drawer.y + 52.0, drawer.width - 24.0, 32.0);
    scene.push_block(body, hint_bg, 1.0);
    let mut input_text = query.to_owned();
    if let Some(preedit) = preedit {
        input_text.push_str(preedit);
    }
    scene.push_label(
        label_point(body, cell_width, cell_height, 8.0, 8.0),
        if input_text.is_empty() {
            "Search hosts".to_owned()
        } else {
            input_text
        },
        fg,
        hint_bg,
    );

    let list_bg = shift_color(theme.background, 10);
    let list = aether_core::Rect::new(
        drawer.x + 12.0,
        drawer.y + 96.0,
        drawer.width - 24.0,
        (drawer.height - 164.0).max(0.0),
    );
    scene.push_block(list, list_bg, 1.0);

    let row_height = 38.0;
    let visible_count = (list.height / row_height).floor().max(0.0) as usize;
    let start = if visible_count == 0 || selected < visible_count {
        0
    } else {
        selected + 1 - visible_count
    };

    for (slot, (index, entry)) in entries
        .iter()
        .enumerate()
        .skip(start)
        .take(visible_count)
        .enumerate()
    {
        let y = list.y + slot as f32 * row_height;
        let row = aether_core::Rect::new(list.x + 4.0, y + 4.0, list.width - 8.0, row_height - 6.0);
        let selected_bg = if index == selected {
            shift_color(theme.background, 28)
        } else {
            list_bg
        };
        scene.push_block(row, selected_bg, 1.0);

        let prefix = match entry.kind {
            SshDrawerEntryKind::Profile { .. } => "PROFILE",
            SshDrawerEntryKind::Alias => "ALIAS",
        };
        scene.push_label(
            label_point(row, cell_width, cell_height, 8.0, 4.0),
            truncate_label(&format!("{prefix}  {}", entry.label), 28),
            fg,
            selected_bg,
        );

        let detail = entry
            .jump_host
            .as_ref()
            .map(|jump| format!("{} via {}", entry.host, jump))
            .unwrap_or_else(|| entry.host.clone());
        scene.push_label(
            label_point(row, cell_width, cell_height, 8.0, 20.0),
            truncate_label(&detail, 30),
            shift_color(fg, -24),
            selected_bg,
        );
    }

    if entries.is_empty() {
        scene.push_label(
            label_point(list, cell_width, cell_height, 8.0, 8.0),
            "No SSH matches",
            fg,
            list_bg,
        );
    }

    let help = aether_core::Rect::new(
        drawer.x + 12.0,
        drawer.y + drawer.height - 60.0,
        drawer.width - 24.0,
        48.0,
    );
    let help_bg = shift_color(theme.background, 12);
    scene.push_block(help, help_bg, 1.0);
    scene.push_label(
        label_point(help, cell_width, cell_height, 8.0, 6.0),
        "Enter connect  |  Cmd+Enter split",
        fg,
        help_bg,
    );
    scene.push_label(
        label_point(help, cell_width, cell_height, 8.0, 22.0),
        "Up/Down select",
        fg,
        help_bg,
    );

    scene
}

#[cfg(test)]
mod tests {
    use aether_core::{ConnectionsFile, SshProfile};

    use super::*;

    #[test]
    fn build_entries_sorts_profiles_and_appends_aliases() {
        let entries = build_entries(
            &ConnectionsFile {
                profiles: vec![
                    profile("staging", "Staging", "staging.internal", Some(10)),
                    profile("prod", "Production", "prod.internal", Some(30)),
                ],
            },
            &["jump-01".into(), "db-stage".into()],
            "",
        );

        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].label, "Production");
        assert_eq!(entries[1].label, "Staging");
        assert!(matches!(
            entries[0].kind,
            SshDrawerEntryKind::Profile { profile_index: 1 }
        ));
        assert!(matches!(entries[2].kind, SshDrawerEntryKind::Alias));
        assert_eq!(entries[2].host, "jump-01");
        assert_eq!(entries[3].host, "db-stage");
    }

    #[test]
    fn build_entries_filters_case_insensitively_across_label_host_and_jump_host() {
        let entries = build_entries(
            &ConnectionsFile {
                profiles: vec![SshProfile {
                    id: "prod".into(),
                    label: "Production".into(),
                    host: "api-prod".into(),
                    user: Some("deploy".into()),
                    port: Some(22),
                    jump_host: Some("jump-01".into()),
                    identity_file: None,
                    auto_reconnect: true,
                    last_used_unix_ms: Some(1),
                }],
            },
            &["db-stage".into()],
            "JUMP",
        );

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].host, "api-prod");

        let alias_entries =
            build_entries(&ConnectionsFile::default(), &["db-stage".into()], "stage");
        assert_eq!(alias_entries.len(), 1);
        assert_eq!(alias_entries[0].host, "db-stage");
    }

    fn profile(id: &str, label: &str, host: &str, last_used_unix_ms: Option<u64>) -> SshProfile {
        SshProfile {
            id: id.into(),
            label: label.into(),
            host: host.into(),
            user: None,
            port: None,
            jump_host: None,
            identity_file: None,
            auto_reconnect: true,
            last_used_unix_ms,
        }
    }
}
