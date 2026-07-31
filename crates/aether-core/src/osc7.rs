use std::path::PathBuf;

use url::Url;

pub const OSC7_PAYLOAD_LIMIT: usize = 8 * 1024;

#[derive(Debug, Default)]
enum OscState {
    #[default]
    Ground,
    Escape,
    Osc,
    OscEscape,
    Discard,
}

#[derive(Debug, Default)]
pub struct Osc7Tracker {
    state: OscState,
    payload: Vec<u8>,
}

impl Osc7Tracker {
    pub fn advance(&mut self, bytes: &[u8]) -> Vec<PathBuf> {
        let mut paths = Vec::new();

        for &byte in bytes {
            match self.state {
                OscState::Ground => {
                    if byte == 0x1b {
                        self.state = OscState::Escape;
                    }
                }
                OscState::Escape => {
                    if byte == b']' {
                        self.payload.clear();
                        self.state = OscState::Osc;
                    } else if byte == 0x1b {
                        self.state = OscState::Escape;
                    } else {
                        self.state = OscState::Ground;
                    }
                }
                OscState::Osc => match byte {
                    0x07 => {
                        if let Some(path) = self.finish_payload() {
                            paths.push(path);
                        }
                        self.state = OscState::Ground;
                    }
                    0x1b => {
                        self.state = OscState::OscEscape;
                    }
                    _ => self.push_payload(byte),
                },
                OscState::OscEscape => match byte {
                    b'\\' => {
                        if let Some(path) = self.finish_payload() {
                            paths.push(path);
                        }
                        self.state = OscState::Ground;
                    }
                    _ if self.payload.is_empty() => match byte {
                        0x07 => self.state = OscState::Ground,
                        0x1b => self.state = OscState::OscEscape,
                        _ => self.state = OscState::Discard,
                    },
                    _ => {
                        if self.payload.len().saturating_add(2) > OSC7_PAYLOAD_LIMIT {
                            self.payload.clear();
                            self.state = OscState::Discard;
                        } else {
                            self.payload.push(0x1b);
                            self.payload.push(byte);
                            self.state = OscState::Osc;
                        }
                    }
                },
                OscState::Discard => match byte {
                    0x07 => self.state = OscState::Ground,
                    0x1b => self.state = OscState::OscEscape,
                    _ => {}
                },
            }
        }

        paths
    }

    fn push_payload(&mut self, byte: u8) {
        if self.payload.len() >= OSC7_PAYLOAD_LIMIT {
            self.payload.clear();
            self.state = OscState::Discard;
        } else {
            self.payload.push(byte);
        }
    }

    fn finish_payload(&mut self) -> Option<PathBuf> {
        let path = parse_payload(&self.payload);
        self.payload.clear();
        path
    }
}

fn parse_payload(payload: &[u8]) -> Option<PathBuf> {
    let payload = std::str::from_utf8(payload).ok()?;
    let url_text = payload.strip_prefix("7;")?;
    if url_text.chars().any(|character| character.is_control()) {
        return None;
    }

    let mut url = Url::parse(url_text).ok()?;
    if url.scheme() != "file"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.path().starts_with('/')
    {
        return None;
    }

    url.set_host(None).ok()?;
    let path = url.to_file_path().ok()?;
    if !path.is_absolute()
        || path
            .to_string_lossy()
            .chars()
            .any(|character| character.is_control())
    {
        return None;
    }

    Some(path)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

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
}
