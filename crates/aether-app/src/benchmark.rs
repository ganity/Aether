use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Instant;

use aether_core::session::{LocalSpec, SessionSpec};
use aether_core::{Axis, SessionState, Workspace, WorkspaceAction, atomic_write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BenchmarkScenario {
    OneLocal,
    FourLocal,
    TwoLocalTwoSshSim,
}

impl BenchmarkScenario {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "one-local" => Some(Self::OneLocal),
            "four-local" => Some(Self::FourLocal),
            "two-local-two-ssh-sim" => Some(Self::TwoLocalTwoSshSim),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OneLocal => "one-local",
            Self::FourLocal => "four-local",
            Self::TwoLocalTwoSshSim => "two-local-two-ssh-sim",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchmarkConfig {
    pub scenario: BenchmarkScenario,
    pub fixture: PathBuf,
    pub ready_file: PathBuf,
}

#[derive(Debug, Clone)]
pub struct BenchmarkRuntime {
    scenario: BenchmarkScenario,
    ready_file: PathBuf,
    started_at: Instant,
    ready_written: bool,
}

impl BenchmarkRuntime {
    pub fn new(scenario: BenchmarkScenario, ready_file: PathBuf) -> Self {
        Self {
            scenario,
            ready_file,
            started_at: Instant::now(),
            ready_written: false,
        }
    }

    pub fn maybe_write_ready(&mut self, workspace: &Workspace) -> Result<bool, String> {
        if self.ready_written
            || !workspace.panes.values().all(|pane| {
                matches!(
                    pane.state,
                    SessionState::Exited { .. } | SessionState::Failed(_)
                )
            })
        {
            return Ok(false);
        }

        let line = format!(
            "scenario={} elapsed_ms={}",
            self.scenario.as_str(),
            self.started_at.elapsed().as_millis()
        );
        atomic_write(&self.ready_file, line.as_bytes()).map_err(|error| error.to_string())?;
        self.ready_written = true;
        Ok(true)
    }
}

pub fn parse_benchmark_args<I>(args: I) -> Result<Option<BenchmarkConfig>, String>
where
    I: IntoIterator,
    I::Item: Into<OsString>,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let mut scenario = None;
    let mut fixture = None;
    let mut ready_file = None;
    let mut index = 1;

    while index < args.len() {
        let Some(arg) = args.get(index).and_then(|value| value.to_str()) else {
            index += 1;
            continue;
        };

        match arg {
            "--benchmark-scenario" => {
                let value = next_value(&args, &mut index, arg)?;
                scenario = Some(
                    BenchmarkScenario::parse(&value)
                        .ok_or_else(|| format!("unknown benchmark scenario: {value}"))?,
                );
            }
            "--benchmark-fixture" => {
                fixture = Some(PathBuf::from(next_value(&args, &mut index, arg)?));
            }
            "--benchmark-ready-file" => {
                ready_file = Some(PathBuf::from(next_value(&args, &mut index, arg)?));
            }
            other if other.starts_with("--benchmark-") => {
                return Err(format!("unknown benchmark option: {other}"));
            }
            _ => {}
        }

        index += 1;
    }

    if scenario.is_none() && fixture.is_none() && ready_file.is_none() {
        return Ok(None);
    }

    Ok(Some(BenchmarkConfig {
        scenario: scenario.ok_or_else(|| "missing --benchmark-scenario".to_string())?,
        fixture: fixture.ok_or_else(|| "missing --benchmark-fixture".to_string())?,
        ready_file: ready_file.ok_or_else(|| "missing --benchmark-ready-file".to_string())?,
    }))
}

pub fn build_workspace(scenario: BenchmarkScenario, fixture: &Path) -> Workspace {
    let local_spec = benchmark_local_spec(fixture);
    let mut workspace = Workspace::with_local_shell(local_spec.clone());
    if let Some(active) = workspace.active_pane_mut() {
        active.spec = SessionSpec::Local(local_spec);
        active.title = "Local benchmark".into();
    }

    match scenario {
        BenchmarkScenario::OneLocal => {}
        BenchmarkScenario::FourLocal => {
            build_four_local(&mut workspace, fixture);
        }
        BenchmarkScenario::TwoLocalTwoSshSim => {
            build_four_local(&mut workspace, fixture);
            tag_ssh_simulators(&mut workspace);
        }
    }

    workspace
}

fn build_four_local(workspace: &mut Workspace, fixture: &Path) {
    let spec = SessionSpec::Local(benchmark_local_spec(fixture));
    let _ = workspace.apply(WorkspaceAction::SplitActiveWith(
        spec.clone(),
        Axis::Horizontal,
    ));
    let _ = workspace.apply(WorkspaceAction::SplitActiveWith(
        spec.clone(),
        Axis::Vertical,
    ));
    let _ = workspace.apply(WorkspaceAction::SplitActiveWith(spec, Axis::Horizontal));
}

fn tag_ssh_simulators(workspace: &mut Workspace) {
    let mut leaves = workspace
        .active_tab()
        .map(|tab| tab.root.leaves())
        .unwrap_or_default();
    leaves.sort_by_key(|pane| pane.0);
    for pane_id in leaves.into_iter().skip(2) {
        if let Some(pane) = workspace.panes.get_mut(&pane_id) {
            pane.title = "SSH simulator".into();
        }
    }
}

fn benchmark_local_spec(fixture: &Path) -> LocalSpec {
    let mut env = BTreeMap::new();
    env.insert("TERM".into(), "xterm-256color".into());

    #[cfg(unix)]
    {
        LocalSpec {
            program: PathBuf::from("/bin/cat"),
            args: vec![fixture.display().to_string()],
            cwd: None,
            env,
        }
    }

    #[cfg(windows)]
    {
        LocalSpec {
            program: PathBuf::from(r"C:\\Windows\\System32\\cmd.exe"),
            args: vec!["/C".into(), "type".into(), fixture.display().to_string()],
            cwd: None,
            env,
        }
    }
}

fn next_value(args: &[OsString], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    let value = args
        .get(*index)
        .ok_or_else(|| format!("missing value for {flag}"))?
        .to_str()
        .ok_or_else(|| format!("invalid unicode for {flag}"))?
        .to_owned();
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_benchmark_scenarios() {
        assert_eq!(
            BenchmarkScenario::parse("one-local"),
            Some(BenchmarkScenario::OneLocal)
        );
        assert_eq!(
            BenchmarkScenario::parse("four-local"),
            Some(BenchmarkScenario::FourLocal)
        );
        assert_eq!(
            BenchmarkScenario::parse("two-local-two-ssh-sim"),
            Some(BenchmarkScenario::TwoLocalTwoSshSim)
        );
    }

    #[test]
    fn rejects_unknown_benchmark_scenarios() {
        assert_eq!(BenchmarkScenario::parse("nope"), None);
    }

    #[test]
    fn parses_benchmark_args() {
        let args: Vec<String> = vec![
            "aether-app".into(),
            "--benchmark-scenario".into(),
            "one-local".into(),
            "--benchmark-fixture".into(),
            "/tmp/fixture.in".into(),
            "--benchmark-ready-file".into(),
            "/tmp/ready.txt".into(),
        ];

        let config = parse_benchmark_args(args).unwrap().unwrap();
        assert_eq!(config.scenario, BenchmarkScenario::OneLocal);
        assert_eq!(config.fixture, PathBuf::from("/tmp/fixture.in"));
        assert_eq!(config.ready_file, PathBuf::from("/tmp/ready.txt"));
    }

    #[test]
    fn build_workspace_creates_expected_number_of_panes() {
        let workspace = build_workspace(BenchmarkScenario::FourLocal, Path::new("/tmp/input.in"));
        assert_eq!(workspace.tabs.len(), 1);
        assert_eq!(workspace.active_tab().unwrap().root.leaves().len(), 4);
    }
}
