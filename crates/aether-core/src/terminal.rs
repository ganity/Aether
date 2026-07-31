use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config as TermConfig, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use crossbeam_channel::Sender;

use crate::event::{CoreEvent, TerminalEventProxy};
use crate::session::{LocalSpec, SessionSpec};
use crate::terminal_io::{AetherEventLoop, EventLoopSender, Msg, local_output_observer};
use crate::{AetherError, PaneId, SshRuntimeConfig, TerminalConfig, build_ssh_command};

pub type SharedTerm = Arc<FairMutex<Term<TerminalEventProxy>>>;
pub const RECONNECT_RESET: &[u8] =
    b"\x1b[?1049l\x1b[?1l\x1b>\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[0m\r\n";

pub struct TerminalRuntime {
    pub term: SharedTerm,
    io: EventLoopSender,
}

pub type TerminalRegistry = HashMap<PaneId, TerminalRuntime>;

impl TerminalRuntime {
    pub fn spawn(
        pane: PaneId,
        spec: SessionSpec,
        size: WindowSize,
        config: TerminalConfig,
        ssh_config: SshRuntimeConfig,
        tx: Sender<CoreEvent>,
        existing_term: Option<SharedTerm>,
    ) -> Result<Self, AetherError> {
        let proxy = TerminalEventProxy::new(pane, tx.clone());
        let term = existing_term.unwrap_or_else(|| {
            Arc::new(FairMutex::new(Term::new(
                term_config(config),
                &TermSize::from(size),
                proxy.clone(),
            )))
        });
        let options = tty_options(pane, &spec, &ssh_config)?;
        let pty = tty::new(&options, size, pane.0)
            .map_err(|error| terminal_spawn_error(&spec, error.to_string()))?;
        let observer =
            matches!(spec, SessionSpec::Local(_)).then(|| local_output_observer(pane, tx));
        let event_loop = AetherEventLoop::new(
            term.clone(),
            proxy,
            pty,
            options.drain_on_exit,
            false,
            observer,
        )
        .map_err(|error| AetherError::Terminal(error.to_string()))?;
        let io = event_loop.channel();
        let _ = event_loop.spawn();

        Ok(Self { term, io })
    }

    pub fn input(&self, bytes: Vec<u8>) -> Result<(), AetherError> {
        self.io
            .send(Msg::Input(bytes.into()))
            .map_err(|error| AetherError::Terminal(error.to_string()))
    }

    pub fn resize(&self, size: WindowSize) -> Result<(), AetherError> {
        self.io
            .send(Msg::Resize(size))
            .map_err(|error| AetherError::Terminal(error.to_string()))
    }

    pub fn shutdown(&self) -> Result<(), AetherError> {
        self.io
            .send(Msg::Shutdown)
            .map_err(|error| AetherError::Terminal(error.to_string()))
    }
}

pub fn tty_options(
    pane: PaneId,
    spec: &SessionSpec,
    ssh_config: &SshRuntimeConfig,
) -> Result<tty::Options, AetherError> {
    let mut env = HashMap::new();
    let mut options = tty::Options {
        drain_on_exit: true,
        ..tty::Options::default()
    };

    match spec {
        SessionSpec::Local(local) => {
            options.shell = Some(tty::Shell::new(
                local.program.to_string_lossy().into_owned(),
                local.args.clone(),
            ));
            options.working_directory = local.cwd.clone();
            env.extend(local.env.clone());
        }
        SessionSpec::Ssh(ssh) => {
            let command = build_ssh_command(ssh, ssh_config)?;
            env.extend(command.env);
            options.shell = Some(tty::Shell::new(command.program, command.args));
        }
    }

    env.insert("TERM".into(), "xterm-256color".into());
    env.insert("COLORTERM".into(), "truecolor".into());
    env.insert("AETHER_PANE_ID".into(), pane.0.to_string());
    options.env = env;

    Ok(options)
}

