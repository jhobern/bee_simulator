//! The key events [`App::on_key`](crate::App::on_key) understands.
//!
//! With the terminal front-end these are crossterm's own types. Without it (the
//! web build, where crossterm cannot compile) a minimal stand-in of the same
//! shape keeps the shared input code compiling; nothing feeds it there, since
//! the GUI handles its own input.

#[cfg(feature = "tui")]
pub use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind};

#[cfg(not(feature = "tui"))]
pub use stand_in::*;

#[cfg(not(feature = "tui"))]
mod stand_in {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KeyCode {
        Char(char),
        Esc,
        Up,
        Down,
        Left,
        Right,
        Enter,
        Tab,
        BackTab,
        F(u8),
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum KeyEventKind {
        Press,
        Repeat,
        Release,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct KeyEvent {
        pub code: KeyCode,
        pub kind: KeyEventKind,
    }
}
