//! Launcher for the experimental graphical (egui) front-end.
//!
//! All the actual GUI code lives in the library (`bee_simulator::gui`) so it can
//! use the simulation's `crate::sim::…` paths directly; this binary is just the
//! entry point. Build/run with `--features gui`.

fn main() -> eframe::Result {
    bee_simulator::gui::run()
}
