#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

use aether_core::event::CoreEvent;
use aether_core::reconnect::{ReconnectPolicy, classify_ssh_exit, terminal_tail};
use aether_core::session::{SessionState, SshSpec};
use aether_core::terminal::{SharedTerm, TerminalRuntime, prepare_term_for_reconnect};
use aether_core::{PaneId, SessionSpec, SshRuntimeConfig, TerminalConfig};
use alacritty_terminal::event::WindowSize;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Point};
use crossbeam_channel::RecvTimeoutError;

#[test]
fn retries_interrupted_ssh_until_the_third_attempt_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let script_path = dir.path().join("ssh");
    let count_path = dir.path().join("count");
    write_fake_ssh(&script_path, &count_path);

    let original_path = std::env::var_os("PATH");
    let new_path = match &original_path {
        Some(value) => format!("{}:{}", dir.path().display(), value.to_string_lossy()),
        None => dir.path().display().to_string(),
    };
    unsafe { std::env::set_var("PATH", new_path) };

    let result = run_reconnect_scenario(&count_path);

    match original_path {
        Some(value) => unsafe { std::env::set_var("PATH", value) },
        None => unsafe { std::env::remove_var("PATH") },
    }

    result.unwrap();
}

fn run_reconnect_scenario(count_path: &Path) -> Result<(), String> {
    let (tx, rx) = crossbeam_channel::unbounded();
    let policy = ReconnectPolicy {
        initial_delay: Duration::from_millis(10),
        multiplier: 1,
        max_delay: Duration::from_millis(10),
    };
    let spec = SessionSpec::Ssh(SshSpec {
        profile_id: "fake".into(),
        host: "fake-host".into(),
        user: None,
        port: None,
        jump_host: None,
        identity_file: None,
        auto_reconnect: true,
        last_used_unix_ms: None,
    });

    let mut runtime = TerminalRuntime::spawn(
        PaneId(41),
        spec.clone(),
        test_window_size(80, 24),
        TerminalConfig::default(),
        SshRuntimeConfig::default(),
        tx.clone(),
        None,
    )
    .map_err(|error| error.to_string())?;

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut pending_code = None;
    let mut next_attempt = 0_u32;
    let mut session_state = SessionState::Running;

    loop {
        if let SessionState::ReconnectPending {
            attempt, retry_at, ..
        } = session_state.clone()
        {
            if Instant::now() >= retry_at {
                runtime = TerminalRuntime::spawn(
                    PaneId(41),
                    spec.clone(),
                    test_window_size(80, 24),
                    TerminalConfig::default(),
                    SshRuntimeConfig::default(),
                    tx.clone(),
                    Some(runtime.term.clone()),
                )
                .map_err(|error| error.to_string())?;
                next_attempt = attempt.saturating_add(1);
                session_state = SessionState::Running;
            }
        }

        if matches!(
            session_state,
            SessionState::Exited {
                code: Some(0),
                expected: false
            }
        ) {
            break;
        }

        let now = Instant::now();
        if now >= deadline {
            return Err("timed out waiting for ssh reconnect scenario".into());
        }

        let event = match rx.recv_timeout((deadline - now).min(Duration::from_millis(50))) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(error) => return Err(error.to_string()),
        };
        match event {
            CoreEvent::ChildExit {
                pane: PaneId(41),
                code,
            } => pending_code = code,
            CoreEvent::Exit(PaneId(41)) => {
                let code = pending_code.take();
                match classify_ssh_exit(code, &terminal_tail(&runtime.term, 16 * 1024)) {
                    aether_core::reconnect::ReconnectDecision::CleanExit => {
                        session_state = SessionState::Exited {
                            code,
                            expected: false,
                        };
                    }
                    aether_core::reconnect::ReconnectDecision::Retry(reason) => {
                        prepare_term_for_reconnect(&runtime.term, next_attempt);
                        session_state = SessionState::ReconnectPending {
                            attempt: next_attempt,
                            retry_at: Instant::now() + policy.delay_for_attempt(next_attempt),
                            reason,
                        };
                    }
                    aether_core::reconnect::ReconnectDecision::Stop(reason) => {
                        return Err(format!("unexpected permanent stop: {reason:?}"));
                    }
                }
            }
            _ => {}
        }
    }

    assert_eq!(recorded_invocations(count_path), 3);
    assert!(terminal_text(&runtime.term).contains("connected"));
    assert!(matches!(
        session_state,
        SessionState::Exited {
            code: Some(0),
            expected: false
        }
    ));

    Ok(())
}

fn write_fake_ssh(script_path: &Path, count_path: &Path) {
    let script = format!(
        "#!/bin/sh\ncount_file=\"{}\"\ncount=$(cat \"$count_file\" 2>/dev/null || echo 0)\ncount=$((count + 1))\nprintf '%s' \"$count\" > \"$count_file\"\nif [ \"$count\" -lt 3 ]; then\n  printf 'client_loop: send disconnect: Broken pipe\\r\\n' >&2\n  exit 255\nfi\nprintf 'connected\\r\\n'\nexit 0\n",
        count_path.display()
    );
    fs::write(script_path, script).unwrap();
    let mut perms = fs::metadata(script_path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(script_path, perms).unwrap();
}

fn recorded_invocations(path: &Path) -> u32 {
    fs::read_to_string(path)
        .unwrap_or_else(|_| "0".into())
        .trim()
        .parse()
        .unwrap()
}

fn test_window_size(columns: u16, lines: u16) -> WindowSize {
    WindowSize {
        num_cols: columns,
        num_lines: lines,
        cell_width: 9,
        cell_height: 18,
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
