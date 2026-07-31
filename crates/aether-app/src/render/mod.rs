use crossfont::Size;

use aether_core::TerminalConfig;

pub mod alacritty;
pub mod content;
pub mod viewport;

#[allow(unused_imports)]
pub use alacritty::{GlyphCache, LoaderApi, Renderer as SharedRenderer};
#[allow(unused_imports)]
pub use content::{RenderableCell, RenderableCellExtra, RenderableContent, RenderableCursor, Rgb};
#[allow(unused_imports)]
pub use viewport::{PaneViewport, SizeInfo, TerminalSize};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererPreference {
    Glsl3,
    Gles2,
    Gles2Pure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FontDelta<T: Default> {
    pub x: T,
    pub y: T,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontDescription {
    pub family: String,
    pub style: Option<String>,
}

impl Default for FontDescription {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            family: "Menlo".into(),
            #[cfg(all(unix, not(target_os = "macos")))]
            family: "monospace".into(),
            #[cfg(windows)]
            family: "Consolas".into(),
            style: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecondaryFontDescription {
    family: Option<String>,
    style: Option<String>,
}

impl SecondaryFontDescription {
    pub fn desc(&self, fallback: &FontDescription) -> FontDescription {
        FontDescription {
            family: self
                .family
                .clone()
                .unwrap_or_else(|| fallback.family.clone()),
            style: self.style.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontConfig {
    pub offset: FontDelta<i8>,
    pub glyph_offset: FontDelta<i8>,
    normal: FontDescription,
    bold: SecondaryFontDescription,
    italic: SecondaryFontDescription,
    bold_italic: SecondaryFontDescription,
    size: Size,
    pub builtin_box_drawing: bool,
}

impl FontConfig {
    pub fn from_terminal_config(config: &TerminalConfig) -> Self {
        Self::from_terminal_config_at_scale(config, 1.0)
    }

    pub fn from_terminal_config_at_scale(config: &TerminalConfig, scale_factor: f32) -> Self {
        let normal = FontDescription {
            family: config.font_family.clone(),
            style: None,
        };
        let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };

        Self {
            offset: FontDelta::default(),
            glyph_offset: FontDelta::default(),
            bold_italic: SecondaryFontDescription::default(),
            italic: SecondaryFontDescription::default(),
            bold: SecondaryFontDescription::default(),
            normal,
            size: Size::new(f32::from(config.font_size)).scale(scale_factor),
            builtin_box_drawing: true,
        }
    }

    pub fn from_ui_config_at_scale(config: &TerminalConfig, scale_factor: f32) -> Self {
        let scale_factor = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let mut font = Self::from_terminal_config_at_scale(config, scale_factor);
        font.size = Size::new(14.0).scale(scale_factor);
        font
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn normal(&self) -> &FontDescription {
        &self.normal
    }

    pub fn bold(&self) -> FontDescription {
        self.bold.desc(&self.normal)
    }

    pub fn italic(&self) -> FontDescription {
        self.italic.desc(&self.normal)
    }

    pub fn bold_italic(&self) -> FontDescription {
        self.bold_italic.desc(&self.normal)
    }
}

impl Default for FontConfig {
    fn default() -> Self {
        Self::from_terminal_config(&TerminalConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_font_size_scales_for_retina() {
        let config = TerminalConfig {
            font_size: 16,
            ..TerminalConfig::default()
        };

        let font = FontConfig::from_terminal_config_at_scale(&config, 2.0);

        assert_eq!(font.size().as_pt(), 32.0);
    }

    #[test]
    fn ui_font_size_is_independent_from_terminal_font_size() {
        let config = TerminalConfig {
            font_size: 24,
            ..TerminalConfig::default()
        };

        let terminal_font = FontConfig::from_terminal_config_at_scale(&config, 2.0);
        let ui_font = FontConfig::from_ui_config_at_scale(&config, 2.0);

        assert_eq!(terminal_font.size().as_pt(), 48.0);
        assert_eq!(ui_font.size().as_pt(), 28.0);
    }
}
