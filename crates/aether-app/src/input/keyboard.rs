use std::borrow::Cow;

use alacritty_terminal::term::TermMode;
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, KeyLocation, ModifiersState, NamedKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

pub fn terminal_key_bytes(event: KeyEvent, modifiers: ModifiersState, mode: TermMode) -> Vec<u8> {
    terminal_key_bytes_ref(&event, modifiers, mode)
}

pub fn terminal_key_bytes_ref(
    event: &KeyEvent,
    modifiers: ModifiersState,
    mode: TermMode,
) -> Vec<u8> {
    terminal_key_bytes_portable(PortableKeyEvent::from_key_event(event), modifiers, mode)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PortableKeyEvent {
    logical_key: Key<String>,
    key_without_modifiers: Key<String>,
    text: Option<String>,
    text_with_all_modifiers: Option<String>,
    location: KeyLocation,
    state: ElementState,
    repeat: bool,
}

fn terminal_key_bytes_portable(
    event: PortableKeyEvent,
    modifiers: ModifiersState,
    mode: TermMode,
) -> Vec<u8> {
    if event.state == ElementState::Released {
        return release_bytes(&event, modifiers, mode);
    }

    let text = event.text_with_all_modifiers.as_deref().unwrap_or_default();
    let modifiers = if alt_send_esc(&event, text, modifiers) {
        modifiers
    } else {
        modifiers & !ModifiersState::ALT
    };

    if let Some(sequence) = app_cursor_sequence(&event, modifiers, mode) {
        return sequence.to_vec();
    }

    if let Some(sequence) = app_keypad_sequence(&event, modifiers, mode) {
        return sequence.to_vec();
    }

    if should_build_sequence(&event, text, mode, modifiers) {
        return build_sequence(&event, modifiers, mode);
    }

    let mut bytes = Vec::with_capacity(text.len() + usize::from(modifiers.alt_key()));
    if modifiers.alt_key() {
        bytes.push(b'\x1b');
    }
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

impl PortableKeyEvent {
    fn from_key_event(event: &KeyEvent) -> Self {
        Self {
            logical_key: owned_key(event.logical_key.as_ref()),
            key_without_modifiers: owned_key(event.key_without_modifiers().as_ref()),
            text: event.text.as_deref().map(str::to_owned),
            text_with_all_modifiers: event
                .text_with_all_modifiers()
                .map(str::to_owned)
                .or_else(|| event.text.as_deref().map(str::to_owned)),
            location: event.location,
            state: event.state,
            repeat: event.repeat,
        }
    }
}

fn owned_key(key: Key<&str>) -> Key<String> {
    match key {
        Key::Named(named) => Key::Named(named),
        Key::Character(text) => Key::Character(text.to_owned()),
        Key::Dead(dead) => Key::Dead(dead),
        Key::Unidentified(native) => Key::Unidentified(native),
    }
}

fn release_bytes(event: &PortableKeyEvent, modifiers: ModifiersState, mode: TermMode) -> Vec<u8> {
    if !mode.contains(TermMode::REPORT_EVENT_TYPES) {
        return Vec::new();
    }

    let text = event.text_with_all_modifiers.as_deref().unwrap_or_default();
    let modifiers = if alt_send_esc(event, text, modifiers) {
        modifiers
    } else {
        modifiers & !ModifiersState::ALT
    };

    match event.logical_key {
        Key::Named(NamedKey::Enter | NamedKey::Tab | NamedKey::Backspace)
            if !mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC) =>
        {
            Vec::new()
        }
        _ => build_sequence(event, modifiers, mode),
    }
}

fn app_cursor_sequence(
    event: &PortableKeyEvent,
    modifiers: ModifiersState,
    mode: TermMode,
) -> Option<&'static [u8]> {
    if event.repeat
        || event.state != ElementState::Pressed
        || !modifiers.is_empty()
        || !mode.contains(TermMode::APP_CURSOR)
        || mode.intersects(
            TermMode::REPORT_ALL_KEYS_AS_ESC
                | TermMode::DISAMBIGUATE_ESC_CODES
                | TermMode::REPORT_EVENT_TYPES,
        )
    {
        return None;
    }

    match event.logical_key {
        Key::Named(NamedKey::Home) => Some(b"\x1bOH"),
        Key::Named(NamedKey::End) => Some(b"\x1bOF"),
        Key::Named(NamedKey::ArrowUp) => Some(b"\x1bOA"),
        Key::Named(NamedKey::ArrowDown) => Some(b"\x1bOB"),
        Key::Named(NamedKey::ArrowRight) => Some(b"\x1bOC"),
        Key::Named(NamedKey::ArrowLeft) => Some(b"\x1bOD"),
        _ => None,
    }
}

