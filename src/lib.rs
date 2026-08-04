//! Bee-colony simulator core.
//!
//! This crate holds the whole game: the simulation (`sim`), the game state and
//! input handling (`app`), and the terminal front-end (`ui`). It is compiled as
//! a library so more than one binary can drive the same simulation — the
//! terminal UI in `src/main.rs` and the experimental graphical UI in
//! `src/bin/gui.rs` both build on top of it.

pub mod app;
pub mod geometry;
pub mod sim;
pub mod ui;

#[cfg(feature = "gui")]
pub mod gui;

pub use app::App;

#[cfg(test)]
mod tests;
