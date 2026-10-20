//! Stored-pollen colours, shared by both front-ends.
//!
//! See [`Source`] for where a cell's colour comes from.
//!
//! Real bee bread is a patchwork: every forager packs her load into a run of
//! neighbouring cells, and what she brings back depends entirely on the flower
//! she worked, so a pollen frame runs from bright yellow through gold and brick
//! orange to olive, cream and dusty violet. It is one of the most colourful
//! things in the hive, and painting it a single orange throws that away.
//!
//! The table lives here, outside either front-end, so the terminal and the
//! graphical views cannot drift apart on what a pollen cell looks like — they
//! are showing the same hive.

use crate::sim::flora::Species;

/// Fallback pollen hues for comb whose history is not recorded, as plain RGB
/// so neither front-end's colour type leaks into the other's build.
///
/// Held to a narrow band of golds and ochres on purpose, with the odd colours
/// kept rare and desaturated. Pollen loads really do run from yellow to olive
/// to violet, but a frame is not an equal mixture of them: the bees work
/// whatever is in bloom, so the great majority of what comes in on any given
/// week is the same two or three shades of gold and the oddities are
/// occasional. Giving seven strongly contrasting hues equal weight turns the
/// frame into confetti, and then nothing on it can be read — not the brood,
/// not the arch of stores, not the bees. The comb is the *background*; it has
/// to stay quiet enough that what is happening on it can be seen.
pub const HUES: [(u8, u8, u8); 7] = [
    (206, 176, 96),  // pale gold
    (198, 158, 74),  // gold
    (184, 138, 66),  // amber
    (168, 128, 78),  // tan
    (152, 140, 92),  // olive
    (174, 116, 76),  // brick
    (150, 132, 134), // dull mauve
];

/// How often each hue comes up. The first three are the everyday golds and
/// fill most of a frame; the rest appear as the odd patch, which is what makes
/// them worth noticing at all.
const WEIGHTS: [usize; 16] = [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 3, 3, 4, 5, 6];

/// Where the pollen packed into a cell came from.
///
/// Recorded per cell, because bee bread keeps the colour it went in with. A
/// frame is a calendar: the wattle a colony worked in late winter is still
/// sitting there, lemon-yellow, under the brown clover of the spring that
/// followed it, and nothing that arrives later changes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Packed from a flower, by a forager who worked it.
    Flower(Species),
    /// A pollen substitute patty the beekeeper put in. Soy flour and brewer's
    /// yeast: it is not pollen and does not look like it.
    Patty,
}

/// Four stored-pollen colours for the cell key, picked to span what the comb
/// actually shows: wattle's lemon, wildflower gold, the brown of clover and
/// the slate of poppy. Real pollen is not all yellow, and the key has to say
/// so or the darker loads read as spoiled comb.
pub const LEGEND: [Species; 4] = [
    Species::Wattle,
    Species::Wildflower,
    Species::WhiteClover,
    Species::Poppy,
];

