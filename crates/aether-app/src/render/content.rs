use std::fmt;
use std::mem;
use std::num::NonZeroU32;
use std::ops::{Add, Deref, Index, IndexMut, Mul};

use alacritty_terminal::grid::Indexed;
use alacritty_terminal::index::Point;
use alacritty_terminal::term::cell::{Cell, Flags, Hyperlink};
use alacritty_terminal::term::{self, RenderableContent as TerminalContent, Term};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb as VteRgb};

use aether_core::ThemeConfig;

use crate::event::TerminalMatchState;

pub const DIM_FACTOR: f32 = 0.66;

pub struct RenderableContent<'a, T> {
    terminal_content: TerminalContent<'a>,
    cursor: RenderableCursor,
    cursor_shape: CursorShape,
    cursor_point: Point<usize>,
    theme: &'a Theme,
    matches: TerminalMatchState,
    _marker: std::marker::PhantomData<T>,
}

impl<'a, T: alacritty_terminal::event::EventListener> RenderableContent<'a, T> {
    pub fn new(theme: &'a Theme, term: &'a Term<T>, matches: TerminalMatchState) -> Self {
        let terminal_content = term.renderable_content();
        let cursor_shape = terminal_content.cursor.shape;
        let cursor_point = term::point_to_viewport(
            terminal_content.display_offset,
            terminal_content.cursor.point,
        )
        .unwrap_or_default();

        Self {
            terminal_content,
            cursor: RenderableCursor::new_hidden(),
            cursor_shape,
            cursor_point,
            theme,
            matches,
            _marker: std::marker::PhantomData,
        }
    }

    pub fn cursor(mut self) -> RenderableCursor {
        debug_assert!(self.next().is_none());
        self.cursor
    }

    fn color(&self, color: usize) -> Rgb {
        self.terminal_content.colors[color]
            .map(Rgb)
            .unwrap_or(self.theme.palette[color])
    }

    fn renderable_cursor(&mut self, cell: &RenderableCell) -> RenderableCursor {
        let cursor_color = self.theme.cursor;
        let mut text_color = self.theme.foreground;
        let mut cursor_color = cursor_color;

        if cell.fg.contrast(cell.bg) < 1.5 {
            cursor_color = self.theme.foreground;
            text_color = self.theme.background;
        }

        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            NonZeroU32::new(2).unwrap()
        } else {
            NonZeroU32::new(1).unwrap()
        };

        RenderableCursor {
            width,
            shape: self.cursor_shape,
            point: self.cursor_point,
            cursor_color,
            text_color,
        }
    }
}

impl<T: alacritty_terminal::event::EventListener> Iterator for RenderableContent<'_, T> {
    type Item = RenderableCell;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let cell = self.terminal_content.display_iter.next()?;
            let mut cell = RenderableCell::new(self, cell);

            if self.cursor_point == cell.point {
                self.cursor = self.renderable_cursor(&cell);
                if self.cursor.shape == CursorShape::Block {
                    cell.fg = self.cursor.text_color;
                    cell.bg = self.cursor.cursor_color;
                    cell.bg_alpha = 1.0;
                }
                return Some(cell);
            }

            if !cell.is_empty() && !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                return Some(cell);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderableCell {
    pub character: char,
    pub point: Point<usize>,
    pub fg: Rgb,
    pub bg: Rgb,
    pub bg_alpha: f32,
    pub underline: Rgb,
    pub flags: Flags,
    pub extra: Option<Box<RenderableCellExtra>>,
}

#[derive(Clone, Debug)]
pub struct RenderableCellExtra {
    pub zerowidth: Option<Vec<char>>,
    #[allow(dead_code)]
    pub hyperlink: Option<Hyperlink>,
}

impl RenderableCell {
    fn new<T: alacritty_terminal::event::EventListener>(
        content: &mut RenderableContent<'_, T>,
        cell: Indexed<&Cell>,
    ) -> Self {
        let mut fg = Self::compute_fg_rgb(content, cell.fg, cell.flags);
        let mut bg = Self::compute_bg_rgb(content, cell.bg);

        let mut bg_alpha = if cell.flags.contains(Flags::INVERSE) {
            mem::swap(&mut fg, &mut bg);
            1.0
        } else if cell.bg == Color::Named(NamedColor::Background) {
            0.0
        } else {
            content.theme.opacity
        };

        if content
            .terminal_content
            .selection
            .as_ref()
            .is_some_and(|selection| {
                selection.contains_cell(&cell, cell.point, content.cursor_shape)
            })
        {
            mem::swap(&mut fg, &mut bg);
            bg_alpha = 1.0;
        }

        let point = term::point_to_viewport(content.terminal_content.display_offset, cell.point)
            .unwrap_or_default();
        if content.matches.contains(&point) {
            mem::swap(&mut fg, &mut bg);
            bg_alpha = 1.0;
        }
        let underline = cell.underline_color().map_or(fg, |underline| {
            Self::compute_fg_rgb(content, underline, cell.flags)
        });

        let zerowidth = cell.zerowidth();
        let hyperlink = cell.hyperlink();
        let extra = (zerowidth.is_some() || hyperlink.is_some()).then(|| {
            Box::new(RenderableCellExtra {
                zerowidth: zerowidth.map(|chars| chars.to_vec()),
                hyperlink,
            })
        });

        Self {
            character: cell.c,
            point,
            fg,
            bg,
            bg_alpha,
            underline,
            flags: cell.flags,
            extra,
        }
    }

