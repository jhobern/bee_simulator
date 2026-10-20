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

/// The default vertical exaggeration applied to the elevation field before
/// shading, as a rise in metres spread over the island's whole range.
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
/// and 14%.
///
/// The cost of going further is subtler than it looks, and the figure quoted
/// here before ("at 20, a 20 m slope already saturates") was wrong — measured,
/// a 20 m fall at 20 reads 1.225 against a 1.30 clamp, nowhere near it. What
/// actually happens is that [`Relief::shade`] is **not monotonic in slope**.
/// Brightness peaks where the surface faces the lamp squarely and falls away
/// beyond, so each exaggeration has a fall at which ground is brightest and
/// past which steeper ground reads *dimmer*. On a north-west-facing slope,
/// the fall at which the clamp is first reached is:
///
/// | exaggeration | 9 | **18** | 20 | 24 | 40 |
/// |---|---|---|---|---|---|
/// | saturates at | 74 m | **37 m** | 34 m | 28 m | 17 m |
///
/// per 170 m hex. Winding the dial up therefore flattens progressively more of
/// the steep country into one uniform bright face, and then inverts it. 18 is
/// a reasonable place to sit: 37 m of fall per hex is a 22% grade, so only
/// genuinely steep ground is affected, though note that above ~80 m of fall
/// the inversion is already visible at this setting.
pub const DEFAULT_EXAGGERATION: f32 = 18.0;

/// The most exaggeration the slider will offer.
///
/// At 24 the steep ground saturates from 28 m of fall per hex (a 16% grade)
/// rather than 37 m, so the dial's top end does measurably lose shape in the
/// mountains — but it is the player's dial, the cost is confined to steep
/// country, and someone on a dim panel may want the extra bite. Going much
/// past this is not a matter of taste: at 40 the saturation point is 17 m,
/// which is ordinary rolling country, and the map would lose its shape where
/// most of the island actually lives.
pub const MAX_EXAGGERATION: f32 = 24.0;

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

/// How the overworld colours its ground.
///
/// Both styles read the same elevation field; they differ in what they let the
/// player see with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GroundStyle {
    /// Terrain colour, shifted a little by height. What the ground *is*.
    #[default]
    Natural,
    /// Atlas-style height bands, ignoring terrain. What the ground *is doing*.
    ///
    /// Relief shading shows only slope, so a high flat plateau and a low flat
    /// plain shade identically — and Tasmania's Central Plateau is exactly
    /// that case. A hypsometric tint is the cartographer's standing answer:
    /// colour by absolute height and the plateau reads as a raised table
    /// rather than as more lowland.
    Hypsometric,
}

/// The hypsometric ramp: the upper edge of each height band and the colour
/// land inside it takes, lowest first. The last band catches everything above
/// it, so the table cannot be escaped however high the terrain goes.
///
/// **Bands rather than a continuous gradient**, deliberately. A smooth ramp
/// shows relative height but makes an absolute one unreadable — which is the
/// whole point here, since the complaint this answers is that a plateau and a
/// plain look alike. A banded tint renders a flat plateau as one flat colour
/// plainly different from the flat colour of the plain below it. It is also
/// what an atlas does, for the same reason.
///
/// The edges are chosen for *this* island rather than from a generic table:
/// most of Tasmania's land is below 600 m, the Central Plateau sits around
/// 1,000 m, and Mount Ossa tops out at 1,617 m. So the bands are close
/// together down low, where the country people live in is, and open out above
/// the treeline where there is less to tell apart.
///
/// The colours run green → straw → tan → pale brown → near-white, which is the
/// conventional atlas progression, but they are *also* strictly monotonic in
/// lightness: L\* rises 40.0 → 90.1 in even steps of about seven. That is not
/// decoration, and it is not optional. Green-to-brown is the red-green axis,
/// so a ramp carrying its information in hue collapses under dichromacy — the
/// first draft of this table did exactly that, with two adjacent bands landing
/// 1.5 ΔE₀₀ apart for a deuteranope, which is to say identical. Rebuilding it
/// in Lab with the lightness forced to climb fixed it.
///
/// Measured separations, worst case over the whole table:
///
/// | bands apart | 1 | 2 | 3 | 7 |
/// |---|---|---|---|---|
/// | worst ΔE₀₀, any vision | 5.4 | 10.5 | 16.2 | 41.8 |
///
/// Adjacent bands are deliberately held to a lower bar than the terrain
/// palette's 10, and that is a judgement worth stating rather than hiding.
/// Confusing two *adjacent* bands costs the player a little height resolution;
/// it cannot mislead them, because the ramp is ordered and monotonic in
/// lightness, so the direction of the gradient stays readable even where one
/// step is subtle. What the mode exists to show is a gross difference — the
/// Central Plateau against the Midlands plain is five bands and measures 36.9
/// normal, 21.8 protanopic, 25.6 deuteranopic. The tests below pin all of it.
///
/// Visible to the rest of the GUI so the on-map key can be drawn from the same
/// table that colours the ground — a key built from a second copy of these
/// numbers would be free to drift out of step with the map it explains.
pub(super) const HYPSOMETRIC: &[(f32, Color32)] = &[
    (100.0, Color32::from_rgb(67, 103, 61)),
    (250.0, Color32::from_rgb(93, 120, 65)),
    (450.0, Color32::from_rgb(125, 135, 71)),
    (650.0, Color32::from_rgb(162, 147, 81)),
    (850.0, Color32::from_rgb(201, 158, 103)),
    (1050.0, Color32::from_rgb(228, 173, 136)),
    (1250.0, Color32::from_rgb(233, 197, 176)),
    (f32::INFINITY, Color32::from_rgb(235, 225, 217)),
];