fn app_keypad_sequence(
    event: &PortableKeyEvent,
    modifiers: ModifiersState,
    mode: TermMode,
) -> Option<&'static [u8]> {
    if event.repeat
        || event.state != ElementState::Pressed
        || !modifiers.is_empty()
        || event.location != KeyLocation::Numpad
        || !mode.contains(TermMode::APP_KEYPAD)
        || mode.intersects(
            TermMode::REPORT_ALL_KEYS_AS_ESC
                | TermMode::DISAMBIGUATE_ESC_CODES
                | TermMode::REPORT_EVENT_TYPES,
        )
    {
        return None;
    }

    match event.logical_key {
        Key::Named(NamedKey::Enter) => Some(b"\x1bOM"),
        _ => None,
    }
}

fn alt_send_esc(event: &PortableKeyEvent, text: &str, modifiers: ModifiersState) -> bool {
    match event.logical_key {
        Key::Named(_) => modifiers.alt_key(),
        _ => modifiers.alt_key() && text.chars().count() == 1,
    }
}

fn should_build_sequence(
    event: &PortableKeyEvent,
    text: &str,
    mode: TermMode,
    modifiers: ModifiersState,
) -> bool {
    if mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC) {
        return true;
    }

    let disambiguate = mode.contains(TermMode::DISAMBIGUATE_ESC_CODES)
        && (matches!(event.logical_key, Key::Named(NamedKey::Escape))
            || event.location == KeyLocation::Numpad
            || (!modifiers.is_empty()
                && (modifiers != ModifiersState::SHIFT
                    || matches!(
                        event.logical_key,
                        Key::Named(NamedKey::Tab | NamedKey::Enter | NamedKey::Backspace)
                    ))));

    match &event.logical_key {
        _ if disambiguate => true,
        Key::Named(named) => named.to_text().is_none(),
        _ => text.is_empty(),
    }
}

fn build_sequence(event: &PortableKeyEvent, modifiers: ModifiersState, mode: TermMode) -> Vec<u8> {
    let mut sequence_modifiers = SequenceModifiers::from(modifiers);

    let kitty_seq = mode.intersects(
        TermMode::REPORT_ALL_KEYS_AS_ESC
            | TermMode::DISAMBIGUATE_ESC_CODES
            | TermMode::REPORT_EVENT_TYPES,
    );
    let kitty_encode_all = mode.contains(TermMode::REPORT_ALL_KEYS_AS_ESC);
    let kitty_event_type = mode.contains(TermMode::REPORT_EVENT_TYPES)
        && (event.repeat || event.state == ElementState::Released);

    let context = SequenceBuilder {
        mode,
        kitty_seq,
        kitty_encode_all,
        kitty_event_type,
        modifiers: sequence_modifiers,
    };

    let associated_text = event.text_with_all_modifiers.as_deref().filter(|text| {
        mode.contains(TermMode::REPORT_ASSOCIATED_TEXT)
            && event.state != ElementState::Released
            && !text.is_empty()
            && !is_control_character(text)
    });

    let sequence_base = context
        .try_build_numpad(event)
        .or_else(|| context.try_build_named_kitty(event))
        .or_else(|| context.try_build_named_normal(event, associated_text.is_some()))
        .or_else(|| context.try_build_control_char_or_mod(event, &mut sequence_modifiers))
        .or_else(|| context.try_build_textual(event, associated_text));

    let (payload, terminator) = match sequence_base {
        Some(SequenceBase {
            payload,
            terminator,
        }) => (payload, terminator),
        None => return Vec::new(),
    };

    let mut payload = format!("\x1b[{payload}");

    if kitty_event_type || !sequence_modifiers.is_empty() || associated_text.is_some() {
        payload.push_str(&format!(";{}", sequence_modifiers.encode_esc_sequence()));
    }

    if kitty_event_type {
        payload.push(':');
        let event_type = match event.state {
            _ if event.repeat => '2',
            ElementState::Pressed => '1',
            ElementState::Released => '3',
        };
        payload.push(event_type);
    }

    if let Some(text) = associated_text {
        let mut codepoints = text.chars().map(u32::from);
        if let Some(codepoint) = codepoints.next() {
            payload.push_str(&format!(";{codepoint}"));
        }
        for codepoint in codepoints {
            payload.push_str(&format!(":{codepoint}"));
        }
    }

    payload.push(terminator.encode_esc_sequence());
    payload.into_bytes()
}

