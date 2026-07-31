mod app;
mod benchmark;
mod event;
mod geometry;
mod gl;
mod input;
mod persistence_worker;
mod platform;
mod render;
mod ui;

use std::error::Error;
use std::path::PathBuf;

use crate::benchmark::{BenchmarkRuntime, build_workspace, parse_benchmark_args};
use aether_core::terminal::default_local_spec;
use aether_core::{
    AppConfig, AppPaths, ConnectionsFile, Workspace, WorkspaceStore, discover_hosts,
    load_connections, load_or_create_config,
};
use crossbeam_channel::unbounded;
use directories::BaseDirs;
use tracing_subscriber::EnvFilter;
use winit::event_loop::EventLoop;

use crate::app::AetherApp;
use crate::event::AppEvent;
use crate::persistence_worker::PersistenceWorker;

fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .try_init()
        .ok();

    let paths = AppPaths::discover()?;
    let benchmark = parse_benchmark_args(std::env::args_os())
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    let mut startup_errors = Vec::new();
    let config = load_config_or_default(&paths, &mut startup_errors);
    let connections = load_connections_or_default(&paths, &mut startup_errors);
    let discovered_hosts = discover_hosts_or_default(&mut startup_errors);
    let workspace = match benchmark.as_ref() {
        Some(config) => build_workspace(config.scenario, &config.fixture),
        None => load_workspace_or_default(&paths, &mut startup_errors),
    };
    let benchmark_runtime = benchmark
        .as_ref()
        .map(|config| BenchmarkRuntime::new(config.scenario, config.ready_file.clone()));

    let event_loop = EventLoop::<AppEvent>::with_user_event().build()?;
    let event_proxy = event_loop.create_proxy();
    let (core_tx, core_rx) = unbounded();
    let persistence_worker = PersistenceWorker::spawn(paths.clone(), event_proxy.clone())?;

    std::thread::Builder::new()
        .name("aether-core-events".into())
        .spawn(move || {
            while let Ok(event) = core_rx.recv() {
                if event_proxy.send_event(AppEvent::Core(event)).is_err() {
                    break;
                }
            }
        })?;

    let mut app = AetherApp::new(
        core_tx,
        config,
        workspace,
        paths,
        persistence_worker,
        connections,
        discovered_hosts,
        benchmark_runtime,
        startup_errors,
    );
    event_loop.run_app(&mut app)?;
    Ok(())
}

fn load_config_or_default(paths: &AppPaths, startup_errors: &mut Vec<String>) -> AppConfig {
    match load_or_create_config(&paths.config) {
        Ok(config) => config,
        Err(error) => {
            startup_errors.push(error.to_string());
            AppConfig::default()
        }
    }
}

fn load_connections_or_default(
    paths: &AppPaths,
    startup_errors: &mut Vec<String>,
) -> ConnectionsFile {
    match load_connections(&paths.connections) {
        Ok(connections) => connections,
        Err(error) => {
            startup_errors.push(error.to_string());
            ConnectionsFile::default()
        }
    }
}

fn discover_hosts_or_default(startup_errors: &mut Vec<String>) -> Vec<String> {
    let path = ssh_config_path();
    match discover_hosts(&path) {
        Ok(hosts) => hosts,
        Err(error) => {
            startup_errors.push(error.to_string());
            Vec::new()
        }
    }
}

fn load_workspace_or_default(paths: &AppPaths, startup_errors: &mut Vec<String>) -> Workspace {
    let default_local = default_local_spec();
    let store = WorkspaceStore::new(paths.workspace.clone());

    match store.load() {
        Ok(Some(snapshot)) => match Workspace::restore(snapshot, default_local.clone()) {
            Ok((workspace, _)) => workspace,
            Err(error) => {
                startup_errors.push(error.to_string());
                Workspace::with_local_shell(default_local)
            }
        },
        Ok(None) => Workspace::with_local_shell(default_local),
        Err(error) => {
            startup_errors.push(error.to_string());
            Workspace::with_local_shell(default_local)
        }
    }
}

fn ssh_config_path() -> PathBuf {
    BaseDirs::new()
        .map(|dirs| dirs.home_dir().join(".ssh").join("config"))
        .unwrap_or_else(|| PathBuf::from(".ssh/config"))
}