/// The colour of a load of each species' pollen.
///
/// Pollen is not "pollen-coloured". Each plant's is its own, it is consistent
/// enough that a beekeeper can stand at the entrance and name what the colony
/// is working from the baskets going past, and the range is far wider than
/// people expect: wattle is a hot lemon, clover is frankly brown, poppy is a
/// dark slate that looks almost like dirt in the cell, and lavender is near
/// enough to white. Those are the real colours.
///
/// The old table made this up from position instead, which meant the stores
/// said nothing about what the colony had been doing. Now a frame reads as a
/// record of the season — and because a colony works whatever is actually in
/// bloom, the nest bands in one or two colours at a time rather than turning
/// into confetti, which is what the invented palette had to be kept narrow to
/// avoid.
pub fn species_hue(s: Species) -> (u8, u8, u8) {
    match s {
        // Creamy pale yellow, the colour of the flower itself.
        Species::Leatherwood => (228, 214, 164),
        // Genuinely brown — the one that surprises people.
        Species::WhiteClover => (126, 88, 54),
        // Eucalypt pollen: a strong greenish cream.
        Species::BlueGum => (224, 198, 112),
        // Bramble pollen is a dull grey-green off-white.
        Species::Blackberry => (188, 186, 162),
        // Acacia: the brightest lemon on the frame, and a late-winter flood
        // of it, so a wattle week is unmistakable.
        Species::Wattle => (240, 208, 62),
        // No single plant behind it, so the everyday gold.
        Species::Wildflower => (198, 158, 74),
        // Apple pollen is a pale yellow-white, not the olive this used to
        // claim. Unverified: I could not reach a pollen-colour guide to check
        // the exact shade, so treat this as "pale yellow" rather than a
        // measured value.
        Species::AppleBlossom => (238, 230, 170),
        Species::CherryBlossom => (208, 178, 120),
        // Pale grey, almost white.
        Species::Lavender => (208, 204, 198),
        // Grey: a poppy patch in the band is startling, and real. The colour
        // guides describe opium-poppy loads as grey rather than the near-black
        // this used to be. (The project's review cites "Reiter 1947" for this;
        // I could not trace any such work. The standard reference is Dorothy
        // Hodges, *The Pollen Loads of the Honeybee*, Bee Research
        // Association, 1952.)
        Species::Poppy => (128, 128, 132),
        Species::Tulip => (184, 164, 90),
        // Pale cream, nearly white.
        Species::TeaTree => (222, 216, 200),
        // The eucalypts all run greenish-cream to gold; the white and black
        // gums are near-twins of blue gum, stringybark a shade duller.
        Species::WhiteGum => (226, 204, 128),
        Species::BlackGum => (218, 196, 120),
        Species::Stringybark => (212, 190, 118),
        Species::Bursaria => (224, 214, 178),
        // Banksia: a deep orange-gold brush.
        Species::Banksia => (214, 160, 70),
        // Gorse loads are an orange-brown, which is why a winter frame worked
        // off a gorse hedge bands so dark. Unverified shade.
        Species::Gorse => (196, 106, 76),
        // Composite daisies: strong yellow.
        Species::Flatweed => (226, 176, 60),
        // Canola: the bright lemon-gold of a spring crop frame.
        Species::Canola => (236, 206, 86),
        // Ivy pollen is a dull yellow-green.
        Species::Ivy => (190, 186, 120),
        // A garden is a dozen plants and so a dozen loads; what comes back
        // from one is a mid gold-tan that is nobody's in particular. Named as
        // an average rather than claimed as a colour, which is the honest
        // thing to do for an entry that is not a species.
        Species::CottageGarden => (206, 170, 98),
    }
}

/// Flat khaki: a patty is milled soy and yeast pressed into a cake, and it goes
/// into the comb looking exactly like what it is. Left deliberately drab so a
/// band of bought feed is tellable at a glance from anything the bees brought
/// home themselves.
///
/// Pulled toward olive from the gold it used to be, because the old value sat
/// within a couple of ΔE of mid-stained comb and a band of patty disappeared
/// into the wax around it.
const PATTY: (u8, u8, u8) = (138, 132, 84);

/// The lightness band a *stored* cell's pollen is held inside: no darker than
/// `BAND_LO` and no lighter than `BAND_HI`, measured as Rec. 601 luma.
///
/// The species table is the real colours of real pollen and must stay that
/// way — it is what a basket on a bee's leg is painted with, and naming the
/// flower off the load going past the entrance only works if lavender is
/// near-white and poppy is nearly black. A *cell*, though, is a different
/// problem: it is a small patch of colour surrounded by wax, cappings and
/// brood, and at the extremes of that table it stops being tellable from
/// them. Lavender and leatherwood land on the honey cappings; poppy lands on
/// old brood comb and on foundation.
///
/// Squeezing only the stored colour into a band keeps every species
/// recognisable against the others — clover is still brown, wattle still
/// lemon, poppy still much the darkest thing in the band — while keeping all
/// of them clear of the materials they sit next to.
///
/// Luma rather than CIE L\*: it is an approximation, and a cheap one, but it
/// keeps this module free of a colour space it would otherwise need for one
/// clamp. The palette's real spacing is checked in ΔE2000 by the tests in
/// [`crate::comb_palette`].
const BAND_LO: f32 = 100.0;
const BAND_HI: f32 = 178.0;

/// Hold a colour inside [`BAND_LO`]..=[`BAND_HI`] by blending it toward black
/// or white, which moves its lightness without turning its hue.
pub fn band(c: (u8, u8, u8)) -> (u8, u8, u8) {
    let y = crate::comb_palette::luma(c);
    let t = if y < BAND_LO {
        (BAND_LO - y) / (255.0 - y)
    } else if y > BAND_HI {
        -(y - BAND_HI) / y
    } else {
        return c;
    };
    let f = |x: u8| {
        let x = x as f32;
        (if t > 0.0 {
            x + (255.0 - x) * t
        } else {
            x * (1.0 + t)
        })
        .clamp(0.0, 255.0) as u8
    };
    (f(c.0), f(c.1), f(c.2))
}

