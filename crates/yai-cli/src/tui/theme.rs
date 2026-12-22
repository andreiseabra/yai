//! What each part looks like. Colours come only from the generated palette
//! (`design-system/tokens`); without colour, weight and emphasis carry the state.

use std::sync::{PoisonError, RwLock};

use ratatui::style::{Color, Modifier, Style};

use super::palette::{DARK, LIGHT, Palette, Shade};

/// What the terminal can show (`docs/plano/13-design-system.md` §5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    TrueColor,
    Indexed,
    Ansi,
    None,
}

impl Level {
    pub fn detect(env: impl Fn(&str) -> Option<String>) -> Self {
        let set = |name| env(name).filter(|value| !value.is_empty());
        let term = set("TERM").unwrap_or_default();
        if set("NO_COLOR").is_some() || term == "dumb" {
            return Self::None;
        }
        let truecolor = matches!(set("COLORTERM"), Some(v) if v == "truecolor" || v == "24bit")
                // Windows Terminal announces itself only this way.
                || set("WT_SESSION").is_some();
        if truecolor {
            Self::TrueColor
        } else if term.contains("256color") {
            Self::Indexed
        } else {
            Self::Ansi
        }
    }
}

pub fn color(level: Level, shade: Shade) -> Option<Color> {
    let (r, g, b) = shade.rgb;
    match level {
        Level::TrueColor => Some(Color::Rgb(r, g, b)),
        Level::Indexed => Some(Color::Indexed(shade.x256)),
        // The first sixteen follow the terminal's own colour theme.
        Level::Ansi => Some(Color::Indexed(shade.ansi)),
        Level::None => None,
    }
}

/// Unset means no colour.
static CHOSEN: RwLock<Option<(Level, &Palette)>> = RwLock::new(None);

/// At startup. `light` is the terminal's background.
pub fn choose(level: Level, light: bool) {
    let chosen = Some((level, if light { &LIGHT } else { &DARK }));
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = chosen;
}

fn painted(role: fn(&Palette) -> Shade) -> Option<Style> {
    let (level, palette) = (*CHOSEN.read().unwrap_or_else(PoisonError::into_inner))?;
    color(level, role(palette)).map(|color| Style::new().fg(color))
}

pub fn strong() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}

pub fn emphasis() -> Style {
    Style::new().add_modifier(Modifier::ITALIC)
}

pub fn muted() -> Style {
    painted(|p| p.text_muted).unwrap_or_else(|| Style::new().add_modifier(Modifier::DIM))
}

pub fn accent() -> Style {
    painted(|p| p.accent_text).unwrap_or_default()
}

pub fn heading() -> Style {
    accent().patch(strong().add_modifier(Modifier::UNDERLINED))
}

pub fn code() -> Style {
    Style::new()
}

pub fn inline_code() -> Style {
    accent()
}

pub fn added() -> Style {
    painted(|p| p.status_success).unwrap_or_default()
}

pub fn danger() -> Style {
    painted(|p| p.status_danger).unwrap_or_else(strong)
}

/// A syntax scope, from the most specific rule that matches.
pub fn syntax(scope: &str) -> Style {
    match scope {
        s if s.starts_with("comment") => muted(),
        s if s.starts_with("keyword") || s.starts_with("storage") => accent().patch(strong()),
        s if s.starts_with("string") => painted(|p| p.status_success).unwrap_or_else(emphasis),
        _ => code(),
    }
}
