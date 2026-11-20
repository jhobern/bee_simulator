//! Launcher for the experimental graphical (egui) front-end.
//!
//! All the actual GUI code lives in the library (`bee_simulator::gui`) so it can
//! use the simulation's `crate::sim::…` paths directly; this binary is just the
//! entry point. Build/run with `--features gui`, or in the browser with
//! `trunk serve` (see `index.html`).

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    bee_simulator::gui::run()
}

#[cfg(target_arch = "wasm32")]
fn main() {
    bee_simulator::gui::run_web();
}
