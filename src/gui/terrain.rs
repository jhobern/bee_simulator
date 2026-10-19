//! How the overworld's ground is coloured and lit.
//!
//! The map used to be one flat fill per terrain kind: every grass tile exactly
//! the same green, every forest tile exactly the same dark green, and the whole
//! island therefore a poster of five colours laid out on a honeycomb. The tiles
//! already carry the one thing that could fix that — each has an `elevation`
//! from world-gen that nothing had ever drawn — so this module turns the map
//! into shaded relief:
//!
//! * [`ground`] gives a tile its colour from its terrain *and* its height, with
//!   a little per-tile variation, so a forest reads as a mass of trees rather
//!   than a painted block, and high ground dries out toward rock.
//! * [`Relief`] lights that colour from a fixed north-west sun, the way a
//!   shaded-relief map always has, so ridges and valleys stand out.
//! * [`Sun`] carries the hour's own light — warm at dawn and dusk, blue by
//!   night — so the map keys off the same clock the forage scenes do.
//!
//! The relief light is deliberately *not* the sim's sun. A map lit by the real
//! sun goes flat at noon (the light is straight overhead, so nothing casts) and
//! inverts at dusk (lit from the east, which reads to the eye as valleys
//! becoming ridges). Cartographers settled this long ago: hold the relief light
//! fixed in the north-west and let the time of day colour the scene instead.

use egui::Color32;

use crate::sim::world::{ELEV_FULL_SCALE_M, Terrain};

use super::palette::lerp;

/// Vertical exaggeration applied to the elevation field before shading, as a
/// slope multiplier per metre of rise per tile.
///
/// A tile is about 170 m across and the island's whole range is 1,600 m, so
/// even a cliff is a gentle slope at true scale and a true-scale surface would
/// shade almost perfectly flat; this is what turns it into country with shape
/// to it. Expressed against [`ELEV_FULL_SCALE_M`] rather than as a bare number
/// so the shading keeps its strength if that scale is ever restated.
///
/// Doubled from 9 after the relief was measured rather than eyeballed: at 9, a
/// gentle hillside of 5 m of fall per 170 m hex shifted the ground by 3%,
/// which is invisible, and ordinary 10 m country by 6%. 18 lifts those to 6%
/// and 14%. Going further starts crushing ordinary hillsides against
/// [`Relief::shade`]'s clamp — at 20, a 20 m slope already saturates — which
/// would *lose* the shape of the steep ground rather than show more of it.
const EXAGGERATION: f32 = 18.0 / ELEV_FULL_SCALE_M;

/// A cheap, stable hash of a tile's coordinates into `0.0..1.0`, used to vary
/// one terrain's colour from tile to tile.
pub fn jitter(x: i32, y: i32, salt: u32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ salt;
    n ^= n >> 15;
    n = n.wrapping_mul(0x2545_F491);
    n ^= n >> 13;
    (n as f32) / (u32::MAX as f32)
}

/// Scale a colour's brightness.
fn gain(c: Color32, f: f32) -> Color32 {
    let g = |x: u8| (x as f32 * f).clamp(0.0, 255.0) as u8;
    Color32::from_rgb(g(c.r()), g(c.g()), g(c.b()))
}

