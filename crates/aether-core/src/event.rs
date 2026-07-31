use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::term::ClipboardType;
use alacritty_terminal::vte::ansi::Rgb;

use crate::PaneId;

pub type ClipboardFormatter = Arc<dyn Fn(&str) -> String + Send + Sync + 'static>;
pub type ColorFormatter = Arc<dyn Fn(Rgb) -> String + Send + Sync + 'static>;
pub type SizeFormatter = Arc<dyn Fn(WindowSize) -> String + Send + Sync + 'static>;

#[derive(Clone)]
pub enum CoreEvent {
    Wakeup(PaneId),
    Title {
        pane: PaneId,
        title: String,
    },
    ResetTitle(PaneId),
    Bell(PaneId),
    ClipboardStore {
        pane: PaneId,
        clipboard: ClipboardType,
        text: String,
    },
    ClipboardLoad {
        pane: PaneId,
        clipboard: ClipboardType,
        formatter: ClipboardFormatter,
    },
    ColorRequest {
        pane: PaneId,
        index: usize,
        formatter: ColorFormatter,
    },
    PtyWrite {
        pane: PaneId,
        text: String,
    },
    TextAreaSizeRequest {
        pane: PaneId,
        formatter: SizeFormatter,
    },
    CurrentDirectory {
        pane: PaneId,
        cwd: PathBuf,
    },
    CursorBlinkingChanged(PaneId),
    MouseCursorDirty(PaneId),
    ChildExit {
        pane: PaneId,
        code: Option<i32>,
    },
    Exit(PaneId),
}

impl fmt::Debug for CoreEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wakeup(pane) => f.debug_tuple("Wakeup").field(pane).finish(),
            Self::Title { pane, title } => f
                .debug_struct("Title")
                .field("pane", pane)
                .field("title", title)
                .finish(),
            Self::ResetTitle(pane) => f.debug_tuple("ResetTitle").field(pane).finish(),
            Self::Bell(pane) => f.debug_tuple("Bell").field(pane).finish(),
            Self::ClipboardStore {
                pane, clipboard, ..
            } => f
                .debug_struct("ClipboardStore")
                .field("pane", pane)
                .field("clipboard", clipboard)
                .finish_non_exhaustive(),
            Self::ClipboardLoad {
                pane, clipboard, ..
            } => f
                .debug_struct("ClipboardLoad")
                .field("pane", pane)
                .field("clipboard", clipboard)
                .finish_non_exhaustive(),
            Self::ColorRequest { pane, index, .. } => f
                .debug_struct("ColorRequest")
                .field("pane", pane)
                .field("index", index)
                .finish_non_exhaustive(),
            Self::PtyWrite { pane, .. } => f
                .debug_struct("PtyWrite")
                .field("pane", pane)
                .finish_non_exhaustive(),
            Self::TextAreaSizeRequest { pane, .. } => f
                .debug_struct("TextAreaSizeRequest")
                .field("pane", pane)
                .finish_non_exhaustive(),
            Self::CurrentDirectory { pane, cwd } => f
                .debug_struct("CurrentDirectory")
                .field("pane", pane)
                .field("cwd", cwd)
                .finish(),
            Self::CursorBlinkingChanged(pane) => {
                f.debug_tuple("CursorBlinkingChanged").field(pane).finish()
            }
            Self::MouseCursorDirty(pane) => f.debug_tuple("MouseCursorDirty").field(pane).finish(),
            Self::ChildExit { pane, code } => f
                .debug_struct("ChildExit")
                .field("pane", pane)
                .field("code", code)
                .finish(),
            Self::Exit(pane) => f.debug_tuple("Exit").field(pane).finish(),
        }
    }
}

#[derive(Clone)]
pub struct TerminalEventProxy {
    pane: PaneId,
    tx: crossbeam_channel::Sender<CoreEvent>,
}

impl TerminalEventProxy {
    pub fn new(pane: PaneId, tx: crossbeam_channel::Sender<CoreEvent>) -> Self {
        Self { pane, tx }
    }
}

impl EventListener for TerminalEventProxy {
    fn send_event(&self, event: Event) {
        let event = match event {
            Event::MouseCursorDirty => CoreEvent::MouseCursorDirty(self.pane),
            Event::Title(title) => CoreEvent::Title {
                pane: self.pane,
                title,
            },
            Event::ResetTitle => CoreEvent::ResetTitle(self.pane),
            Event::ClipboardStore(clipboard, text) => CoreEvent::ClipboardStore {
                pane: self.pane,
                clipboard,
                text,
            },
            Event::ClipboardLoad(clipboard, formatter) => CoreEvent::ClipboardLoad {
                pane: self.pane,
                clipboard,
                formatter,
            },
            Event::ColorRequest(index, formatter) => CoreEvent::ColorRequest {
                pane: self.pane,
                index,
                formatter,
            },
            Event::PtyWrite(text) => CoreEvent::PtyWrite {
                pane: self.pane,
                text,
            },
            Event::TextAreaSizeRequest(formatter) => CoreEvent::TextAreaSizeRequest {
                pane: self.pane,
                formatter,
            },
            Event::CursorBlinkingChange => CoreEvent::CursorBlinkingChanged(self.pane),
            Event::Wakeup => CoreEvent::Wakeup(self.pane),
            Event::Bell => CoreEvent::Bell(self.pane),
            Event::Exit => CoreEvent::Exit(self.pane),
            Event::ChildExit(status) => CoreEvent::ChildExit {
                pane: self.pane,
                code: status.code(),
            },
        };

        let _ = self.tx.send(event);
    }
}
