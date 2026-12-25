use iced::{Background, Border, Color, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    HighContrast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Density {
    Compact,
    Comfortable,
}

impl Density {
    pub fn row_padding_v(self) -> u16 {
        match self {
            Density::Compact => 8,
            Density::Comfortable => 11,
        }
    }

    pub fn row_spacing(self) -> f32 {
        match self {
            Density::Compact => 2.0,
            Density::Comfortable => 5.0,
        }
    }
}

/// Centralized Fluent 2 design tokens matching the calm, low-border utility direction.
#[derive(Debug, Clone, Copy)]
pub struct DesignTokens {
    pub window_bg: Color,
    pub surface: Color,
    pub surface_tile: Color,
    pub surface_hover: Color,
    pub surface_selected: Color,
    pub surface_alt: Color,
    pub border: Color,
    pub divider: Color,
    pub border_focus: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_on: Color,
    pub accent_soft: Color,
    pub danger: Color,
    pub warning: Color,
    pub success: Color,
    pub corner_window: f32,
    pub corner_card: f32,
    pub corner_pill: f32,
    pub space_xs: f32,
    pub space_sm: f32,
    pub space_md: f32,
    pub space_lg: f32,
    pub popup_width: f32,
}

impl DesignTokens {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                window_bg: Color::from_rgb8(20, 21, 24),
                surface: Color::from_rgb8(33, 35, 41),
                surface_tile: Color::from_rgb8(48, 55, 69),
                surface_hover: Color::from_rgba8(255, 255, 255, 0.05),
                surface_selected: Color::from_rgb8(50, 59, 77),
                surface_alt: Color::from_rgb8(26, 28, 33),
                border: Color::from_rgba8(255, 255, 255, 0.07),
                divider: Color::from_rgba8(255, 255, 255, 0.06),
                border_focus: Color::from_rgb8(168, 192, 255),
                text_primary: Color::from_rgb8(244, 245, 248),
                text_secondary: Color::from_rgb8(180, 185, 198),
                text_muted: Color::from_rgb8(126, 132, 146),
                accent: Color::from_rgb8(168, 192, 255),
                accent_on: Color::from_rgb8(20, 26, 40),
                accent_soft: Color::from_rgba8(168, 192, 255, 0.16),
                danger: Color::from_rgb8(244, 118, 118),
                warning: Color::from_rgb8(242, 192, 96),
                success: Color::from_rgb8(116, 212, 148),
                corner_window: 14.0,
                corner_card: 10.0,
                corner_pill: 8.0,
                space_xs: 4.0,
                space_sm: 8.0,
                space_md: 14.0,
                space_lg: 18.0,
                popup_width: 510.0,
            },
            ThemeMode::Light => Self {
                window_bg: Color::from_rgb8(242, 244, 248),
                surface: Color::from_rgb8(255, 255, 255),
                surface_tile: Color::from_rgb8(232, 237, 247),
                surface_hover: Color::from_rgba8(0, 0, 0, 0.04),
                surface_selected: Color::from_rgb8(224, 234, 255),
                surface_alt: Color::from_rgb8(255, 255, 255),
                border: Color::from_rgb8(216, 221, 230),
                divider: Color::from_rgb8(228, 231, 238),
                border_focus: Color::from_rgb8(37, 99, 235),
                text_primary: Color::from_rgb8(20, 22, 28),
                text_secondary: Color::from_rgb8(72, 79, 94),
                text_muted: Color::from_rgb8(108, 115, 130),
                accent: Color::from_rgb8(37, 99, 235),
                accent_on: Color::WHITE,
                accent_soft: Color::from_rgba8(37, 99, 235, 0.12),
                danger: Color::from_rgb8(196, 43, 43),
                warning: Color::from_rgb8(176, 114, 0),
                success: Color::from_rgb8(16, 124, 65),
                corner_window: 14.0,
                corner_card: 10.0,
                corner_pill: 8.0,
                space_xs: 4.0,
                space_sm: 8.0,
                space_md: 14.0,
                space_lg: 18.0,
                popup_width: 510.0,
            },
            ThemeMode::HighContrast => Self {
                window_bg: Color::BLACK,
                surface: Color::BLACK,
                surface_tile: Color::from_rgb8(24, 24, 24),
                surface_hover: Color::from_rgb8(24, 24, 24),
                surface_selected: Color::from_rgb8(0, 72, 96),
                surface_alt: Color::BLACK,
                border: Color::WHITE,
                divider: Color::WHITE,
                border_focus: Color::from_rgb8(255, 255, 0),
                text_primary: Color::WHITE,
                text_secondary: Color::from_rgb8(255, 255, 0),
                text_muted: Color::from_rgb8(215, 215, 215),
                accent: Color::from_rgb8(26, 235, 255),
                accent_on: Color::BLACK,
                accent_soft: Color::from_rgba8(26, 235, 255, 0.25),
                danger: Color::from_rgb8(255, 96, 96),
                warning: Color::from_rgb8(255, 255, 0),
                success: Color::from_rgb8(96, 255, 128),
                corner_window: 10.0,
                corner_card: 8.0,
                corner_pill: 6.0,
                space_xs: 4.0,
                space_sm: 8.0,
                space_md: 14.0,
                space_lg: 18.0,
                popup_width: 510.0,
            },
        }
    }

    pub fn iced_theme(mode: ThemeMode) -> Theme {
        match mode {
            ThemeMode::Light => Theme::Light,
            ThemeMode::Dark | ThemeMode::HighContrast => Theme::Dark,
        }
    }
}