struct SequenceBuilder {
    mode: TermMode,
    kitty_seq: bool,
    kitty_encode_all: bool,
    kitty_event_type: bool,
    modifiers: SequenceModifiers,
}

impl SequenceBuilder {
    fn try_build_textual(
        &self,
        key: &PortableKeyEvent,
        associated_text: Option<&str>,
    ) -> Option<SequenceBase> {
        let character = match &key.logical_key {
            Key::Character(character) if self.kitty_seq => character.as_str(),
            _ => return None,
        };

        if character.chars().count() == 1 {
            let shift = self.modifiers.contains(SequenceModifiers::SHIFT);
            let ch = character.chars().next().unwrap();
            let unshifted_ch = if shift {
                ch.to_lowercase().next().unwrap()
            } else {
                ch
            };

            let alternate_key_code = u32::from(ch);
            let mut unicode_key_code = u32::from(unshifted_ch);

            if shift && alternate_key_code == unicode_key_code {
                if let Key::Character(unmodded) = &key.key_without_modifiers {
                    unicode_key_code = u32::from(unmodded.chars().next().unwrap_or(unshifted_ch));
                }
            }

            let payload = if self.mode.contains(TermMode::REPORT_ALTERNATE_KEYS)
                && alternate_key_code != unicode_key_code
            {
                format!("{unicode_key_code}:{alternate_key_code}")
            } else {
                unicode_key_code.to_string()
            };

            Some(SequenceBase::new(payload.into(), SequenceTerminator::Kitty))
        } else if self.kitty_encode_all && associated_text.is_some() {
            Some(SequenceBase::new("0".into(), SequenceTerminator::Kitty))
        } else {
            None
        }
    }

    fn try_build_numpad(&self, key: &PortableKeyEvent) -> Option<SequenceBase> {
        if !self.kitty_seq || key.location != KeyLocation::Numpad {
            return None;
        }

        let base = match &key.logical_key {
            Key::Character(value) => match value.as_str() {
                "0" => "57399",
                "1" => "57400",
                "2" => "57401",
                "3" => "57402",
                "4" => "57403",
                "5" => "57404",
                "6" => "57405",
                "7" => "57406",
                "8" => "57407",
                "9" => "57408",
                "." => "57409",
                "/" => "57410",
                "*" => "57411",
                "-" => "57412",
                "+" => "57413",
                "=" => "57415",
                _ => return None,
            },
            Key::Named(named) => match named {
                NamedKey::Enter => "57414",
                NamedKey::ArrowLeft => "57417",
                NamedKey::ArrowRight => "57418",
                NamedKey::ArrowUp => "57419",
                NamedKey::ArrowDown => "57420",
                NamedKey::PageUp => "57421",
                NamedKey::PageDown => "57422",
                NamedKey::Home => "57423",
                NamedKey::End => "57424",
                NamedKey::Insert => "57425",
                NamedKey::Delete => "57426",
                _ => return None,
            },
            _ => return None,
        };

        Some(SequenceBase::new(base.into(), SequenceTerminator::Kitty))
    }