/// The band colour for land lying at `elevation` metres.
fn hypsometric(elevation: f32) -> Color32 {
    HYPSOMETRIC
        .iter()
        .find(|&&(top, _)| elevation < top)
        .map(|&(_, c)| c)
        .unwrap_or(HYPSOMETRIC[HYPSOMETRIC.len() - 1].1)
}

/// The ground colour of a tile: its terrain, shifted by how high it lies, and
/// varied a little per tile so a stretch of one terrain reads as ground rather
/// than as a painted area.
///
/// `elevation` is the tile's own height in metres. `vary` is a per-tile random
/// in `0.0..1.0` (see [`jitter`]); pass `0.5` for the plain, unvaried colour.
pub fn ground(style: GroundStyle, t: Terrain, elevation: f32, vary: f32) -> Color32 {
    let e = elevation.clamp(0.0, ELEV_FULL_SCALE_M);
    // Under a height tint the land is coloured by its band and nothing else —
    // that is what makes the height readable. Water is the one exception: it
    // keeps its own colour, because a sea tinted as "low ground" would read as
    // coastal plain and the island would lose its coastline. The sea is not
    // land at a height of zero.
    if style == GroundStyle::Hypsometric && t != Terrain::Water {
        return gain(hypsometric(e), 1.0 + (vary - 0.5) * 0.03);
    }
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
    /// Vertical exaggeration as a slope multiplier per metre of rise per tile,
    /// i.e. the player's setting already divided by [`ELEV_FULL_SCALE_M`].
    exaggeration: f32,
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
    ///
    /// Exaggeration is [`DEFAULT_EXAGGERATION`]; use [`Relief::exaggerated`]
    /// to honour the player's setting.
    pub fn new(strength: f32) -> Self {
        Self::exaggerated(strength, DEFAULT_EXAGGERATION)
    }

    /// As [`Relief::new`], with the vertical exaggeration dialled to
    /// `exaggeration` metres over the island's whole range.
    pub fn exaggerated(strength: f32, exaggeration: f32) -> Self {
        // Azimuth 315° (north-west), altitude 45°.
        let (az, alt) = (-0.75 * std::f32::consts::PI, std::f32::consts::FRAC_PI_4);
        Self {
            lx: az.cos() * alt.cos(),
            ly: az.sin() * alt.cos(),
            lz: alt.sin(),
            strength,
            exaggeration: exaggeration / ELEV_FULL_SCALE_M,
        }
    }

    /// How brightly a surface sloping by `(dzdx, dzdy)` per tile is lit, as a
    /// multiplier about 1.0. Both differences are *central* — the height to the
    /// east less the height to the west — so the slope is the one through the
    /// tile rather than the one off one of its sides.
    pub fn shade(&self, dzdx: f32, dzdy: f32) -> f32 {
        let (nx, ny) = (-dzdx * self.exaggeration, -dzdy * self.exaggeration);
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
        let low = ground(GroundStyle::Natural, Terrain::Hill, 1248.0, 0.5);
        let top = ground(GroundStyle::Natural, Terrain::Hill, ELEV_FULL_SCALE_M, 0.5);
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
        let sea = ground(GroundStyle::Natural, Terrain::Water, 0.0, 0.5);
        let lake = ground(GroundStyle::Natural, Terrain::Water, 800.0, 0.5);
        assert!(lake.b() > sea.b() && lake.g() > sea.g());
    }

    #[test]
    fn night_is_dim_but_never_black() {
        let night = Sun::new(-0.9);
        let lit = night.apply(ground(GroundStyle::Natural, Terrain::Grass, 800.0, 0.5));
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
                                rgb(ground(GroundStyle::Natural, a, e, va as f32 / 10.0)),
                                rgb(ground(GroundStyle::Natural, b, e, vb as f32 / 10.0)),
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

#[cfg(test)]
mod exaggeration_tests {
    use super::*;

    /// Turning the dial to zero gives a flat map, and the default gives the
    /// relief the island was tuned with.
    #[test]
    fn the_dial_runs_from_a_flat_map_to_the_tuned_default() {
        let flat = Relief::exaggerated(1.0, 0.0);
        for (dx, dy) in [(5.0, 0.0), (0.0, 30.0), (80.0, 80.0), (-120.0, 40.0)] {
            assert_eq!(
                flat.shade(dx, dy),
                1.0,
                "no exaggeration has to mean no shading, or zero on the dial \
                 would still light the map"
            );
        }
        // `Relief::new` is the default dial position, not a separate tuning.
        let (a, b) = (
            Relief::new(1.0),
            Relief::exaggerated(1.0, DEFAULT_EXAGGERATION),
        );
        assert_eq!(a.shade(10.0, 10.0), b.shade(10.0, 10.0));
    }

    /// On the gentle ground most of the island is made of, winding the dial up
    /// gives more shape — which is the whole point of the control.
    #[test]
    fn more_exaggeration_means_more_shape_on_ordinary_country() {
        // 10 m of fall per 170 m hex: ordinary rolling country, and well below
        // any of these settings’ saturation point (see `DEFAULT_EXAGGERATION`).
        let at = |e: f32| Relief::exaggerated(1.0, e).shade(10.0, 10.0);
        let (a, b, c, d) = (
            at(0.0),
            at(9.0),
            at(DEFAULT_EXAGGERATION),
            at(MAX_EXAGGERATION),
        );
        assert!(
            a < b && b < c && c < d,
            "ordinary country must keep gaining relief across the dial, got \
             {a:.3} / {b:.3} / {c:.3} / {d:.3}"
        );
    }

    /// The reason the dial stops at [`MAX_EXAGGERATION`], pinned as a number.
    ///
    /// `Relief::shade` is not monotonic in slope: brightness peaks where the
    /// surface faces the lamp and falls away beyond, so every setting has a
    /// fall at which the ground saturates and past which steeper ground reads
    /// dimmer. Raising the dial lowers that fall. This pins where it sits at
    /// each end, so a change to the light, the clamp or the remap cannot move
    /// it without someone noticing.
    #[test]
    fn winding_the_dial_up_saturates_the_steep_ground_sooner() {
        // The first whole metre of fall per hex, on a north-west-facing slope,
        // at which the shading reaches its clamp.
        let saturates_at = |e: f32| {
            let r = Relief::exaggerated(1.0, e);
            (1..400)
                .find(|&f| r.shade(f as f32, f as f32) >= 1.2999)
                .expect("the clamp is reachable at every dial position")
        };
        for (dial, fall) in [
            (9.0, 74),
            (DEFAULT_EXAGGERATION, 37),
            (MAX_EXAGGERATION, 28),
        ] {
            assert_eq!(
                saturates_at(dial),
                fall,
                "at {dial} the steep ground should saturate from {fall} m of \
                 fall per hex"
            );
        }
        // And the dial must not reach a setting where *ordinary* country
        // saturates. 28 m per 170 m hex is a 16% grade; 17 m (which is where
        // an exaggeration of 40 would put it) is not steep country at all.
        assert!(
            saturates_at(MAX_EXAGGERATION) >= 25,
            "the top of the dial must leave ordinary hillsides unsaturated"
        );
    }
}

#[cfg(test)]
mod hypsometric_tests {
    use super::*;
    use crate::cielab::{Cvd, delta_e, delta_e_cvd, lab};

    fn rgb(c: Color32) -> (u8, u8, u8) {
        (c.r(), c.g(), c.b())
    }

    /// Every vision, worst case, between two band colours.
    fn worst(a: Color32, b: Color32) -> f64 {
        let (x, y) = (rgb(a), rgb(b));
        delta_e(x, y)
            .min(delta_e_cvd(x, y, Cvd::Protanopia))
            .min(delta_e_cvd(x, y, Cvd::Deuteranopia))
    }

    /// The property the ramp’s readability rests on.
    ///
    /// Green through brown is the red-green axis, so a tint carrying its
    /// information in hue alone is unreadable to a dichromat. Lightness is the
    /// channel that survives, so it has to do the work — and it only does if it
    /// climbs the whole way without ever turning back.
    #[test]
    fn the_ramp_gets_steadily_lighter_as_the_land_gets_higher() {
        let mut last = f64::NEG_INFINITY;
        for &(top, c) in HYPSOMETRIC {
            let l = lab(rgb(c)).l;
            assert!(
                l > last + 4.0,
                "the band below {top} m is L*{l:.1} against L*{last:.1} under \
                 it — the ramp must keep getting lighter, by a clear step"
            );
            last = l;
        }
        let (lo, hi) = (
            lab(rgb(HYPSOMETRIC[0].1)).l,
            lab(rgb(HYPSOMETRIC[HYPSOMETRIC.len() - 1].1)).l,
        );
        assert!(
            (39.0..=41.0).contains(&lo) && (89.0..=91.0).contains(&hi),
            "the ramp should still run about L*40 to L*90, got L*{lo:.1} to L*{hi:.1}"
        );
    }

    /// Adjacent bands read apart, and bands further apart read *well* apart.
    ///
    /// The bar for neighbours is 5 rather than the terrain palette’s 10, which
    /// is a deliberate judgement: mistaking one band for the one next to it
    /// costs a little height resolution and cannot mislead, because the ramp is
    /// ordered and monotonic in lightness. Two bands apart is held to the full
    /// terrain bars.
    #[test]
    fn the_bands_read_apart_under_every_vision() {
        for i in 0..HYPSOMETRIC.len() - 1 {
            let got = worst(HYPSOMETRIC[i].1, HYPSOMETRIC[i + 1].1);
            assert!(
                got >= 5.0,
                "bands {i} and {} are {got:.1} apart at worst, which is inside \
                 “hard to tell apart”",
                i + 1
            );
        }
        for i in 0..HYPSOMETRIC.len() - 2 {
            let got = worst(HYPSOMETRIC[i].1, HYPSOMETRIC[i + 2].1);
            assert!(
                got >= 10.0,
                "bands {i} and {} are only {got:.1} apart at worst",
                i + 2
            );
        }
    }

    /// The case the whole mode exists for.
    ///
    /// Relief shading shows slope, so the Central Plateau (a high flat table,
    /// about 1,000 m) and the Midlands (a low flat plain, about 100 m) shade
    /// identically. Under the tint they must be unmistakable.
    #[test]
    fn the_central_plateau_cannot_be_mistaken_for_the_midlands() {
        let got = worst(hypsometric(1000.0), hypsometric(100.0));
        assert!(
            got >= 20.0,
            "a 900 m difference in height came out {got:.1} apart at worst, \
             which is the one thing this mode has to show"
        );
    }

    /// Every terrain is covered, and the sea is the one exception.
    #[test]
    fn the_tint_covers_every_terrain_and_leaves_the_sea_alone() {
        for t in Terrain::ALL {
            let tinted = ground(GroundStyle::Hypsometric, t, 700.0, 0.5);
            if t == Terrain::Water {
                assert_eq!(
                    tinted,
                    ground(GroundStyle::Natural, t, 700.0, 0.5),
                    "the sea has to keep its own colour, or a tinted ocean \
                     reads as coastal plain and the island loses its coastline"
                );
            } else {
                assert!(
                    worst(tinted, hypsometric(700.0)) < 2.0,
                    "{t:?} should take its height band’s colour under the tint, \
                     got {tinted:?}"
                );
            }
        }
        // Two terrains at the same height are the same colour under the tint:
        // that is the point, not a defect.
        assert_eq!(
            ground(GroundStyle::Hypsometric, Terrain::Forest, 300.0, 0.5),
            ground(GroundStyle::Hypsometric, Terrain::Moor, 300.0, 0.5),
        );
        // ...and the natural style still tells them apart.
        assert_ne!(
            ground(GroundStyle::Natural, Terrain::Forest, 300.0, 0.5),
            ground(GroundStyle::Natural, Terrain::Moor, 300.0, 0.5),
        );
    }

    /// The table cannot be escaped, however high or low the ground goes.
    #[test]
    fn every_height_lands_in_a_band() {
        let top = HYPSOMETRIC[HYPSOMETRIC.len() - 1].1;
        for e in [
            -50.0,
            0.0,
            99.9,
            100.0,
            1249.9,
            1250.0,
            ELEV_FULL_SCALE_M,
            1.0e9,
        ] {
            let c = hypsometric(e);
            assert!(
                HYPSOMETRIC.iter().any(|&(_, b)| b == c),
                "{e} m fell outside the table"
            );
        }
        assert_eq!(
            hypsometric(5000.0),
            top,
            "the last band has to catch the rest"
        );
    }
}