pub fn card_style(bg: Color, border_color: Color, radius: f32) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

pub fn flat_style(bg: Color, radius: f32) -> iced::widget::container::Style {
    iced::widget::container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

/// Centralized syntax highlighting palette synced to Dark, Light, and High Contrast.
#[derive(Debug, Clone, Copy)]
pub struct SyntaxPalette {
    pub keyword: Color,
    pub function: Color,
    pub type_name: Color,
    pub string_lit: Color,
    pub number: Color,
    pub comment: Color,
    pub json_key: Color,
    pub bool_null: Color,
    pub operator: Color,
    pub plain: Color,
}

impl SyntaxPalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                keyword: Color::from_rgb8(210, 168, 255),   // Crisp lavender
                function: Color::from_rgb8(121, 192, 255),  // Bright sky blue
                type_name: Color::from_rgb8(121, 226, 255), // Bright cyan
                string_lit: Color::from_rgb8(126, 231, 135),// Vivid green
                number: Color::from_rgb8(255, 166, 87),     // Warm orange
                comment: Color::from_rgb8(139, 148, 168),   // Readable muted grey
                json_key: Color::from_rgb8(121, 192, 255),  // Bright sky blue
                bool_null: Color::from_rgb8(210, 168, 255), // Crisp purple
                operator: Color::from_rgb8(121, 226, 255),  // Bright cyan
                plain: Color::from_rgb8(236, 240, 248),
            },
            ThemeMode::Light => Self {
                keyword: Color::from_rgb8(132, 56, 184),
                function: Color::from_rgb8(29, 78, 216),
                type_name: Color::from_rgb8(14, 116, 144),
                string_lit: Color::from_rgb8(22, 101, 52),
                number: Color::from_rgb8(194, 65, 12),
                comment: Color::from_rgb8(110, 118, 134),
                json_key: Color::from_rgb8(29, 78, 216),
                bool_null: Color::from_rgb8(126, 34, 206),
                operator: Color::from_rgb8(14, 116, 144),
                plain: Color::from_rgb8(28, 32, 42),
            },
            ThemeMode::HighContrast => Self {
                keyword: Color::from_rgb8(255, 128, 255),
                function: Color::from_rgb8(96, 216, 255),
                type_name: Color::from_rgb8(0, 255, 255),
                string_lit: Color::from_rgb8(128, 255, 128),
                number: Color::from_rgb8(255, 200, 80),
                comment: Color::from_rgb8(180, 180, 180),
                json_key: Color::from_rgb8(96, 216, 255),
                bool_null: Color::from_rgb8(255, 128, 255),
                operator: Color::WHITE,
                plain: Color::WHITE,
            },
        }
    }

    pub fn color_for(self, kind: crate::core::syntax::TokenKind) -> Color {
        use crate::core::syntax::TokenKind;
        match kind {
            TokenKind::Keyword => self.keyword,
            TokenKind::Function => self.function,
            TokenKind::TypeName => self.type_name,
            TokenKind::StringLit => self.string_lit,
            TokenKind::Number => self.number,
            TokenKind::Comment => self.comment,
            TokenKind::JsonKey => self.json_key,
            TokenKind::BoolNull => self.bool_null,
            TokenKind::Operator => self.operator,
            TokenKind::Plain => self.plain,
        }
    }
}

/// Parses `#RGB` or `#RRGGBB` into an `iced::Color` for swatch rendering.
pub fn parse_hex_color(raw: &str) -> Option<Color> {
    let hex = raw.trim().strip_prefix('#')?;
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(Color::from_rgb8(r, g, b))
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color::from_rgb8(r, g, b))
        }
        _ => None,
    }
}