    fn try_build_named_kitty(&self, key: &PortableKeyEvent) -> Option<SequenceBase> {
        let named = match key.logical_key {
            Key::Named(named) if self.kitty_seq => named,
            _ => return None,
        };

        let (base, terminator) = match named {
            NamedKey::F3 => ("13", SequenceTerminator::Normal('~')),
            NamedKey::F13 => ("57376", SequenceTerminator::Kitty),
            NamedKey::F14 => ("57377", SequenceTerminator::Kitty),
            NamedKey::F15 => ("57378", SequenceTerminator::Kitty),
            NamedKey::F16 => ("57379", SequenceTerminator::Kitty),
            NamedKey::F17 => ("57380", SequenceTerminator::Kitty),
            NamedKey::F18 => ("57381", SequenceTerminator::Kitty),
            NamedKey::F19 => ("57382", SequenceTerminator::Kitty),
            NamedKey::F20 => ("57383", SequenceTerminator::Kitty),
            NamedKey::F21 => ("57384", SequenceTerminator::Kitty),
            NamedKey::F22 => ("57385", SequenceTerminator::Kitty),
            NamedKey::F23 => ("57386", SequenceTerminator::Kitty),
            NamedKey::F24 => ("57387", SequenceTerminator::Kitty),
            NamedKey::F25 => ("57388", SequenceTerminator::Kitty),
            NamedKey::F26 => ("57389", SequenceTerminator::Kitty),
            NamedKey::F27 => ("57390", SequenceTerminator::Kitty),
            NamedKey::F28 => ("57391", SequenceTerminator::Kitty),
            NamedKey::F29 => ("57392", SequenceTerminator::Kitty),
            NamedKey::F30 => ("57393", SequenceTerminator::Kitty),
            NamedKey::F31 => ("57394", SequenceTerminator::Kitty),
            NamedKey::F32 => ("57395", SequenceTerminator::Kitty),
            NamedKey::F33 => ("57396", SequenceTerminator::Kitty),
            NamedKey::F34 => ("57397", SequenceTerminator::Kitty),
            NamedKey::F35 => ("57398", SequenceTerminator::Kitty),
            NamedKey::ScrollLock => ("57359", SequenceTerminator::Kitty),
            NamedKey::PrintScreen => ("57361", SequenceTerminator::Kitty),
            NamedKey::Pause => ("57362", SequenceTerminator::Kitty),
            NamedKey::ContextMenu => ("57363", SequenceTerminator::Kitty),
            NamedKey::MediaPlay => ("57428", SequenceTerminator::Kitty),
            NamedKey::MediaPause => ("57429", SequenceTerminator::Kitty),
            NamedKey::MediaPlayPause => ("57430", SequenceTerminator::Kitty),
            NamedKey::MediaStop => ("57432", SequenceTerminator::Kitty),
            NamedKey::MediaFastForward => ("57433", SequenceTerminator::Kitty),
            NamedKey::MediaRewind => ("57434", SequenceTerminator::Kitty),
            NamedKey::MediaTrackNext => ("57435", SequenceTerminator::Kitty),
            NamedKey::MediaTrackPrevious => ("57436", SequenceTerminator::Kitty),
            NamedKey::MediaRecord => ("57437", SequenceTerminator::Kitty),
            NamedKey::AudioVolumeDown => ("57438", SequenceTerminator::Kitty),
            NamedKey::AudioVolumeUp => ("57439", SequenceTerminator::Kitty),
            NamedKey::AudioVolumeMute => ("57440", SequenceTerminator::Kitty),
            _ => return None,
        };

        Some(SequenceBase::new(base.into(), terminator))
    }

    fn try_build_named_normal(
        &self,
        key: &PortableKeyEvent,
        has_associated_text: bool,
    ) -> Option<SequenceBase> {
        let named = match key.logical_key {
            Key::Named(named) => named,
            _ => return None,
        };

        let one_based =
            if self.modifiers.is_empty() && !self.kitty_event_type && !has_associated_text {
                ""
            } else {
                "1"
            };

        let (base, terminator) = match named {
            NamedKey::PageUp => ("5", SequenceTerminator::Normal('~')),
            NamedKey::PageDown => ("6", SequenceTerminator::Normal('~')),
            NamedKey::Insert => ("2", SequenceTerminator::Normal('~')),
            NamedKey::Delete => ("3", SequenceTerminator::Normal('~')),
            NamedKey::Home => (one_based, SequenceTerminator::Normal('H')),
            NamedKey::End => (one_based, SequenceTerminator::Normal('F')),
            NamedKey::ArrowLeft => (one_based, SequenceTerminator::Normal('D')),
            NamedKey::ArrowRight => (one_based, SequenceTerminator::Normal('C')),
            NamedKey::ArrowUp => (one_based, SequenceTerminator::Normal('A')),
            NamedKey::ArrowDown => (one_based, SequenceTerminator::Normal('B')),
            NamedKey::F1 => (one_based, SequenceTerminator::Normal('P')),
            NamedKey::F2 => (one_based, SequenceTerminator::Normal('Q')),
            NamedKey::F3 => (one_based, SequenceTerminator::Normal('R')),
            NamedKey::F4 => (one_based, SequenceTerminator::Normal('S')),
            NamedKey::F5 => ("15", SequenceTerminator::Normal('~')),
            NamedKey::F6 => ("17", SequenceTerminator::Normal('~')),
            NamedKey::F7 => ("18", SequenceTerminator::Normal('~')),
            NamedKey::F8 => ("19", SequenceTerminator::Normal('~')),
            NamedKey::F9 => ("20", SequenceTerminator::Normal('~')),
            NamedKey::F10 => ("21", SequenceTerminator::Normal('~')),
            NamedKey::F11 => ("23", SequenceTerminator::Normal('~')),
            NamedKey::F12 => ("24", SequenceTerminator::Normal('~')),
            NamedKey::F13 => ("25", SequenceTerminator::Normal('~')),
            NamedKey::F14 => ("26", SequenceTerminator::Normal('~')),
            NamedKey::F15 => ("28", SequenceTerminator::Normal('~')),
            NamedKey::F16 => ("29", SequenceTerminator::Normal('~')),
            NamedKey::F17 => ("31", SequenceTerminator::Normal('~')),
            NamedKey::F18 => ("32", SequenceTerminator::Normal('~')),
            NamedKey::F19 => ("33", SequenceTerminator::Normal('~')),
            NamedKey::F20 => ("34", SequenceTerminator::Normal('~')),
            _ => return None,
        };

        Some(SequenceBase::new(base.into(), terminator))
    }

