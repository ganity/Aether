use std::ops::RangeInclusive;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Direction, Line, Point, Side};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::{self, Term};

use aether_core::Rect;

use crate::event::TerminalMatchState;
use crate::geometry::UiGeometry;
use crate::render::content::Theme;

use super::{UiScene, label_point, shift_color};

const MAX_SEARCH_LINES: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchDirection {
    Forward,
    Backward,
}

#[derive(Debug, Clone)]
pub struct SearchState {
    pub query: String,
    pub direction: SearchDirection,
    pub focused_match: Option<Match>,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            query: String::new(),
            direction: SearchDirection::Forward,
            focused_match: None,
        }
    }
}

pub fn build(
    geometry: &UiGeometry,
    theme: &Theme,
    cell_width: f32,
    cell_height: f32,
    state: &SearchState,
    preedit: Option<&str>,
) -> UiScene {
    let mut scene = UiScene::default();
    let width = (geometry.terminal_area.width - 32.0).clamp(0.0, 420.0);
    if width <= 0.0 {
        return scene;
    }

    let rect = Rect::new(
        geometry.terminal_area.x + 16.0,
        geometry.terminal_area.y + 16.0,
        width,
        54.0,
    );
    let header = Rect::new(rect.x, rect.y, rect.width, 20.0);
    let input = Rect::new(rect.x + 8.0, rect.y + 24.0, rect.width - 16.0, 22.0);
    let bg = shift_color(theme.background, 18);
    let input_bg = shift_color(theme.background, 28);

    scene.push_block(rect, bg, 0.98);
    scene.push_block(input, input_bg, 1.0);
    scene.push_label(
        label_point(header, cell_width, cell_height, 8.0, 2.0),
        match state.direction {
            SearchDirection::Forward => "Search forward",
            SearchDirection::Backward => "Search backward",
        },
        theme.foreground,
        bg,
    );

    let mut text = state.query.clone();
    if let Some(preedit) = preedit {
        text.push_str(preedit);
    }
    if text.is_empty() {
        text.push_str("Type to search");
    }

    scene.push_label(
        label_point(input, cell_width, cell_height, 8.0, 4.0),
        text,
        theme.foreground,
        input_bg,
    );

    scene
}

pub fn visible_match_state<T>(term: &Term<T>, query: &str) -> TerminalMatchState {
    if query.is_empty() {
        return TerminalMatchState::default();
    }

    let escaped = regex::escape(query);
    let mut regex = match RegexSearch::new(&escaped) {
        Ok(regex) => regex,
        Err(_) => return TerminalMatchState::default(),
    };

    let ranges = visible_regex_match_iter(term, &mut regex)
        .filter_map(|regex_match| viewport_match(&regex_match, term.grid().display_offset()))
        .collect();

    TerminalMatchState::new(ranges)
}

pub fn refresh_focused_match<T: EventListener>(
    term: &mut Term<T>,
    state: &mut SearchState,
) -> Result<(), String> {
    if state.query.is_empty() {
        state.focused_match = None;
        return Ok(());
    }

    let direction = state.direction;
    search_next(term, state, direction)
}

pub fn search_next<T: EventListener>(
    term: &mut Term<T>,
    state: &mut SearchState,
    direction: SearchDirection,
) -> Result<(), String> {
    if state.query.is_empty() {
        state.focused_match = None;
        state.direction = direction;
        return Ok(());
    }

    let escaped = regex::escape(&state.query);
    let mut regex = RegexSearch::new(&escaped).map_err(|error| error.to_string())?;
    let origin = search_origin(term, state.focused_match.as_ref(), direction);
    let alacritty_direction = match direction {
        SearchDirection::Forward => Direction::Right,
        SearchDirection::Backward => Direction::Left,
    };

    state.direction = direction;
    state.focused_match =
        term.search_next(&mut regex, origin, alacritty_direction, Side::Left, None);

    if let Some(regex_match) = state.focused_match.as_ref() {
        term.scroll_to_point(*regex_match.start());
    }

    Ok(())
}

fn search_origin<T>(
    term: &Term<T>,
    focused_match: Option<&Match>,
    direction: SearchDirection,
) -> Point {
    match (focused_match, direction) {
        (Some(regex_match), SearchDirection::Forward) => {
            regex_match.end().add(term, Boundary::None, 1)
        }
        (Some(regex_match), SearchDirection::Backward) => {
            regex_match.start().sub(term, Boundary::None, 1)
        }
        (None, SearchDirection::Forward) => term.grid().cursor.point,
        (None, SearchDirection::Backward) => term.grid().cursor.point.sub(term, Boundary::None, 1),
    }
}

fn visible_regex_match_iter<'a, T>(
    term: &'a Term<T>,
    regex: &'a mut RegexSearch,
) -> impl Iterator<Item = Match> + 'a {
    let viewport_start = Line(-(term.grid().display_offset() as i32));
    let viewport_end = viewport_start + term.bottommost_line();
    let mut start = term.line_search_left(Point::new(viewport_start, Column(0)));
    let mut end = term.line_search_right(Point::new(viewport_end, Column(0)));
    start.line = start.line.max(viewport_start - MAX_SEARCH_LINES);
    end.line = end.line.min(viewport_end + MAX_SEARCH_LINES);

    RegexIter::new(start, end, Direction::Right, term, regex)
        .skip_while(move |regex_match| regex_match.end().line < viewport_start)
        .take_while(move |regex_match| regex_match.start().line <= viewport_end)
}

fn viewport_match(
    regex_match: &Match,
    display_offset: usize,
) -> Option<RangeInclusive<Point<usize>>> {
    let start = term::point_to_viewport(display_offset, *regex_match.start())?;
    let end = term::point_to_viewport(display_offset, *regex_match.end())?;
    Some(start..=end)
}
