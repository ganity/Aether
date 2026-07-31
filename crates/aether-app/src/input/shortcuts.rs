use aether_core::Direction;
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    NewLocalTab,
    CloseActive,
    SplitHorizontal,
    SplitVertical,
    ToggleSshDrawer,
    Search,
    NextTab,
    PreviousTab,
    Focus(Direction),
    ResizeActive(Direction),
}

pub fn map_shortcut(
    physical_key: PhysicalKey,
    modifiers: ModifiersState,
) -> Option<ShortcutAction> {
    let PhysicalKey::Code(code) = physical_key else {
        return None;
    };

    if is_cmd(modifiers) {
        return match code {
            KeyCode::KeyT => Some(ShortcutAction::NewLocalTab),
            KeyCode::KeyW => Some(ShortcutAction::CloseActive),
            KeyCode::KeyD => Some(ShortcutAction::SplitHorizontal),
            KeyCode::KeyF => Some(ShortcutAction::Search),
            _ => None,
        };
    }

    if is_cmd_shift(modifiers) {
        return match code {
            KeyCode::KeyD => Some(ShortcutAction::SplitVertical),
            KeyCode::KeyO => Some(ShortcutAction::ToggleSshDrawer),
            KeyCode::BracketRight => Some(ShortcutAction::NextTab),
            KeyCode::BracketLeft => Some(ShortcutAction::PreviousTab),
            _ => None,
        };
    }

    if is_cmd_option(modifiers) {
        return direction_from_arrow(code).map(ShortcutAction::Focus);
    }

    if is_cmd_control(modifiers) {
        return direction_from_arrow(code).map(ShortcutAction::ResizeActive);
    }

    None
}

fn is_cmd(modifiers: ModifiersState) -> bool {
    modifiers.super_key()
        && !modifiers.shift_key()
        && !modifiers.alt_key()
        && !modifiers.control_key()
}

fn is_cmd_shift(modifiers: ModifiersState) -> bool {
    modifiers.super_key()
        && modifiers.shift_key()
        && !modifiers.alt_key()
        && !modifiers.control_key()
}

fn is_cmd_option(modifiers: ModifiersState) -> bool {
    modifiers.super_key()
        && modifiers.alt_key()
        && !modifiers.shift_key()
        && !modifiers.control_key()
}

fn is_cmd_control(modifiers: ModifiersState) -> bool {
    modifiers.super_key()
        && modifiers.control_key()
        && !modifiers.shift_key()
        && !modifiers.alt_key()
}

fn direction_from_arrow(code: KeyCode) -> Option<Direction> {
    match code {
        KeyCode::ArrowLeft => Some(Direction::Left),
        KeyCode::ArrowRight => Some(Direction::Right),
        KeyCode::ArrowUp => Some(Direction::Up),
        KeyCode::ArrowDown => Some(Direction::Down),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_workspace_shortcuts() {
        let (key, modifiers) = cmd(KeyCode::KeyT);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::NewLocalTab)
        );

        let (key, modifiers) = cmd(KeyCode::KeyW);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::CloseActive)
        );

        let (key, modifiers) = cmd(KeyCode::KeyD);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::SplitHorizontal)
        );

        let (key, modifiers) = cmd_shift(KeyCode::KeyD);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::SplitVertical)
        );

        let (key, modifiers) = cmd_shift(KeyCode::KeyO);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::ToggleSshDrawer)
        );

        let (key, modifiers) = cmd(KeyCode::KeyF);
        assert_eq!(map_shortcut(key, modifiers), Some(ShortcutAction::Search));

        let (key, modifiers) = cmd_shift(KeyCode::BracketRight);
        assert_eq!(map_shortcut(key, modifiers), Some(ShortcutAction::NextTab));

        let (key, modifiers) = cmd_shift(KeyCode::BracketLeft);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::PreviousTab)
        );
    }

    #[test]
    fn maps_navigation_shortcuts() {
        let (key, modifiers) = cmd_option(KeyCode::ArrowLeft);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::Focus(Direction::Left))
        );

        let (key, modifiers) = cmd_option(KeyCode::ArrowRight);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::Focus(Direction::Right))
        );

        let (key, modifiers) = cmd_option(KeyCode::ArrowUp);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::Focus(Direction::Up))
        );

        let (key, modifiers) = cmd_option(KeyCode::ArrowDown);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::Focus(Direction::Down))
        );

        let (key, modifiers) = cmd_control(KeyCode::ArrowLeft);
        assert_eq!(
            map_shortcut(key, modifiers),
            Some(ShortcutAction::ResizeActive(Direction::Left))
        );
    }

    #[test]
    fn ignores_non_exact_modifier_sets() {
        let (key, modifiers) = (
            PhysicalKey::Code(KeyCode::KeyT),
            ModifiersState::SUPER | ModifiersState::ALT,
        );
        assert_eq!(map_shortcut(key, modifiers), None);
    }

    fn cmd(key: KeyCode) -> (PhysicalKey, ModifiersState) {
        (PhysicalKey::Code(key), ModifiersState::SUPER)
    }

    fn cmd_shift(key: KeyCode) -> (PhysicalKey, ModifiersState) {
        (
            PhysicalKey::Code(key),
            ModifiersState::SUPER | ModifiersState::SHIFT,
        )
    }

    fn cmd_option(key: KeyCode) -> (PhysicalKey, ModifiersState) {
        (
            PhysicalKey::Code(key),
            ModifiersState::SUPER | ModifiersState::ALT,
        )
    }

    fn cmd_control(key: KeyCode) -> (PhysicalKey, ModifiersState) {
        (
            PhysicalKey::Code(key),
            ModifiersState::SUPER | ModifiersState::CONTROL,
        )
    }
}