    fn try_build_control_char_or_mod(
        &self,
        key: &PortableKeyEvent,
        modifiers: &mut SequenceModifiers,
    ) -> Option<SequenceBase> {
        if !self.kitty_encode_all && !self.kitty_seq {
            return None;
        }

        let named = match key.logical_key {
            Key::Named(named) => named,
            _ => return None,
        };

        let base = match named {
            NamedKey::Tab => "9",
            NamedKey::Enter => "13",
            NamedKey::Escape => "27",
            NamedKey::Space => "32",
            NamedKey::Backspace => "127",
            _ => "",
        };

        if !self.kitty_encode_all && base.is_empty() {
            return None;
        }

        let base = match (named, key.location) {
            (NamedKey::Shift, KeyLocation::Left) => "57441",
            (NamedKey::Control, KeyLocation::Left) => "57442",
            (NamedKey::Alt, KeyLocation::Left) => "57443",
            (NamedKey::Super, KeyLocation::Left) => "57444",
            (NamedKey::Hyper, KeyLocation::Left) => "57445",
            (NamedKey::Meta, KeyLocation::Left) => "57446",
            (NamedKey::Shift, _) => "57447",
            (NamedKey::Control, _) => "57448",
            (NamedKey::Alt, _) => "57449",
            (NamedKey::Super, _) => "57450",
            (NamedKey::Hyper, _) => "57451",
            (NamedKey::Meta, _) => "57452",
            (NamedKey::CapsLock, _) => "57358",
            (NamedKey::NumLock, _) => "57360",
            _ => base,
        };

        let pressed = key.state.is_pressed();
        match named {
            NamedKey::Shift => modifiers.set(SequenceModifiers::SHIFT, pressed),
            NamedKey::Control => modifiers.set(SequenceModifiers::CONTROL, pressed),
            NamedKey::Alt => modifiers.set(SequenceModifiers::ALT, pressed),
            NamedKey::Super => modifiers.set(SequenceModifiers::SUPER, pressed),
            _ => {}
        }

        if base.is_empty() {
            None
        } else {
            Some(SequenceBase::new(base.into(), SequenceTerminator::Kitty))
        }
    }
}

struct SequenceBase {
    payload: Cow<'static, str>,
    terminator: SequenceTerminator,
}

