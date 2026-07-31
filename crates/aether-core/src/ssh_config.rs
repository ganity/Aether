use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::AetherError;

pub fn parse_literal_hosts(input: &[u8]) -> Vec<String> {
    let mut hosts = Vec::new();
    let mut seen = HashSet::new();

    for line in String::from_utf8_lossy(input).lines() {
        let Some((directive, values)) = parse_directive(line) else {
            continue;
        };
        if !directive.eq_ignore_ascii_case("host") {
            continue;
        }

        for candidate in values {
            if is_literal_host(candidate) && seen.insert(candidate.to_owned()) {
                hosts.push(candidate.to_owned());
            }
        }
    }

    hosts
}

pub fn discover_hosts(root_config: &Path) -> Result<Vec<String>, AetherError> {
    if !root_config.exists() {
        return Ok(Vec::new());
    }

    let mut hosts = Vec::new();
    let mut seen = HashSet::new();
    discover_hosts_file(root_config, true, &mut hosts, &mut seen)?;
    Ok(hosts)
}

fn discover_hosts_file(
    path: &Path,
    allow_include: bool,
    hosts: &mut Vec<String>,
    seen: &mut HashSet<String>,
) -> Result<(), AetherError> {
    let contents = fs::read_to_string(path)
        .map_err(|error| AetherError::Ssh(format!("failed to read {}: {error}", path.display())))?;

    for line in contents.lines() {
        let Some((directive, values)) = parse_directive(line) else {
            continue;
        };

        if directive.eq_ignore_ascii_case("host") {
            for candidate in values {
                if is_literal_host(candidate) && seen.insert(candidate.to_owned()) {
                    hosts.push(candidate.to_owned());
                }
            }
        } else if allow_include && directive.eq_ignore_ascii_case("include") {
            for include in values {
                for include_path in resolve_include_paths(path, include)? {
                    if include_path.exists() {
                        discover_hosts_file(&include_path, false, hosts, seen)?;
                    }
                }
            }
        }
    }

    Ok(())
}

fn parse_directive(line: &str) -> Option<(&str, Vec<&str>)> {
    let trimmed = line.split('#').next()?.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut parts = trimmed.split_whitespace();
    let directive = parts.next()?;
    let values: Vec<_> = parts.collect();
    if values.is_empty() {
        None
    } else {
        Some((directive, values))
    }
}

fn resolve_include_paths(current_file: &Path, include: &str) -> Result<Vec<PathBuf>, AetherError> {
    let include = include.trim_matches(|ch| ch == '"' || ch == '\'');
    let include = if let Some(stripped) = include.strip_prefix("~/") {
        home::home_dir()
            .ok_or_else(|| AetherError::Ssh("failed to resolve home directory".into()))?
            .join(stripped)
    } else {
        let candidate = PathBuf::from(include);
        if candidate.is_absolute() {
            candidate
        } else {
            current_file
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(candidate)
        }
    };

    let pattern = include.to_string_lossy().into_owned();
    if contains_glob(&pattern) {
        let mut matches = Vec::new();
        for entry in glob::glob(&pattern).map_err(|error| AetherError::Ssh(error.to_string()))? {
            let path = entry.map_err(|error| AetherError::Ssh(error.to_string()))?;
            matches.push(path);
        }
        Ok(matches)
    } else {
        Ok(vec![include])
    }
}

fn contains_glob(value: &str) -> bool {
    value.contains('*') || value.contains('?') || value.contains('[')
}

fn is_literal_host(candidate: &str) -> bool {
    !candidate.is_empty()
        && !candidate.contains('*')
        && !candidate.contains('?')
        && !candidate.contains('!')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_literal_hosts_and_skips_patterns() {
        let input =
            b"Host api-prod db-stage\n  User deploy\nHost *.internal !blocked\nHost jump-01\n";
        assert_eq!(
            parse_literal_hosts(input),
            vec!["api-prod", "db-stage", "jump-01"]
        );
    }

    #[test]
    fn discover_hosts_expands_one_include_level_and_deduplicates() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("config");
        let included = dir.path().join("hosts.d").join("team.conf");
        std::fs::create_dir_all(included.parent().unwrap()).unwrap();
        std::fs::write(
            &root,
            "Host api-prod\nInclude hosts.d/*.conf\nHost jump-01\n",
        )
        .unwrap();
        std::fs::write(
            &included,
            "host db-stage\nHost api-prod\nInclude ignored.conf\nHost *.wildcard\n",
        )
        .unwrap();

        assert_eq!(
            discover_hosts(&root).unwrap(),
            vec!["api-prod", "db-stage", "jump-01"]
        );
    }
}
