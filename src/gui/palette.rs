//! Cartoony colour palettes for the graphical front-end.
//!
//! These are purpose-built for the GUI rather than reused from the terminal
//! theme, which is tuned for character cells. Store cells (honey/nectar/pollen)
//! are shaded by how full they are.

use egui::Color32;

use crate::sim::interior::{CELL_UNITS, Cell};
use crate::sim::world::Terrain;

/// Colour an unexplored tile is dimmed toward, so the map still reads faintly
/// through the fog instead of being solid black.
pub const SHADOW: Color32 = Color32::from_rgb(14, 16, 22);
/// Deep open sea. Shown for unexplored / off-map ground in the zoomed-out
/// overview and as the map's backdrop, so the surrounds read as ocean rather
/// than a black void — the island appears to rise out of the water. Deliberately
/// matches `shadowed(terrain_color(Water))` (RGB 24, 37, 52), the colour an
/// *unexplored* on-map sea tile takes, so the off-map water is seamless with the
/// as-yet-unseen ocean around the island rather than the brighter explored sea.
pub const OCEAN: Color32 = Color32::from_rgb(24, 37, 52);
/// The bloom marker tint for a tile carrying forage, used both as the little
/// dot up close and as a fill tint when hexes are too small to dot cleanly.
pub const BLOOM: Color32 = Color32::from_rgb(236, 96, 160);
/// Empty (undrawn) comb cell — the dark wax of a bare frame.
pub const BARE: Color32 = Color32::from_rgb(58, 48, 34);
/// Drawn but empty comb.
pub const COMB: Color32 = Color32::from_rgb(226, 202, 138);

/// Linear blend between two colours (`t` in 0..=1).
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Dim a colour toward [`SHADOW`] — used to draw unexplored terrain as a faint
/// shadow rather than opaque fog.
pub fn shadowed(c: Color32) -> Color32 {
    lerp(c, SHADOW, 0.82)
}

/// The fill colour for a comb cell, given its state. Store cells fade from the
/// empty-comb colour up to their full-strength hue as they fill.
pub fn cell_color(cell: Cell) -> Color32 {
    let fill = (cell.amount() / CELL_UNITS).clamp(0.0, 1.0);
    match cell {
        Cell::Bare => BARE,
        Cell::Comb => COMB,
        Cell::Honey(_) => lerp(COMB, Color32::from_rgb(240, 176, 36), 0.35 + 0.65 * fill),
        // Sealed cells whiten over as the wax capping hides the honey beneath.
        Cell::CappedHoney(_) => lerp(
            lerp(COMB, Color32::from_rgb(240, 176, 36), 0.35 + 0.65 * fill),
            Color32::from_rgb(238, 226, 198),
            0.55,
        ),
        Cell::Nectar(_) => lerp(COMB, Color32::from_rgb(248, 214, 92), 0.3 + 0.7 * fill),
        Cell::Pollen(_) => lerp(COMB, Color32::from_rgb(232, 146, 40), 0.4 + 0.6 * fill),
        // Fed syrup is clear and pale, so it never reads as the colony's honey.
        Cell::Syrup(_) => lerp(COMB, Color32::from_rgb(200, 214, 220), 0.35 + 0.65 * fill),
        Cell::Egg { .. } => Color32::from_rgb(232, 232, 214),
        Cell::Larva { .. } => Color32::from_rgb(246, 240, 198),
        Cell::Capped { .. } => Color32::from_rgb(172, 122, 70),
    }
}

/// The fill colour for an overworld terrain tile.
pub fn terrain_color(t: Terrain) -> Color32 {
    match t {
        Terrain::Grass => Color32::from_rgb(112, 176, 82),
        Terrain::Meadow => Color32::from_rgb(154, 198, 92),
        Terrain::Forest => Color32::from_rgb(52, 112, 62),
        Terrain::Water => Color32::from_rgb(72, 132, 190),
        Terrain::Hill => Color32::from_rgb(150, 128, 100),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocean_matches_unexplored_sea() {
        // The off-map/backdrop water must read exactly like an unexplored on-map
        // sea tile so the two are seamless; keep OCEAN in step with the terrain.
        assert_eq!(OCEAN, shadowed(terrain_color(Terrain::Water)));
    }
}
