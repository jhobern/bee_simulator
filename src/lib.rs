//! Bee-colony simulator core.
//!
//! This crate holds the whole game: the simulation (`sim`), the game state and
//! input handling (`app`), and the terminal front-end (`ui`). It is compiled as
//! a library so more than one binary can drive the same simulation — the
//! terminal UI in `src/main.rs` and the experimental graphical UI in
//! `src/bin/gui.rs` both build on top of it.

pub mod app;
pub mod geometry;
pub mod keys;
pub mod pollen;
pub mod sim;
pub mod storage;
#[cfg(feature = "tui")]
pub mod ui;
/// Real-world unit formatting for everything the player reads.
pub mod units;

#[cfg(feature = "gui")]
pub mod gui;

pub use app::App;

// The app-level tests drive the game through terminal key events.
#[cfg(all(test, feature = "tui"))]
mod tests;
