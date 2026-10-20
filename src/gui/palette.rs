//! Cartoony colour palettes for the graphical front-end.
//!
//! These are purpose-built for the GUI rather than reused from the terminal
//! theme, which is tuned for character cells.
//!
//! This module is the *landscape* palette: terrain, fog, water, the overworld.
//! Comb colours are deliberately not here. They live in
//! [`crate::comb_palette`], outside `gui`, because the terminal front-end
//! ([`crate::ui::theme`]) and the pollen model ([`crate::pollen`]) have to
//! agree with them cell for cell; a GUI-only copy would be a second source of
//! truth and would drift. [`super::wax`] shades those shared colours for
//! drawing but does not define any.

use egui::Color32;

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
pub const OCEAN: Color32 = Color32::from_rgb(18, 29, 47);
/// Linear blend between two colours (`t` in 0..=1).
pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Dim a colour toward [`SHADOW`] — used to draw unexplored terrain as a faint
/// shadow rather than opaque fog.
///
/// How far it is pulled is a contrast decision, not just a brightness one: fog
/// shrinks every difference between terrains by the same factor, so pulling it
/// all the way down left pasture, scrub and bare hill within a few levels of
/// each other and the unexplored map read as camouflage. Keeping a third of the
/// ground's own colour is dim enough to say plainly that the player has not
/// been there, while leaving the country under the fog some shape.
pub fn shadowed(c: Color32) -> Color32 {
    lerp(c, SHADOW, 0.68)
}

/// The fill colour for an overworld terrain tile.
pub fn terrain_color(t: Terrain) -> Color32 {
    match t {
        Terrain::Grass => Color32::from_rgb(112, 176, 82),
        Terrain::Meadow => Color32::from_rgb(154, 198, 92),
        Terrain::Forest => Color32::from_rgb(52, 112, 62),
        Terrain::Water => Color32::from_rgb(72, 132, 190),
        Terrain::Hill => Color32::from_rgb(150, 128, 100),
        Terrain::Town => Color32::from_rgb(202, 200, 206),
        Terrain::Moor => Color32::from_rgb(158, 102, 24),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocean_matches_unexplored_sea() {
        // The off-map/backdrop water must read exactly like an unexplored on-map
        // sea tile so the two are seamless; keep OCEAN in step with the terrain.
        assert_eq!(
            OCEAN,
            shadowed(super::super::terrain::ground(
                super::super::terrain::GroundStyle::Natural,
                Terrain::Water,
                0.0,
                0.5
            ))
        );
    }
}