/// The ground colour of a tile: its terrain, shifted by how high it lies, and
/// varied a little per tile so a stretch of one terrain reads as ground rather
/// than as a painted area.
///
/// `elevation` is the tile's own height in metres. `vary` is a per-tile random
/// in `0.0..1.0` (see [`jitter`]); pass `0.5` for the plain, unvaried colour.
pub fn ground(t: Terrain, elevation: f32, vary: f32) -> Color32 {
    let e = elevation.clamp(0.0, ELEV_FULL_SCALE_M);
    let col = match t {
        // Pasture: lush and a touch blue in the damp hollows, drying as it
        // climbs — but never as far as olive. Letting grass dry toward the same
        // tawny the hills are made the two indistinguishable over most of the
        // map, which is what turned the island into camouflage.
        //
        // The ramp runs from sea level rather than from 480 m, where it used to
        // start. Below that there was no height in the colour at all, and below
        // that is where the island is lived in: the Midlands, both cities and
        // the whole north coast carried one flat green however the land rose
        // and fell under them. Relief shading cannot cover for it, because
        // shading shows *slope* — a high flat plateau and a low flat plain
        // shade exactly alike.
        Terrain::Grass => lerp(
            Color32::from_rgb(84, 138, 70),
            Color32::from_rgb(128, 150, 78),
            (e / 1280.0).clamp(0.0, 1.0),
        ),
        // Meadow: the pale, flowery grassland between pasture and scrub. Kept
        // markedly lighter than pasture — this is the one terrain whose whole
        // character is openness, and value is what carries that at map scale.
        Terrain::Meadow => lerp(
            Color32::from_rgb(156, 182, 100),
            Color32::from_rgb(192, 194, 126),
            (e / 1280.0).clamp(0.0, 1.0),
        ),
        // Forest: wet gullies hold the darkest, bluest green; the canopy thins
        // and yellows as it runs up a ridge. The darkest ground on the map by a
        // clear margin, so woodland reads as mass rather than as another green.
        Terrain::Forest => lerp(
            Color32::from_rgb(30, 68, 50),
            Color32::from_rgb(66, 96, 54),
            (e / 1280.0).clamp(0.0, 1.0),
        ),
        // Water: deep offshore, shoaling toward a muted slate-teal.
        //
        // Elevation is a poor guide to depth and cannot be leaned on hard.
        // Rivers are cut at the height of the land they run through, and on
        // this map that height (about 350..480 m) overlaps almost completely
        // with the open sea's (160..465 m) — so no elevation ramp can tell a
        // creek from a bay. Depth proper is decided in `world::sample_patch`,
        // which can see how much water surrounds a tile; all this ramp does is
        // keep the real deeps dark.
        Terrain::Water => lerp(
            Color32::from_rgb(26, 58, 100),
            Color32::from_rgb(70, 106, 116),
            (e / 880.0).clamp(0.0, 1.0),
        ),
        // Hill: scree and bare rock, warm grey-brown all the way up. No green
        // in it at all — the hills are the map's one unvegetated ground, and
        // that is only legible if they are a different *hue* from the pasture
        // around them rather than a slightly duller shade of it.
        Terrain::Hill => lerp(
            Color32::from_rgb(130, 116, 96),
            Color32::from_rgb(182, 174, 160),
            (e / ELEV_FULL_SCALE_M).clamp(0.0, 1.0),
        ),
        // Town: roofs and road, from far enough up that no single house is a
        // colour. A pale cool grey with the faintest lilac in it, and the only
        // ground on the map that is not warm — which is the whole point. The
        // obvious choice, a warm grey-ochre, came out 4.9 ΔE₀₀ from bare hill
        // at the same height (the test below wants 10), because a hilltop is
        // already a pale warm grey: two unvegetated greys cannot both be warm.
        // Slate, zincalume and asphalt are cool, so the town takes the cool
        // side and the hills keep the warm one.
        Terrain::Town => lerp(
            Color32::from_rgb(190, 188, 194),
            Color32::from_rgb(216, 214, 220),
            (e / 1280.0).clamp(0.0, 1.0),
        ),
        // Moorland: buttongrass, which is a deep tawny ochre in life and the
        // one ground on the map with real chroma in it. It has to be, because
        // the nearest colour to it is bare hill — a pale warm grey-brown —
        // and the two have to stay apart for a deuteranope as well as for
        // everyone else.
        //
        // The ramp is short on purpose, and that is measured rather than
        // chosen. Buttongrass grows on waterlogged flats and plateau pans; it
        // does not dry out and pale as it climbs the way pasture does. It also
        // cannot: lightening the top of the ramp to (176, 122, 44) — the same
        // climb `Grass` makes — drops the pair against `Hill` to 5.1 ΔE₀₀
        // under deuteranopia, below the bar of 6. As it stands the worst pair
        // over the whole elevation range is 16.6 normal and 7.3 under
        // deuteranopia, both against `Hill`.
        Terrain::Moor => lerp(
            Color32::from_rgb(144, 88, 16),
            Color32::from_rgb(164, 108, 26),
            (e / 1280.0).clamp(0.0, 1.0),
        ),
    };
    // Water varies far less: a lake stippled like a field looks like static.
    let spread = if t == Terrain::Water { 0.04 } else { 0.075 };
    gain(col, 1.0 + (vary - 0.5) * spread)
}

/// The fixed cartographic light the relief is shaded by, and the slope it is
/// shading. Built once a frame and asked for a multiplier per tile.
#[derive(Clone, Copy)]
pub struct Relief {
    /// Unit light direction, pointing from the ground toward the lamp.
    lx: f32,
    ly: f32,
    lz: f32,
    /// How hard the shading bites, 0 (flat map) .. 1.
    strength: f32,
}