/// A representative stored-pollen colour, for legend swatches and the frame
/// strips down the side of the stack — the mean of the species table, put
/// through the same [`band`] a stored cell goes through, so the key is painted
/// in a colour the comb can actually show.
pub fn legend_swatch() -> (u8, u8, u8) {
    let mut sum = (0u32, 0u32, 0u32);
    for s in ALL_SPECIES {
        let (r, g, b) = species_hue(s);
        sum = (sum.0 + r as u32, sum.1 + g as u32, sum.2 + b as u32);
    }
    let n = ALL_SPECIES.len() as u32;
    band(((sum.0 / n) as u8, (sum.1 / n) as u8, (sum.2 / n) as u8))
}

/// Every flower the bees work, for the handful of places that need to reason
/// about the table as a whole rather than about one load.
pub const ALL_SPECIES: [Species; 21] = [
    Species::Leatherwood,
    Species::WhiteClover,
    Species::BlueGum,
    Species::Blackberry,
    Species::Wattle,
    Species::Wildflower,
    Species::AppleBlossom,
    Species::CherryBlossom,
    Species::Lavender,
    Species::Poppy,
    Species::Tulip,
    Species::TeaTree,
    Species::WhiteGum,
    Species::BlackGum,
    Species::Stringybark,
    Species::Bursaria,
    Species::Banksia,
    Species::Gorse,
    Species::Flatweed,
    Species::Canola,
    Species::Ivy,
];

impl Source {
    /// How this is stored in a frame, as one byte per cell.
    ///
    /// Written out by hand rather than taken from the enum's own ordering, so
    /// that adding or reordering a [`Species`] can never silently repaint comb
    /// in an existing save.
    pub fn code(self) -> u8 {
        match self {
            Source::Patty => 1,
            Source::Flower(Species::Leatherwood) => 2,
            Source::Flower(Species::WhiteClover) => 3,
            Source::Flower(Species::BlueGum) => 4,
            Source::Flower(Species::Blackberry) => 5,
            Source::Flower(Species::Wattle) => 6,
            Source::Flower(Species::Wildflower) => 7,
            Source::Flower(Species::AppleBlossom) => 8,
            Source::Flower(Species::CherryBlossom) => 9,
            Source::Flower(Species::Lavender) => 10,
            Source::Flower(Species::Poppy) => 11,
            Source::Flower(Species::Tulip) => 12,
            Source::Flower(Species::TeaTree) => 13,
            Source::Flower(Species::WhiteGum) => 14,
            Source::Flower(Species::BlackGum) => 15,
            Source::Flower(Species::Stringybark) => 16,
            Source::Flower(Species::Bursaria) => 17,
            Source::Flower(Species::Banksia) => 18,
            Source::Flower(Species::Gorse) => 19,
            Source::Flower(Species::Flatweed) => 20,
            Source::Flower(Species::Canola) => 21,
            Source::Flower(Species::Ivy) => 22,
            Source::Flower(Species::CottageGarden) => 23,
        }
    }

    /// The reverse. `0` — and anything unrecognised — means comb whose history
    /// is not known: a frame that came with the hive, or one stored before any
    /// of this was recorded.
    pub fn from_code(c: u8) -> Option<Source> {
        Some(match c {
            1 => Source::Patty,
            2 => Source::Flower(Species::Leatherwood),
            3 => Source::Flower(Species::WhiteClover),
            4 => Source::Flower(Species::BlueGum),
            5 => Source::Flower(Species::Blackberry),
            6 => Source::Flower(Species::Wattle),
            7 => Source::Flower(Species::Wildflower),
            8 => Source::Flower(Species::AppleBlossom),
            9 => Source::Flower(Species::CherryBlossom),
            10 => Source::Flower(Species::Lavender),
            11 => Source::Flower(Species::Poppy),
            12 => Source::Flower(Species::Tulip),
            13 => Source::Flower(Species::TeaTree),
            14 => Source::Flower(Species::WhiteGum),
            15 => Source::Flower(Species::BlackGum),
            16 => Source::Flower(Species::Stringybark),
            17 => Source::Flower(Species::Bursaria),
            18 => Source::Flower(Species::Banksia),
            19 => Source::Flower(Species::Gorse),
            20 => Source::Flower(Species::Flatweed),
            21 => Source::Flower(Species::Canola),
            22 => Source::Flower(Species::Ivy),
            23 => Source::Flower(Species::CottageGarden),
            _ => return None,
        })
    }

