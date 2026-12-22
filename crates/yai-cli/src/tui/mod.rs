//! The inline TUI: finished text goes to the terminal's own scrollback and only
//! the bottom area is redrawn (`docs/plano/12-cli.md` §4).

pub mod app;
pub mod commands;
pub mod markdown;
pub mod palette;
pub mod plain;
pub mod question;
pub mod run;
pub mod theme;
pub mod tools;
pub mod view;