impl Default for Relief {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl Relief {
    /// A north-west light at about 45° above the horizon. `strength` scales the
    /// whole effect, so coarse zooms — where a cell is an average of a wide
    /// block and its slope is correspondingly gentle — can lean on it harder
    /// without the close view turning to corrugated iron.
    pub fn new(strength: f32) -> Self {
        // Azimuth 315° (north-west), altitude 45°.
        let (az, alt) = (-0.75 * std::f32::consts::PI, std::f32::consts::FRAC_PI_4);
        Self {
            lx: az.cos() * alt.cos(),
            ly: az.sin() * alt.cos(),
            lz: alt.sin(),
            strength,
        }
    }

    /// How brightly a surface sloping by `(dzdx, dzdy)` per tile is lit, as a
    /// multiplier about 1.0. Both differences are *central* — the height to the
    /// east less the height to the west — so the slope is the one through the
    /// tile rather than the one off one of its sides.
    pub fn shade(&self, dzdx: f32, dzdy: f32) -> f32 {
        let (nx, ny) = (-dzdx * EXAGGERATION, -dzdy * EXAGGERATION);
        let len = (nx * nx + ny * ny + 1.0).sqrt();
        let lambert = (nx * self.lx + ny * self.ly + self.lz) / len;
        // Remap from "cosine of the angle to the lamp" to a multiplier that
        // leaves flat ground alone: flat country must come out at its own
        // colour, or the whole map shifts brightness as the exaggeration or
        // the light angle is tuned.
        (1.0 + (lambert - self.lz) * 1.15 * self.strength).clamp(0.72, 1.3)
    }
}

/// The hour's light over the map: how bright it is and what colour it is.
/// Unlike [`Relief`], this *does* follow the sim's clock — it is the dusk and
/// the moonlight, not the shape of the ground.
#[derive(Clone, Copy)]
pub struct Sun {
    /// The colour daylight takes at this hour.
    tone: Color32,
    /// How far to pull the ground toward `tone`, 0..1.
    wash: f32,
    /// How far to pull it toward night, 0..1.
    night: f32,
}

impl Sun {
    /// `elevation` is the clock's signed sun height (-1..1), which — unlike its
    /// ambient `light` — keeps running below the horizon and so can tell late
    /// dusk from midnight.
    pub fn new(elevation: f32) -> Self {
        let elev = elevation.clamp(-1.0, 1.0);
        // Golden near the horizon from either side, white overhead.
        let warmth = (1.0 - (elev.abs() / 0.5).min(1.0)).powf(0.9) * (elev + 0.2).clamp(0.0, 1.0);
        let day = ((elev + 0.12) / 1.12).clamp(0.0, 1.0).powf(0.45);
        Self {
            tone: lerp(
                Color32::from_rgb(255, 246, 226),
                Color32::from_rgb(255, 162, 92),
                warmth,
            ),
            wash: 0.10 + 0.28 * warmth,
            night: (1.0 - day) * 0.66,
        }
    }

    /// Everything about this light that [`Sun::apply`] can see, as one
    /// comparable value, for a renderer caching ground it has already lit.
    ///
    /// Quantised on the *output* side rather than on the sun's elevation. The
    /// elevation enters through a 0.45 power, which is vertical at first light
    /// — an even step in elevation is a wildly uneven step in brightness
    /// around dawn, and a step coarse enough to be worth having there is a
    /// visible jump. `wash` and `night` are what actually reach the pixel, and
    /// `apply` is linear in both, so a step of 1/512 in either moves any
    /// channel of any colour by at most half of one of its 255 levels: under
    /// the resolution of the thing being drawn on.
    pub fn key(&self) -> (u32, i32, i32) {
        const STEP: f32 = 1.0 / 512.0;
        (
            u32::from_le_bytes(self.tone.to_array()),
            (self.wash / STEP).round() as i32,
            (self.night / STEP).round() as i32,
        )
    }