    /// This load's own colour.
    pub fn hue(self) -> (u8, u8, u8) {
        match self {
            Source::Flower(s) => species_hue(s),
            Source::Patty => PATTY,
        }
    }
}

/// A plausible flower for pollen packed before play began: the established
/// comb a bought nucleus arrives on, worked by somebody else's bees through a
/// season we never saw.
///
/// Grouped by the same patches as the fallback below, so it bands like stores
/// rather than speckling, and weighted toward the everyday pollens so the
/// loud ones stay occasional — which is how a frame of mixed history actually
/// looks.
pub fn inherited(fi: usize, x: usize, y: usize) -> Source {
    const WORKED: [Species; 8] = [
        Species::Wildflower,
        Species::WhiteClover,
        Species::Wildflower,
        Species::BlueGum,
        Species::WhiteClover,
        Species::AppleBlossom,
        Species::Wildflower,
        Species::Wattle,
    ];
    let (i, j) = patch_of(fi, x, y);
    let h = mix(fi.wrapping_add(0x51ED_2701), i, j) >> 7;
    Source::Flower(WORKED[h as usize % WORKED.len()])
}

/// Roughly how many columns across a patch of one pollen runs. Patches average
/// about a dozen cells, which is the order of what one forager's two loads fill.
const PATCH: f32 = 3.6;

/// A honeycomb row is this much further down the comb than a column is across
/// it: pointy-top hexes sit `1.5` sizes apart by row and `√3` by column.
/// Measuring patches in this space rather than in raw `(x, y)` keeps them
/// round, instead of stretching them out along whichever axis is cheaper.
const ROW_PITCH: f32 = 0.866_025_4;

/// A stable pollen colour for the cell at `(x, y)` on frame `fi`. Cells are
/// grouped into patches so the colour comes in runs — the way a forager packs a
/// load into neighbouring cells — rather than a per-cell speckle. Derived purely
/// from position, so it needs nothing stored per cell and stays stable as the
/// frame redraws.
///
/// The grouping used to be `x / 5` and `y / 3`, which is a patch only in the
/// sense that a chessboard is: quantising each axis independently puts every
/// boundary on a lattice line, so the stores came out as a tiling of identical
/// rectangles with ruled edges running the height and width of the frame. Bee
/// bread does not come in rectangles. Each cell now takes the colour of the
/// nearest of a set of scattered patch centres, which gives blobs that meet
/// along irregular seams — and because the centres are jittered off their
/// lattice, no two patches are the same shape or size.
pub fn hue(from: Option<Source>, fi: usize, x: usize, y: usize) -> (u8, u8, u8) {
    let (i, j) = patch_of(fi, x, y);
    // Hashed apart from the jitter above, or a patch's colour would be tied to
    // which way its centre happened to be nudged.
    let h = mix(fi.wrapping_add(0x9E37_79B9), i, j) >> 7;
    let Some(from) = from else {
        return band(HUES[WEIGHTS[h as usize % WEIGHTS.len()]]);
    };
    // Loads of the same flower are close but not identical — moisture, how
    // hard it was rammed, how long it has sat — so each patch is shaded a
    // little off the species' own colour. Without this a band of one pollen
    // is a flat slab of paint.
    let shade = 0.90 + (h % 1024) as f32 / 1024.0 * 0.20;
    let (r, g, b) = from.hue();
    let f = |c: u8| (c as f32 * shade).clamp(0.0, 255.0) as u8;
    band((f(r), f(g), f(b)))
}