pub fn default_local_spec() -> LocalSpec {
    #[cfg(target_os = "macos")]
    let program = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/zsh"));

    #[cfg(all(unix, not(target_os = "macos")))]
    let program = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/bin/sh"));

    #[cfg(unix)]
    let args = vec!["-l".into()];

    #[cfg(windows)]
    let program = std::env::var_os("COMSPEC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));

    #[cfg(windows)]
    let args = Vec::new();

    LocalSpec {
        program,
        args,
        cwd: std::env::current_dir().ok(),
        env: BTreeMap::new(),
    }
}

pub fn prepare_term_for_reconnect(term: &SharedTerm, attempt: u32) {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let banner = format!(
        "\x1b[2m[Aether] SSH reconnect attempt {} at {}\x1b[0m\r\n",
        attempt.saturating_add(1),
        timestamp
    );

    let mut term = term.lock();
    let mut parser = Processor::<StdSyncHandler>::new();
    parser.advance(&mut *term, RECONNECT_RESET);
    parser.advance(&mut *term, banner.as_bytes());
}

fn term_config(config: TerminalConfig) -> TermConfig {
    TermConfig {
        scrolling_history: config.scrollback_lines,
        ..TermConfig::default()
    }
}

fn terminal_spawn_error(spec: &SessionSpec, detail: String) -> AetherError {
    match spec {
        SessionSpec::Local(_) => AetherError::Terminal(detail),
        SessionSpec::Ssh(_) => AetherError::Ssh(detail),
    }
}

#[derive(Clone, Copy)]
struct TermSize {
    columns: usize,
    lines: usize,
}

impl From<WindowSize> for TermSize {
    fn from(value: WindowSize) -> Self {
        Self {
            columns: value.num_cols as usize,
            lines: value.num_lines as usize,
        }
    }
}

impl alacritty_terminal::grid::Dimensions for TermSize {
    fn columns(&self) -> usize {
        self.columns
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn total_lines(&self) -> usize {
        self.lines
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::test::TermSize;
    use alacritty_terminal::term::{Config as TermConfig, Term};
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;
    use crate::session::SshSpec;

    #[test]
    fn unicode_chunking_handles_split_utf8_without_replacement() {
        let expected = "中文🙂é";
        let bytes = expected.as_bytes();

        for split in 0..=bytes.len() {
            let size = TermSize::new(32, 2);
            let mut term = Term::new(TermConfig::default(), &size, VoidListener);
            let mut parser = Processor::<StdSyncHandler>::new();

            parser.advance(&mut term, &bytes[..split]);
            parser.advance(&mut term, &bytes[split..]);

            let rendered = term.bounds_to_string(
                Point::new(Line(0), Column(0)),
                Point::new(Line(0), Column(size.columns().saturating_sub(1))),
            );

            assert!(
                !rendered.contains('\u{fffd}'),
                "split {split} produced replacement text: {rendered:?}"
            );
            assert_eq!(
                rendered.trim_end_matches('\n'),
                expected,
                "split {split} corrupted rendered text"
            );
        }
    }

    #[test]
    fn tty_options_uses_ssh_command_and_env() {
        let options = tty_options(
            PaneId(7),
            &SessionSpec::Ssh(SshSpec {
                profile_id: "prod".into(),
                host: "api-prod".into(),
                user: Some("deploy".into()),
                port: Some(2222),
                jump_host: Some("jump-01".into()),
                identity_file: Some(PathBuf::from("/tmp/id key")),
                auto_reconnect: true,
                last_used_unix_ms: Some(42),
            }),
            &SshRuntimeConfig::default(),
        )
        .unwrap();

        let shell = options.shell.expect("ssh shell");
        assert_eq!(
            shell,
            tty::Shell::new(
                "ssh".into(),
                vec![
                    "-tt".into(),
                    "-S".into(),
                    "none".into(),
                    "-o".into(),
                    "ServerAliveInterval=15".into(),
                    "-o".into(),
                    "ServerAliveCountMax=3".into(),
                    "-o".into(),
                    "SendEnv=-LC_MESSAGES".into(),
                    "-J".into(),
                    "jump-01".into(),
                    "-p".into(),
                    "2222".into(),
                    "-i".into(),
                    "/tmp/id key".into(),
                    "deploy@api-prod".into(),
                ]
            )
        );
        assert_eq!(
            options.env.get("LC_MESSAGES").map(String::as_str),
            Some("C")
        );
        assert_eq!(
            options.env.get("TERM").map(String::as_str),
            Some("xterm-256color")
        );
        assert_eq!(
            options.env.get("AETHER_PANE_ID").map(String::as_str),
            Some("7")
        );
    }
}
