use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};

use crate::config::ReconnectConfig;
use crate::session::DisconnectReason;
use crate::terminal::SharedTerm;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconnectDecision {
    Retry(DisconnectReason),
    Stop(DisconnectReason),
    CleanExit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub initial_delay: Duration,
    pub multiplier: u32,
    pub max_delay: Duration,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial_delay: Duration::from_secs(1),
            multiplier: 2,
            max_delay: Duration::from_secs(30),
        }
    }
}

impl From<&ReconnectConfig> for ReconnectPolicy {
    fn from(config: &ReconnectConfig) -> Self {
        Self {
            initial_delay: Duration::from_millis(config.initial_delay_ms),
            multiplier: config.multiplier.max(1),
            max_delay: Duration::from_millis(config.max_delay_ms),
        }
    }
}

impl ReconnectPolicy {
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        let factor = self.multiplier.saturating_pow(attempt);
        self.initial_delay
            .saturating_mul(factor)
            .min(self.max_delay)
    }
}

pub fn classify_ssh_exit(code: Option<i32>, diagnostic_tail: &[u8]) -> ReconnectDecision {
    if code == Some(0) {
        return ReconnectDecision::CleanExit;
    }

    for (needle, reason) in [
        ("Permission denied", DisconnectReason::Authentication),
        ("Host key verification failed", DisconnectReason::HostKey),
        (
            "REMOTE HOST IDENTIFICATION HAS CHANGED",
            DisconnectReason::HostKey,
        ),
        ("Bad configuration option", DisconnectReason::Configuration),
        (
            "Could not resolve hostname",
            DisconnectReason::NameResolution,
        ),
    ] {
        if contains_ascii_substring(diagnostic_tail, needle.as_bytes()) {
            return ReconnectDecision::Stop(reason);
        }
    }

    if code == Some(255) {
        ReconnectDecision::Retry(DisconnectReason::Network)
    } else {
        ReconnectDecision::Stop(DisconnectReason::Unknown)
    }
}

pub fn terminal_tail(term: &SharedTerm, max_bytes: usize) -> Vec<u8> {
    if max_bytes == 0 {
        return Vec::new();
    }

    let term = term.lock();
    let last_column = Column(term.columns().saturating_sub(1));
    let top = term.topmost_line().0;
    let bottom = term.bottommost_line().0;
    let mut lines = Vec::new();
    let mut accumulated = 0_usize;

    for line in (top..=bottom).rev() {
        let rendered = term.bounds_to_string(
            Point::new(Line(line), Column(0)),
            Point::new(Line(line), last_column),
        );
        accumulated = accumulated.saturating_add(rendered.len());
        lines.push(rendered);
        if accumulated >= max_bytes {
            break;
        }
    }

    lines.reverse();
    let mut bytes = lines.concat().into_bytes();
    if bytes.len() > max_bytes {
        bytes = bytes.split_off(bytes.len() - max_bytes);
    }
    bytes
}

fn contains_ascii_substring(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authentication_failure_is_permanent() {
        assert_eq!(
            classify_ssh_exit(Some(255), b"Permission denied (publickey)."),
            ReconnectDecision::Stop(DisconnectReason::Authentication),
        );
    }

    #[test]
    fn every_permanent_message_maps_to_the_expected_reason() {
        let cases = [
            ("Permission denied", DisconnectReason::Authentication),
            ("Host key verification failed", DisconnectReason::HostKey),
            (
                "REMOTE HOST IDENTIFICATION HAS CHANGED",
                DisconnectReason::HostKey,
            ),
            ("Bad configuration option", DisconnectReason::Configuration),
            (
                "Could not resolve hostname",
                DisconnectReason::NameResolution,
            ),
        ];

        for (message, reason) in cases {
            assert_eq!(
                classify_ssh_exit(Some(255), message.as_bytes()),
                ReconnectDecision::Stop(reason),
            );
        }
    }

    #[test]
    fn transport_failure_retries() {
        assert_eq!(
            classify_ssh_exit(Some(255), b"client_loop: send disconnect: Broken pipe"),
            ReconnectDecision::Retry(DisconnectReason::Network),
        );
    }

    #[test]
    fn backoff_caps_without_limiting_attempts() {
        let policy = ReconnectPolicy::default();
        assert_eq!(policy.delay_for_attempt(0), Duration::from_secs(1));
        assert_eq!(policy.delay_for_attempt(5), Duration::from_secs(30));
        assert_eq!(policy.delay_for_attempt(100), Duration::from_secs(30));
    }
}