/// Which patch the cell at `(x, y)` belongs to: the lattice coordinates of the
/// nearest scattered patch centre.
fn patch_of(fi: usize, x: usize, y: usize) -> (i32, i32) {
    // Comb space, isotropic and with the odd rows' half-column stagger in it,
    // so a patch follows the honeycomb rather than cutting across it.
    let px = (x as f32 + 0.5 * (y % 2) as f32) / PATCH;
    let py = (y as f32 * ROW_PITCH) / PATCH;

    let (i0, j0) = (px.floor() as i32, py.floor() as i32);
    let mut best = f32::MAX;
    let mut winner = (i0, j0);
    // One centre per lattice square, so only the nine squares around this cell
    // can hold the nearest of them.
    for dj in -1..=1 {
        for di in -1..=1 {
            let (i, j) = (i0 + di, j0 + dj);
            let h = mix(fi, i, j);
            // Nudged up to about four-tenths of a square off centre: enough
            // that no edge is straight, not so much that patches collapse.
            let off = |bits: u32| ((bits & 0xFFFF) as f32 / 65_535.0 - 0.5) * 0.8;
            let cx = i as f32 + 0.5 + off(h);
            let cy = j as f32 + 0.5 + off(h >> 16);
            let d = (cx - px).hypot(cy - py);
            if d < best {
                best = d;
                winner = (i, j);
            }
        }
    }
    winner
}

/// A well-scrambled hash of a frame index and a lattice square.
fn mix(fi: usize, i: i32, j: i32) -> u32 {
    let mut h = (fi as u32).wrapping_mul(0x9E37_79B9)
        ^ (i as u32).wrapping_mul(0x85EB_CA6B)
        ^ (j as u32).wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2545_F491);
    h ^ (h >> 13)
}

/// The same hue once the cell has been cured into bee bread.
///
/// Curing is visible: the lactic ferment dulls the pollen's own colour and the
/// house bees glaze the packed cell with a little honey before sealing it, so a
/// cured cell is darker, browner and wetter-looking than the bright raw load
/// rammed in next to it. Shared by both front-ends so a frame reads the same in
/// either.
///
/// It darkens harder than it used to (0.54 of the raw colour rather than
/// 0.74), because at the old strength a cured cell and the raw load beside it
/// were about three ΔE apart — within the range where two colours read as the
/// same one — and the whole point of drawing them differently is that the
/// player can see which of the colony's pollen has been processed. The floor
/// underneath stops the darkest pollens curing into something indisting-
/// uishable from old brood comb: bee bread is dull, but it is never black.
pub fn cured((r, g, b): (u8, u8, u8)) -> (u8, u8, u8) {
    let mix = |c: u8, toward: f32| {
        let c = c as f32 * 0.54 + toward * 0.10;
        c.clamp(0.0, 255.0) as u8
    };
    let out = (mix(r, 118.0), mix(g, 70.0), mix(b, 30.0));
    // Lift, never darken: the ferment can only take a load further from white.
    let y = crate::comb_palette::luma(out);
    if y >= CURED_FLOOR {
        return out;
    }
    let t = (CURED_FLOOR - y) / (255.0 - y);
    let f = |x: u8| (x as f32 + (255.0 - x as f32) * t).clamp(0.0, 255.0) as u8;
    (f(out.0), f(out.1), f(out.2))
}

