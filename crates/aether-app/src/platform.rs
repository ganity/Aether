use std::path::Path;
use std::process::Command;

use aether_core::AetherError;

pub fn open_directory(path: &Path) -> Result<(), AetherError> {
    let (program, args): (&str, Vec<String>) = if cfg!(target_os = "macos") {
        ("/usr/bin/open", vec![path.display().to_string()])
    } else if cfg!(target_os = "windows") {
        ("explorer.exe", vec![path.display().to_string()])
    } else {
        ("xdg-open", vec![path.display().to_string()])
    };

    Command::new(program)
        .args(args)
        .spawn()
        .map_err(|error| AetherError::Platform(format!("failed to launch {program}: {error}")))?;

    Ok(())
}
