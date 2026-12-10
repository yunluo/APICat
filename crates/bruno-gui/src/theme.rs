//! Theme resolution helpers.

use super::*;

/// Builds the interface theme from resolved theme colors.
pub(crate) fn build_theme(colors: &ResolvedColors, dark: bool, font_size: f32) -> Theme {
    let base = if dark { Theme::dark() } else { Theme::light() };
    let mut theme = Theme {
        background: Color::hex(colors.frame),
        foreground: Color::hex(colors.text),
        surface: Color::hex(colors.card),
        muted: Color::hex(colors.panel),
        muted_foreground: Color::hex(colors.text_muted),
        border: Color::hex(colors.border),
        border_strong: Color::hex(colors.border_strong),
        danger: Color::hex(colors.danger),
        success: Color::hex(colors.success),
        warning: Color::hex(colors.warning),
        radius: 4.0,
        radius_sm: 3.0,
        radius_lg: 6.0,
        ..base
    };
    theme = theme.with_accent(Color::hex(colors.accent));
    if let Some(selection) = colors.selection {
        theme.selection = Color::hex(selection).alpha(0.30);
    }
    theme.with_font_size(font_size)
}

pub(crate) fn cpui_appearance(mode: AppearanceMode) -> Appearance {
    match mode {
        AppearanceMode::System => Appearance::System,
        AppearanceMode::Light => Appearance::Light,
        AppearanceMode::Dark => Appearance::Dark,
    }
}