/// How dark bee bread is allowed to get, as Rec. 601 luma. Below this the
/// darker pollens cure into the colour of old brood comb and a cell of them
/// stops reading as stores at all.
///
/// It sits below the stored band's own floor ([`BAND_LO`]) on purpose: curing
/// *must* be able to darken a load visibly — that is the whole signal — so the
/// floor is only there to stop the slate-dark pollens running off the bottom
/// into the colour of the comb. The value is the lowest that still clears old
/// brood comb by the margin [`crate::comb_palette`] asserts.
const CURED_FLOOR: f32 = 60.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_species_has_its_own_pollen_colour_and_its_own_code() {
        // A frame is a record of what the colony worked, so two plants must
        // never read as the same band, and a code must never be reused — comb
        // stored in an old save would be repainted as a different plant.
        let mut seen: Vec<((u8, u8, u8), Species)> = Vec::new();
        let mut codes: Vec<(u8, Species)> = Vec::new();
        for &sp in Species::ALL.iter() {
            let hue = species_hue(sp);
            if let Some(&(_, other)) = seen.iter().find(|(h, _)| *h == hue) {
                panic!("{sp:?} and {other:?} share a pollen colour");
            }
            seen.push((hue, sp));
            let code = Source::Flower(sp).code();
            assert_ne!(code, 0, "0 means unknown comb");
            if let Some(&(_, other)) = codes.iter().find(|(c, _)| *c == code) {
                panic!("{sp:?} and {other:?} share code {code}");
            }
            codes.push((code, sp));
            assert_eq!(Source::from_code(code), Some(Source::Flower(sp)));
        }
        assert_eq!(Source::from_code(Source::Patty.code()), Some(Source::Patty));
    }

    #[test]
    fn the_pollen_codes_the_old_saves_used_still_mean_what_they_did() {
        // Codes 1..=12 were written into players' comb before the ten species
        // this package adds existed. The new ones had to be appended, never
        // interleaved.
        assert_eq!(Source::from_code(1), Some(Source::Patty));
        assert_eq!(
            Source::from_code(2),
            Some(Source::Flower(Species::Leatherwood))
        );
        assert_eq!(Source::from_code(6), Some(Source::Flower(Species::Wattle)));
        assert_eq!(Source::from_code(12), Some(Source::Flower(Species::Tulip)));
    }

    #[test]
    fn the_pollen_colours_that_surprise_people_are_the_real_ones() {
        // These are the ones a beekeeper would notice if they were wrong.
        // Clover pollen is brown, not white.
        let (r, g, b) = species_hue(Species::WhiteClover);
        assert!(r > g && g > b, "clover pollen is brown");
        // Opium poppy is grey. It used to be near-black here, cited in the
        // review to a "Reiter 1947" that could not be traced; the standard
        // reference (Hodges 1952) describes these loads as grey.
        let (r, g, b) = species_hue(Species::Poppy);
        assert!(
            r > 100 && (r as i32 - g as i32).abs() < 20 && (r as i32 - b as i32).abs() < 20,
            "poppy pollen is grey, not black ({r}, {g}, {b})"
        );
        // Apple is a pale yellow-white, not the olive it used to be.
        let (r, g, b) = species_hue(Species::AppleBlossom);
        assert!(r > 220 && g > 210 && b < r, "apple pollen is pale yellow");
        // The eucalypts all band as greenish cream to gold.
        for sp in [
            Species::BlueGum,
            Species::WhiteGum,
            Species::BlackGum,
            Species::Stringybark,
        ] {
            let (r, g, b) = species_hue(sp);
            assert!(r > 200 && g > 180 && b < 140, "{sp:?} should band as gold");
        }
    }

    /// The tests below all pass `None`, which is the positional fallback used
    /// for comb whose history is not recorded. That fallback still has to look
    /// like stores rather than like a tiling.
    ///
    /// Where one patch gives way to the next, along a row.
    fn seams(fi: usize, y: usize) -> Vec<usize> {
        (1..40)
            .filter(|&x| hue(None, fi, x, y) != hue(None, fi, x - 1, y))
            .collect()
    }

    #[test]
    fn neighbours_share_a_patch() {
        // A forager empties one load into a run of adjacent cells, so colour
        // must come in patches rather than per-cell speckle: a cell agrees with
        // the one beside it far more often than not.
        let (mut same, mut total) = (0, 0);
        for y in 0..14 {
            for x in 1..40 {
                if hue(None, 0, x, y) == hue(None, 0, x - 1, y) {
                    same += 1;
                }
                total += 1;
            }
        }
        assert!(
            same as f32 / total as f32 > 0.6,
            "pollen is speckled, not patchy: {same} of {total} neighbours agree"
        );
    }

    #[test]
    fn patches_do_not_line_up_into_rectangles() {
        // Patches used to be `x / 5` by `y / 3`. Quantising each axis on its own
        // tiles the frame with identical rectangles: the colour changed at the
        // same columns on *every* row, ruling straight lines the full height of
        // the comb, and the whole frame read as a chessboard rather than as
        // stores. Bee bread meets along irregular seams, so where one patch
        // gives way to the next has to move about from row to row.
        let rows: std::collections::HashSet<Vec<usize>> = (0..14).map(|y| seams(0, y)).collect();
        assert!(
            rows.len() >= 10,
            "patch seams are ruled straight down the frame: only {} distinct rows",
            rows.len()
        );
    }

    #[test]
    fn curing_darkens_the_hue() {
        for h in HUES {
            let c = cured(h);
            let sum = |(r, g, b): (u8, u8, u8)| r as u32 + g as u32 + b as u32;
            assert!(sum(c) < sum(h), "cured {h:?} should be darker, got {c:?}");
        }
    }

    #[test]
    fn patches_differ_across_the_frame() {
        // ...but the frame as a whole must not end up one colour.
        let mut seen = std::collections::HashSet::new();
        for y in (0..14).step_by(2) {
            for x in (0..40).step_by(3) {
                seen.insert(hue(None, 0, x, y));
            }
        }
        assert!(seen.len() >= 4, "pollen frame is too uniform: {seen:?}");
    }
}
