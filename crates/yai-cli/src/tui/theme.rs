//! What each part looks like. Only weight and emphasis until the colour tokens
//! exist (task 02.3b): no literal colour anywhere in the TUI.

use ratatui::style::{Modifier, Style};

pub fn strong() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}

pub fn emphasis() -> Style {
    Style::new().add_modifier(Modifier::ITALIC)
}

pub fn muted() -> Style {
    Style::new().add_modifier(Modifier::DIM)
}

pub fn heading() -> Style {
    strong().add_modifier(Modifier::UNDERLINED)
}

pub fn code() -> Style {
    Style::new()
}

/// A syntax scope, from the most specific rule that matches.
pub fn syntax(scope: &str) -> Style {
    match scope {
        s if s.starts_with("comment") => muted(),
        s if s.starts_with("keyword") || s.starts_with("storage") => strong(),
        s if s.starts_with("string") => emphasis(),
        _ => code(),
    }
}
