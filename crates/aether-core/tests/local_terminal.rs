use std::path::PathBuf;
use std::time::{Duration, Instant};

use aether_core::event::CoreEvent;
use aether_core::osc7::{OSC7_PAYLOAD_LIMIT, Osc7Tracker};
use aether_core::terminal::{SharedTerm, TerminalRuntime};
use aether_core::{LocalSpec, PaneId, SessionSpec, SshRuntimeConfig, TerminalConfig};
use alacritty_terminal::event::WindowSize;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Point};

#[cfg(unix)]
#[test]
fn local_terminal_reports_output_and_exit() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let spec = LocalSpec {
        program: "/bin/sh".into(),
        args: vec!["-lc".into(), "printf 'aether-ready'; exit 7".into()],
        cwd: None,
        env: Default::default(),
    };

    let runtime = TerminalRuntime::spawn(
        PaneId(1),
        SessionSpec::Local(spec),
        test_window_size(80, 24),
        TerminalConfig::default(),
        SshRuntimeConfig::default(),
        tx,
        None,
    )
    .unwrap();

    let events = collect_until_terminal_exit(&rx, Duration::from_secs(5));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, CoreEvent::Wakeup(PaneId(1))))
    );
    assert!(events.iter().any(|event| matches!(
        event,
        CoreEvent::ChildExit {
            pane: PaneId(1),
            code: Some(7)
        }
    )));
    let child_exit = events
        .iter()
        .position(|event| matches!(event, CoreEvent::ChildExit { .. }))
        .unwrap();
    let drained_exit = events
        .iter()
        .position(|event| matches!(event, CoreEvent::Exit(PaneId(1))))
        .unwrap();
    assert!(child_exit < drained_exit);
    assert!(terminal_text(&runtime.term).contains("aether-ready"));
}

#[test]
fn osc7_survives_every_chunk_split() {
    let sequence = b"\x1b]7;file://localhost/tmp/aether%20project\x07";

    for split in 0..=sequence.len() {
        let mut tracker = Osc7Tracker::default();
        let mut paths = tracker.advance(&sequence[..split]);
        paths.extend(tracker.advance(&sequence[split..]));
        assert_eq!(paths, vec![PathBuf::from("/tmp/aether project")]);
    }
}

#[test]
fn osc7_rejects_non_file_and_oversized_payloads() {
    let mut tracker = Osc7Tracker::default();
    assert!(
        tracker
            .advance(b"\x1b]7;https://example.com/tmp\x07")
            .is_empty()
    );

    let oversized = format!("\x1b]7;file:///{}\x07", "a".repeat(OSC7_PAYLOAD_LIMIT + 1));
    assert!(tracker.advance(oversized.as_bytes()).is_empty());
}

#[cfg(unix)]
#[test]
fn local_terminal_echoes_input() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let spec = LocalSpec {
        program: "/bin/cat".into(),
        args: Vec::new(),
        cwd: None,
        env: Default::default(),
    };

    let runtime = TerminalRuntime::spawn(
        PaneId(2),
        SessionSpec::Local(spec),
        test_window_size(80, 24),
        TerminalConfig::default(),
        SshRuntimeConfig::default(),
        tx,
        None,
    )
    .unwrap();

    runtime.input(b"aether-input\n".to_vec()).unwrap();
    wait_until_text_contains(&rx, &runtime.term, "aether-input", Duration::from_secs(5));
    runtime.shutdown().unwrap();
}

#[cfg(unix)]
#[test]
fn local_terminal_applies_resize_to_pty() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let spec = LocalSpec {
        program: "/bin/sh".into(),
        args: vec!["-lc".into(), "stty size; read x; stty size".into()],
        cwd: None,
        env: Default::default(),
    };

    let runtime = TerminalRuntime::spawn(
        PaneId(3),
        SessionSpec::Local(spec),
        test_window_size(80, 24),
        TerminalConfig::default(),
        SshRuntimeConfig::default(),
        tx,
        None,
    )
    .unwrap();

    wait_until_text_contains(&rx, &runtime.term, "24 80", Duration::from_secs(5));
    runtime.resize(test_window_size(100, 40)).unwrap();
    runtime.input(b"done\n".to_vec()).unwrap();
    let _ = collect_until_terminal_exit(&rx, Duration::from_secs(5));
    let text = terminal_text(&runtime.term);
    assert!(text.contains("24 80"));
    assert!(text.contains("40 100"));
}

fn test_window_size(columns: u16, lines: u16) -> WindowSize {
    WindowSize {
        num_cols: columns,
        num_lines: lines,
        cell_width: 9,
        cell_height: 18,
    }
}

fn collect_until_terminal_exit(
    rx: &crossbeam_channel::Receiver<CoreEvent>,
    timeout: Duration,
) -> Vec<CoreEvent> {
    let deadline = Instant::now() + timeout;
    let mut events = Vec::new();

    loop {
        let now = Instant::now();
        assert!(now < deadline, "timed out waiting for terminal exit");
        let event = rx.recv_timeout(deadline - now).unwrap();
        let is_exit = matches!(event, CoreEvent::Exit(_));
        events.push(event);
        if is_exit {
            return events;
        }
    }
}

fn wait_until_text_contains(
    rx: &crossbeam_channel::Receiver<CoreEvent>,
    term: &SharedTerm,
    needle: &str,
    timeout: Duration,
) {
    let deadline = Instant::now() + timeout;

    loop {
        if terminal_text(term).contains(needle) {
            return;
        }

        let now = Instant::now();
        assert!(now < deadline, "timed out waiting for terminal text");
        let _ = rx.recv_timeout(deadline - now).unwrap();
    }
}

fn terminal_text(term: &SharedTerm) -> String {
    let term = term.lock();
    let start = Point::new(term.topmost_line(), Column(0));
    let end = Point::new(
        term.bottommost_line(),
        Column(term.columns().saturating_sub(1)),
    );
    term.bounds_to_string(start, end)
}