    /// Colour `c` by the hour: warmed toward the low sun, then sunk toward a
    /// cool, desaturated night. The land never goes fully black — a map you
    /// cannot read at night is a map you cannot play at night.
    pub fn apply(&self, c: Color32) -> Color32 {
        let c = lerp(
            c,
            Color32::from_rgb(
                ((c.r() as f32 * self.tone.r() as f32) / 255.0) as u8,
                ((c.g() as f32 * self.tone.g() as f32) / 255.0) as u8,
                ((c.b() as f32 * self.tone.b() as f32) / 255.0) as u8,
            ),
            self.wash,
        );
        // Night drains colour as well as light: the eye's own colour vision
        // gives out, so moonlit country reads blue-grey rather than as a dark
        // copy of its daytime self.
        let y = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
        let grey = Color32::from_rgb(y as u8, y as u8, y as u8);
        // Not too far, though: night and fog of war multiply, and between them
        // they were flattening unexplored country to a single blue-grey.
        let c = lerp(c, grey, self.night * 0.30);
        lerp(c, Color32::from_rgb(20, 30, 58), self.night)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_ground_is_left_alone() {
        // The whole map's brightness must not drift as the shading is tuned,
        // so level country has to come out at exactly its own colour.
        let r = Relief::new(1.0);
        assert!((r.shade(0.0, 0.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn north_west_slopes_are_lit_and_south_east_slopes_shaded() {
        let r = Relief::new(1.0);
        // Ground falling away to the south-east faces the north-west lamp,
        // at 32 m of fall per tile.
        let facing = r.shade(32.0, 32.0);
        let away = r.shade(-32.0, -32.0);
        assert!(facing > 1.0, "a north-west face should be lit: {facing}");
        assert!(away < 1.0, "a south-east face should be shaded: {away}");
    }

    #[test]
    fn high_ground_dries_out() {
        // A hilltop should read paler and rockier than its own lower slopes.
        let low = ground(Terrain::Hill, 1248.0, 0.5);
        let top = ground(Terrain::Hill, ELEV_FULL_SCALE_M, 0.5);
        assert!(
            top.r() as u16 + top.g() as u16 + top.b() as u16
                > low.r() as u16 + low.g() as u16 + low.b() as u16
        );
    }

    #[test]
    fn open_sea_is_deeper_than_an_inland_lake() {
        // World-gen leaves the ocean at elevation zero and cuts rivers and
        // lakes into the land height they drain, so the ramp has to put the sea
        // darker than the Tamar.
        let sea = ground(Terrain::Water, 0.0, 0.5);
        let lake = ground(Terrain::Water, 800.0, 0.5);
        assert!(lake.b() > sea.b() && lake.g() > sea.g());
    }

    #[test]
    fn night_is_dim_but_never_black() {
        let night = Sun::new(-0.9);
        let lit = night.apply(ground(Terrain::Grass, 800.0, 0.5));
        let sum = lit.r() as u16 + lit.g() as u16 + lit.b() as u16;
        assert!(sum > 40, "night map must stay readable: {lit:?}");
        assert!(sum < 260, "night map must still read as night: {lit:?}");
    }
    #[test]
    fn every_ground_reads_apart_from_every_other_ground() {
        // The overworld's ground palette had no contrast test at all until the
        // town was added to it, and the town is exactly the colour that needed
        // one: it is the second unvegetated ground on a map whose first one,
        // bare hill, is already a pale warm grey.
        //
        // The bars are G14's: ΔE₀₀ ≥ 10 for normal vision — "comfortably
        // distinct at a glance", see [`crate::cielab`] — and ≥ 6 under
        // protanopia and deuteranopia, where the map's greens and tans fall
        // together.
        //
        // Pairs are compared **at the same elevation**, with each tile's own
        // `vary` jitter swept independently across its whole range. Comparing
        // across elevations would be measuring a picture the map cannot draw:
        // grass at 1,280 m against meadow at sea level comes out at 9.7, but
        // the elevation field is smooth and never puts two such tiles side by
        // side.
        use crate::cielab::{Cvd, delta_e, delta_e_cvd};
        let all = Terrain::ALL;
        let rgb = |c: Color32| (c.r(), c.g(), c.b());
        for (n, &a) in all.iter().enumerate() {
            for &b in &all[n + 1..] {
                for step in 0..=20 {
                    let e = step as f32 / 20.0 * ELEV_FULL_SCALE_M;
                    for va in 0..=10 {
                        for vb in 0..=10 {
                            let (x, y) = (
                                rgb(ground(a, e, va as f32 / 10.0)),
                                rgb(ground(b, e, vb as f32 / 10.0)),
                            );
                            let normal = delta_e(x, y);
                            let protan = delta_e_cvd(x, y, Cvd::Protanopia);
                            let deutan = delta_e_cvd(x, y, Cvd::Deuteranopia);
                            assert!(normal >= 10.0, "{a:?}/{b:?} at {e} m is {normal:.1} apart");
                            assert!(
                                protan >= 6.0,
                                "{a:?}/{b:?} at {e} m is {protan:.1} apart to a protanope"
                            );
                            assert!(
                                deutan >= 6.0,
                                "{a:?}/{b:?} at {e} m is {deutan:.1} apart to a deuteranope"
                            );
                        }
                    }
                }
            }
        }
    }
}