    fn is_empty(&self) -> bool {
        self.bg_alpha == 0.0
            && self.character == ' '
            && self.extra.is_none()
            && !self
                .flags
                .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
    }

    fn compute_fg_rgb<T: alacritty_terminal::event::EventListener>(
        content: &RenderableContent<'_, T>,
        fg: Color,
        flags: Flags,
    ) -> Rgb {
        match fg {
            Color::Spec(rgb) => match flags & Flags::DIM {
                Flags::DIM => Rgb::from(rgb) * DIM_FACTOR,
                _ => rgb.into(),
            },
            Color::Named(ansi) => match flags & Flags::DIM_BOLD {
                Flags::BOLD if (ansi as usize) < 8 => content.color(ansi.to_bright() as usize),
                Flags::DIM if (ansi as usize) < 8 => content.color(ansi.to_dim() as usize),
                Flags::DIM_BOLD => content.color(ansi.to_dim() as usize),
                _ => content.color(ansi as usize),
            },
            Color::Indexed(idx) => content.color(idx as usize),
        }
    }

    fn compute_bg_rgb<T: alacritty_terminal::event::EventListener>(
        content: &RenderableContent<'_, T>,
        bg: Color,
    ) -> Rgb {
        match bg {
            Color::Spec(rgb) => rgb.into(),
            Color::Named(ansi) => content.color(ansi as usize),
            Color::Indexed(idx) => content.color(idx as usize),
        }
    }
}

#[derive(Debug, Eq, PartialEq, Copy, Clone)]
pub struct RenderableCursor {
    shape: CursorShape,
    cursor_color: Rgb,
    text_color: Rgb,
    width: NonZeroU32,
    point: Point<usize>,
}

impl RenderableCursor {
    fn new_hidden() -> Self {
        Self {
            shape: CursorShape::Hidden,
            cursor_color: Rgb::default(),
            text_color: Rgb::default(),
            width: NonZeroU32::new(1).unwrap(),
            point: Point::default(),
        }
    }

    pub fn color(&self) -> Rgb {
        self.cursor_color
    }

    pub fn shape(&self) -> CursorShape {
        self.shape
    }

    pub fn width(&self) -> NonZeroU32 {
        self.width
    }

    pub fn point(&self) -> Point<usize> {
        self.point
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub palette: Palette,
    pub opacity: f32,
}

impl Theme {
    pub fn from_config(config: &ThemeConfig) -> Self {
        let mut palette = [Rgb::default(); alacritty_terminal::term::color::COUNT];
        palette[NamedColor::Foreground as usize] =
            Rgb::from_hex(&config.foreground).unwrap_or_default();
        palette[NamedColor::Background as usize] =
            Rgb::from_hex(&config.background).unwrap_or_default();
        palette[NamedColor::Cursor as usize] = Rgb::from_hex(&config.cursor).unwrap_or_default();

        for (index, color) in config.ansi.iter().enumerate() {
            palette[index] = Rgb::from_hex(color).unwrap_or_default();
        }

        Self {
            foreground: palette[NamedColor::Foreground as usize],
            background: palette[NamedColor::Background as usize],
            cursor: palette[NamedColor::Cursor as usize],
            palette,
            opacity: f32::from(config.opacity_percent) / 100.0,
        }
    }
}

pub type Palette = [Rgb; alacritty_terminal::term::color::COUNT];

#[derive(Copy, Clone, Default, Eq, PartialEq)]
pub struct Rgb(pub VteRgb);

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self(VteRgb { r, g, b })
    }

    pub fn from_hex(value: &str) -> Result<Self, ParseRgbError> {
        let bytes = value.as_bytes();
        if bytes.len() != 7 || bytes[0] != b'#' {
            return Err(ParseRgbError);
        }

        let parse = |slice: &[u8]| -> Result<u8, ParseRgbError> {
            let text = std::str::from_utf8(slice).map_err(|_| ParseRgbError)?;
            u8::from_str_radix(text, 16).map_err(|_| ParseRgbError)
        };

        Ok(Self::new(
            parse(&bytes[1..3])?,
            parse(&bytes[3..5])?,
            parse(&bytes[5..7])?,
        ))
    }

    pub fn contrast(self, other: Self) -> f64 {
        fn luminance(color: Rgb) -> f64 {
            fn channel(value: u8) -> f64 {
                let value = f64::from(value) / 255.0;
                if value <= 0.03928 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            }

            0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
        }

        let lhs = luminance(self) + 0.05;
        let rhs = luminance(other) + 0.05;
        if lhs > rhs { lhs / rhs } else { rhs / lhs }
    }

    pub fn as_tuple(self) -> (u8, u8, u8) {
        (self.r, self.g, self.b)
    }
}

impl fmt::Debug for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Rgb")
            .field(&format_args!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b))
            .finish()
    }
}

impl From<VteRgb> for Rgb {
    fn from(value: VteRgb) -> Self {
        Self(value)
    }
}

impl Deref for Rgb {
    type Target = VteRgb;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Mul<f32> for Rgb {
    type Output = Rgb;

    fn mul(self, rhs: f32) -> Self::Output {
        Rgb(self.0 * rhs)
    }
}

impl Add<Rgb> for Rgb {
    type Output = Rgb;

    fn add(self, rhs: Rgb) -> Self::Output {
        Rgb(self.0 + rhs.0)
    }
}

impl Index<usize> for Theme {
    type Output = Rgb;

    fn index(&self, index: usize) -> &Self::Output {
        &self.palette[index]
    }
}

impl IndexMut<usize> for Theme {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.palette[index]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseRgbError;