impl SequenceBase {
    fn new(payload: Cow<'static, str>, terminator: SequenceTerminator) -> Self {
        Self {
            payload,
            terminator,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SequenceTerminator {
    Normal(char),
    Kitty,
}

impl SequenceTerminator {
    fn encode_esc_sequence(self) -> char {
        match self {
            Self::Normal(ch) => ch,
            Self::Kitty => 'u',
        }
    }
}

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct SequenceModifiers: u8 {
        const SHIFT = 0b0000_0001;
        const ALT = 0b0000_0010;
        const CONTROL = 0b0000_0100;
        const SUPER = 0b0000_1000;
    }
}

impl SequenceModifiers {
    fn encode_esc_sequence(self) -> u8 {
        self.bits() + 1
    }
}

impl From<ModifiersState> for SequenceModifiers {
    fn from(modifiers: ModifiersState) -> Self {
        let mut sequence_modifiers = Self::empty();
        sequence_modifiers.set(Self::SHIFT, modifiers.shift_key());
        sequence_modifiers.set(Self::ALT, modifiers.alt_key());
        sequence_modifiers.set(Self::CONTROL, modifiers.control_key());
        sequence_modifiers.set(Self::SUPER, modifiers.super_key());
        sequence_modifiers
    }
}

fn is_control_character(text: &str) -> bool {
    let codepoint = text.bytes().next().unwrap();
    text.len() == 1 && (codepoint < 0x20 || (0x7f..=0x9f).contains(&codepoint))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named_event(named: NamedKey) -> PortableKeyEvent {
        PortableKeyEvent {
            logical_key: Key::Named(named),
            key_without_modifiers: Key::Named(named),
            text: named.to_text().map(str::to_owned),
            text_with_all_modifiers: named.to_text().map(str::to_owned),
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
        }
    }

    fn char_event(ch: &str) -> PortableKeyEvent {
        PortableKeyEvent {
            logical_key: Key::Character(ch.to_owned()),
            key_without_modifiers: Key::Character(ch.to_owned()),
            text: Some(ch.to_owned()),
            text_with_all_modifiers: Some(ch.to_owned()),
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
        }
    }

    #[test]
    fn normal_arrow_keys_use_csi_sequences() {
        assert_eq!(
            terminal_key_bytes_portable(
                named_event(NamedKey::ArrowUp),
                ModifiersState::empty(),
                TermMode::empty()
            ),
            b"\x1b[A"
        );
        assert_eq!(
            terminal_key_bytes_portable(
                named_event(NamedKey::ArrowDown),
                ModifiersState::empty(),
                TermMode::empty(),
            ),
            b"\x1b[B"
        );
        assert_eq!(
            terminal_key_bytes_portable(
                named_event(NamedKey::ArrowRight),
                ModifiersState::empty(),
                TermMode::empty(),
            ),
            b"\x1b[C"
        );
        assert_eq!(
            terminal_key_bytes_portable(
                named_event(NamedKey::ArrowLeft),
                ModifiersState::empty(),
                TermMode::empty(),
            ),
            b"\x1b[D"
        );
    }

    #[test]
    fn app_cursor_mode_uses_ss3_sequences() {
        let mode = TermMode::APP_CURSOR;
        assert_eq!(
            terminal_key_bytes_portable(named_event(NamedKey::Home), ModifiersState::empty(), mode),
            b"\x1bOH"
        );
        assert_eq!(
            terminal_key_bytes_portable(named_event(NamedKey::End), ModifiersState::empty(), mode),
            b"\x1bOF"
        );
        assert_eq!(
            terminal_key_bytes_portable(
                named_event(NamedKey::ArrowUp),
                ModifiersState::empty(),
                mode
            ),
            b"\x1bOA"
        );
        assert_eq!(
            terminal_key_bytes_portable(
                named_event(NamedKey::ArrowDown),
                ModifiersState::empty(),
                mode,
            ),
            b"\x1bOB"
        );
    }

    #[test]
    fn control_combinations_preserve_control_bytes() {
        let mut event = char_event("c");
        event.text_with_all_modifiers = Some("\u{3}".to_owned());
        event.text = Some("\u{3}".to_owned());

        assert_eq!(
            terminal_key_bytes_portable(event, ModifiersState::CONTROL, TermMode::empty()),
            b"\x03"
        );
    }

    #[test]
    fn alt_prefixes_text_with_escape() {
        assert_eq!(
            terminal_key_bytes_portable(char_event("x"), ModifiersState::ALT, TermMode::empty()),
            b"\x1bx"
        );
    }

    #[test]
    fn kitty_keyboard_protocol_encodes_textual_keys() {
        assert_eq!(
            terminal_key_bytes_portable(
                char_event("a"),
                ModifiersState::empty(),
                TermMode::REPORT_ALL_KEYS_AS_ESC,
            ),
            b"\x1b[97u"
        );
    }

    #[test]
    fn kitty_reports_repeat_and_release_event_types() {
        let mode = TermMode::REPORT_ALL_KEYS_AS_ESC | TermMode::REPORT_EVENT_TYPES;

        let mut repeat = char_event("a");
        repeat.repeat = true;
        assert_eq!(
            terminal_key_bytes_portable(repeat, ModifiersState::empty(), mode),
            b"\x1b[97;1:2u"
        );

        let mut released = char_event("a");
        released.state = ElementState::Released;
        assert_eq!(
            terminal_key_bytes_portable(released, ModifiersState::empty(), mode),
            b"\x1b[97;1:3u"
        );
    }

    #[test]
    fn numpad_enter_uses_application_keypad_sequence() {
        let mut event = named_event(NamedKey::Enter);
        event.location = KeyLocation::Numpad;

        assert_eq!(
            terminal_key_bytes_portable(event, ModifiersState::empty(), TermMode::APP_KEYPAD),
            b"\x1bOM"
        );
    }
}
