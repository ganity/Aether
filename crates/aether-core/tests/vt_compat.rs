use std::fs;
use std::path::PathBuf;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::term::Config as TermConfig;
use alacritty_terminal::term::Term;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vt")
}

fn normalized_render(bytes: &[u8], chunk_size: usize) -> String {
    let size = TermSize::new(24, 6);
    let mut term = Term::new(TermConfig::default(), &size, VoidListener);
    let mut parser = Processor::<StdSyncHandler>::new();

    for chunk in bytes.chunks(chunk_size.max(1)) {
        parser.advance(&mut term, chunk);
    }

    let rendered = term.bounds_to_string(
        Point::new(Line(0), Column(0)),
        Point::new(
            Line(size.screen_lines().saturating_sub(1) as i32),
            Column(size.columns().saturating_sub(1)),
        ),
    );

    let mut lines = rendered
        .lines()
        .map(|line| line.trim_end().to_owned())
        .collect::<Vec<_>>();
    while matches!(lines.last(), Some(line) if line.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn normalize_text(text: &str) -> String {
    let mut lines = text
        .lines()
        .map(|line| line.trim_end().to_owned())
        .collect::<Vec<_>>();
    while matches!(lines.last(), Some(line) if line.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn fixture_cases() -> Vec<(PathBuf, PathBuf)> {
    let mut cases = Vec::new();
    for entry in fs::read_dir(fixture_dir()).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("in") {
            continue;
        }
        let out = path.with_extension("out");
        cases.push((path, out));
    }
    cases.sort_by(|left, right| left.0.cmp(&right.0));
    cases
}

#[test]
fn vt_fixtures_match_across_chunk_sizes() {
    let chunk_sizes = [1, 2, 3, 7, 64];

    for (input, output) in fixture_cases() {
        let bytes = fs::read(&input).unwrap();
        let expected = normalize_text(&fs::read_to_string(&output).unwrap());
        for chunk_size in chunk_sizes
            .into_iter()
            .chain(std::iter::once(bytes.len().max(1)))
        {
            let rendered = normalized_render(&bytes, chunk_size);
            assert_eq!(
                rendered,
                expected,
                "fixture {} failed for chunk size {}",
                input.display(),
                chunk_size
            );
        }
    }
}
