//! One colour per *kind* of thing a comb cell can hold, and the words for it.
//!
//! A frame is read, not admired. The player is asking questions off it — how
//! much sealed honey is there, where is the brood nest, has that pollen been
//! cured, is the colony still on the feeder — and every one of those is a
//! question about which *class* a patch of cells belongs to. So the classes
//! have to be told apart on sight, and the ones that mean opposite things
//! (open nectar against sealed honey; raw pollen against bee bread; fed syrup
//! against the colony's own crop) have to be told apart *reliably*.
//!
//! Three rules follow, and the tests at the bottom of this file hold the
//! palette to them:
//!
//! 1. **No pair of classes is separated by hue alone.** Roughly one man in
//!    twelve has some form of red-green colour blindness, and a palette of
//!    warm golds and ambers — which is what a hive honestly is — collapses
//!    into one colour for him. Every pair is therefore also separated in
//!    lightness, which survives every form of colour blindness there is.
//! 2. **Classes are spaced by at least ΔE2000 10** as seen normally, and by
//!    at least **6** as seen by a protanope or a deuteranope. Ten is about
//!    where two colours stop being arguable as shades of one another at the
//!    size of a comb cell; six is about where a difference is still visible
//!    but no longer comfortable, which is the most that can be had from a
//!    palette this warm without painting the hive in primaries.
//! 3. **Where colour cannot carry it, texture does.** Empty comb sweeps the
//!    whole warm range as it stains, so a pollen cell and the wax around it
//!    cannot always be ten apart on colour. They are never confusable in
//!    practice because an empty cell is a *hole* — a sunken, shadowed floor
//!    inside a lit rim — and a full one is a flat, packed, glinting surface
//!    flush with the wall. The graphical front-end draws that difference; the
//!    terminal has the cell's glyph for it.
//!
//! The table lives here, above either front-end, for the same reason the
//! pollen table does: the terminal and the graphical views must not drift
//! apart, and a legend is worthless if it is painted in colours the comb is
//! not.

/// A plain 8-bit sRGB triple. Deliberately not `egui::Color32` or
/// `ratatui::Color`: this module sits above both front-ends and neither gets
/// to own the palette.
pub type Rgb = (u8, u8, u8);

/// Fresh comb, drawn this season: pale gold.
///
/// Every colour in this table is kept deliberately below the brightness and
/// the chroma of a bee. The comb is a *surface*, and what the player is
/// watching is what the colony is doing on it; if the wax is as light and as
/// warm as the bees standing on it then the bees vanish into it.
pub const WAX_NEW: Rgb = (196, 166, 112);

/// Comb that has raised brood for years. Every grub that pupates in a cell
/// leaves its cocoon behind in it, so brood comb darkens from gold through
/// tobacco to very nearly black, while comb that has only ever held honey
/// stays pale.
///
/// Greyer and a little lighter than it was. Old comb used to be a deep warm
/// brown, which is a fair description of the material but put it within three
/// ΔE of cured bee bread — so the frames where the two sit side by side, which
/// is every brood frame, were exactly the frames where neither could be read.
/// Real old comb has had the gold scoured out of it by a decade of feet and
/// propolis, and goes grey-brown on its way to black; drawing it that way is
/// both truer and three times the separation.
pub const WAX_OLD: Rgb = (92, 82, 74);

/// Undrawn foundation: dark, waxed sheet with the hex pattern merely embossed.
pub const FOUNDATION: Rgb = (54, 44, 32);

/// Ripe honey.
///
/// Lifted well clear of the comb it sits in. Honey used to be drawn at the
/// lightness of mid-stained wax, which meant a frame of it could only be
/// picked out by hue — and a protanope cannot pick it out by hue.
pub const HONEY: Rgb = (248, 168, 60);

/// The wax capping over sealed honey, at its driest and whitest.
///
/// Kept clearly paler and less yellow than [`WAX_NEW`], because the one
/// judgement this view exists to support is "is this frame worth taking", and
/// that is answered by how much of it is sealed.
pub const CAPPING: Rgb = (241, 233, 186);

/// Fresh nectar: thin, wet and dark.
///
/// It used to be drawn *paler* than ripe honey, on the grounds that nectar is
/// thinner — which got the physics right and the picture wrong. A cell of
/// fresh nectar is a deep wet russet: it is sixty per cent water, so it lies
/// in the cell as a dark pool rather than filling it with light the way
/// ripened honey does, and it is the darkness that says "this is not finished
/// yet". That also puts a proper lightness step between it and the gold of
/// ripe honey beside it, which is the distinction the view most has to carry.
pub const NECTAR: Rgb = (186, 112, 56);

/// Fed sugar syrup: water-clear and colourless, so it never reads as the
/// colony's own crop. The one cold colour on the frame, and cold on purpose:
/// nothing a bee brought home is blue.
pub const SYRUP: Rgb = (163, 198, 209);

/// An egg, and the glistening pearl-white of a young larva.
pub const BROOD_WHITE: Rgb = (246, 243, 230);

/// The colour a brood capping is tinted toward: a dry, pinkish biscuit.
///
/// A brood capping is not a material of its own. The bees spin it out of the
/// wax to hand, mixed with pollen and left porous so the pupa underneath can
/// breathe, which is why it is matte, dusty and always *lighter* than the comb
/// it is set into — never the other way about.
pub const BROOD_BISCUIT: Rgb = (240, 200, 178);

/// How far a brood capping is pulled from the comb's own colour toward
/// [`BROOD_BISCUIT`].
///
/// Enough that the capping is a clear step lighter than its own cell wall at
/// every stain — a slab of sealed brood has to read as a slab — and not so far
/// that it stops belonging to the comb it is spun from. Keeping it a *tint of
/// the wax* rather than a constant is what makes sealed brood in a black old
/// frame look like sealed brood in a black old frame.
pub const BROOD_CAP_TINT: f32 = 0.62;

/// Rec. 601 luma: the cheap standard weighting of how bright a colour looks.
/// Not a substitute for CIE L\* — it is used where a rough lightness ordering
/// is wanted and a colour space would be a sledgehammer.
pub fn luma((r, g, b): Rgb) -> f32 {
    0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32
}

/// One channel of [`lerp`], split out so the blend can be `const` — closures
/// cannot be called in a const context and the legend's swatches are consts.
const fn chan(x: u8, y: u8, t: f32) -> u8 {
    let v = x as f32 + (y as f32 - x as f32) * t;
    if v < 0.0 {
        0
    } else if v > 255.0 {
        255
    } else {
        v as u8
    }
}

/// Blend two colours, `t` of the way from `a` to `b`.
pub const fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = if t < 0.0 {
        0.0
    } else if t > 1.0 {
        1.0
    } else {
        t
    };
    (chan(a.0, b.0, t), chan(a.1, b.1, t), chan(a.2, b.2, t))
}

/// The wax colour of comb at a given stain, 0 for comb drawn this week and 1
/// for black old brood comb.
pub const fn wax(stain: f32) -> Rgb {
    lerp(WAX_NEW, WAX_OLD, stain)
}

/// The capping over a sealed brood cell in comb of the given stain.
///
/// Note what is *not* an argument: the age of the pupa underneath. The old
/// drawing darkened the capping as she developed, which looks like a thoughtful
/// detail and is in fact a bug — it put a continuous ramp of colour across a
/// patch of sealed brood, so the one thing the capping's colour could have told
/// the player (how old this comb is) was drowned by a thing it cannot tell them
/// (how old the pupa is, which is invisible under an opaque lid, and which they
/// have no use for cell by cell anyway).
pub const fn brood_capping(stain: f32) -> Rgb {
    lerp(wax(stain), BROOD_BISCUIT, BROOD_CAP_TINT)
}

/// The stain the legend and the frame strips paint "comb" at: a frame a couple
/// of seasons old, which is what most of a working hive is.
pub const LEGEND_STAIN: f32 = 0.45;

/// Drawn comb as the key and the frame strips paint it.
pub const COMB_LEGEND: Rgb = wax(LEGEND_STAIN);
/// A brood capping as the key and the frame strips paint it.
pub const BROOD_CAP_LEGEND: Rgb = brood_capping(LEGEND_STAIN);

/// A kind of comb cell, as the player reads one.
///
/// Coarser than [`crate::sim::interior::Cell`] on purpose: eggs and larvae are
/// one entry ("open brood"), because that is one thing to look for on a frame
/// and because telling a three-day egg from a three-day grub is a job for the
/// cell's shape, not its colour.
///
/// Drone brood and queen cells are not here yet — they are drawn as ordinary
/// capped brood until the simulation tells them apart. When they arrive they
/// want entries of their own, and the spacing tests below will hold them to the
/// same rule as everything else.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CellClass {
    Bare,
    Comb,
    Nectar,
    Honey,
    CappedHoney,
    Syrup,
    Pollen,
    BeeBread,
    OpenBrood,
    CappedBrood,
}

/// Every class, in the order the key lists them: the wax first, then the
/// stores as they ripen, then the brood as it develops.
pub const ALL_CLASSES: [CellClass; 10] = [
    CellClass::Bare,
    CellClass::Comb,
    CellClass::Nectar,
    CellClass::Honey,
    CellClass::CappedHoney,
    CellClass::Syrup,
    CellClass::Pollen,
    CellClass::BeeBread,
    CellClass::OpenBrood,
    CellClass::CappedBrood,
];

impl CellClass {
    /// Which class a cell belongs to.
    pub fn of(cell: crate::sim::interior::Cell) -> Self {
        use crate::sim::interior::Cell;
        match cell {
            Cell::Bare => CellClass::Bare,
            Cell::Comb => CellClass::Comb,
            Cell::Nectar(_) => CellClass::Nectar,
            Cell::Honey(_) => CellClass::Honey,
            Cell::CappedHoney(_) => CellClass::CappedHoney,
            Cell::Syrup(_) => CellClass::Syrup,
            Cell::Pollen(_) => CellClass::Pollen,
            Cell::BeeBread(_) => CellClass::BeeBread,
            Cell::Egg { .. } | Cell::Larva { .. } => CellClass::OpenBrood,
            Cell::Capped { .. } => CellClass::CappedBrood,
        }
    }

    /// The colour the key paints this class, and the colour the frame strips
    /// down the side of the stack are built from — so a band on a strip and a
    /// line in the key are the same colour, and both are a colour the comb
    /// itself shows.
    pub fn swatch(self) -> Rgb {
        match self {
            CellClass::Bare => FOUNDATION,
            CellClass::Comb => COMB_LEGEND,
            CellClass::Nectar => NECTAR,
            CellClass::Honey => HONEY,
            CellClass::CappedHoney => CAPPING,
            CellClass::Syrup => SYRUP,
            CellClass::Pollen => crate::pollen::legend_swatch(),
            CellClass::BeeBread => crate::pollen::cured(crate::pollen::legend_swatch()),
            CellClass::OpenBrood => BROOD_WHITE,
            CellClass::CappedBrood => BROOD_CAP_LEGEND,
        }
    }

    /// What the key calls this class.
    pub fn label(self) -> &'static str {
        match self {
            CellClass::Bare => "bare foundation",
            CellClass::Comb => "drawn comb",
            CellClass::Nectar => "open nectar",
            CellClass::Honey => "ripe honey",
            CellClass::CappedHoney => "capped honey",
            CellClass::Syrup => "fed syrup",
            CellClass::Pollen => "raw pollen",
            CellClass::BeeBread => "bee bread",
            CellClass::OpenBrood => "eggs & larvae",
            CellClass::CappedBrood => "capped brood",
        }
    }

    /// One line of explanation, for the key and for a tooltip: what the player
    /// is actually looking at when they see this.
    pub fn note(self) -> &'static str {
        match self {
            CellClass::Bare => "sheet not yet drawn out",
            CellClass::Comb => "empty, darkening with every brood cycle",
            CellClass::Nectar => "wet and unripe — still losing water",
            CellClass::Honey => "ripened, not yet sealed",
            CellClass::CappedHoney => "sealed under wax: this is the crop",
            CellClass::Syrup => "fed sugar, not the colony's own",
            CellClass::Pollen => "rammed in loose, colour of the flower",
            CellClass::BeeBread => "cured and glazed: brood food",
            CellClass::OpenBrood => "pearl white, uncovered",
            CellClass::CappedBrood => "porous biscuit dome over a pupa",
        }
    }
}

/// The bands of a frame-composition strip: how many cells of each class the
/// frame holds, in the order they are drawn from the top of the strip down.
///
/// That order is the frame itself. Bees store honey in an arch over the brood
/// and work it up into the corners, keep pollen in a band between the two, and
/// raise brood in the middle and bottom of the comb — so a strip built
/// downward from the sealed honey is a sketch of the frame the player would
/// lift out.
///
/// It lives here, with the colours, because both front-ends draw this strip and
/// they must draw it the same way round, out of the same table. The terminal's
/// copy stacked it upward from honey — drawing every frame upside down — and
/// painted it from a private set of colours, which is where the review measured
/// nectar and pollen 1.6 ΔE apart for a protanope.
///
/// Syrup is counted: a colony fed through a dearth can hold most of a frame in
/// it, and leaving it out made a frame you had just fed look as bare as one
/// that was starving. Capped honey is its own band and is never also counted as
/// open honey.
pub fn strip_bands(f: &crate::sim::interior::Frame) -> [(usize, CellClass); 8] {
    [
        (f.count(|c| c.is_capped_honey()), CellClass::CappedHoney),
        (
            f.count(|c| c.is_honey() && !c.is_capped_honey()),
            CellClass::Honey,
        ),
        (f.count(|c| c.is_syrup()), CellClass::Syrup),
        (f.count(|c| c.is_nectar()), CellClass::Nectar),
        (f.count(|c| c.is_bee_bread()), CellClass::BeeBread),
        (f.count(|c| c.is_pollen()), CellClass::Pollen),
        (f.count(|c| c.is_brood()), CellClass::CappedBrood),
        (f.count(|c| c.is_comb()), CellClass::Comb),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pollen::{ALL_SPECIES, Source, cured, species_hue};
    use crate::sim::flora::Species;

    /// Classes the player must never confuse, measured as they are painted in
    /// the key and on the frame strips.
    ///
    /// Ten ΔE2000 normally, six under red-green colour blindness. This is the
    /// whole point of the palette and it is checked over every pair, not just
    /// the pairs somebody thought of.
    #[test]
    fn classes_are_spaced_for_colour_blind_players() {
        use crate::cielab::{Cvd, delta_e, delta_e_cvd};
        for (i, a) in ALL_CLASSES.iter().enumerate() {
            for b in &ALL_CLASSES[i + 1..] {
                let (x, y) = (a.swatch(), b.swatch());
                let d = delta_e(x, y);
                assert!(
                    d >= 10.0,
                    "{} vs {} only {d:.1} apart",
                    a.label(),
                    b.label()
                );
                for cvd in [Cvd::Protanopia, Cvd::Deuteranopia] {
                    let d = delta_e_cvd(x, y, cvd);
                    assert!(
                        d >= 6.0,
                        "{} vs {} only {d:.1} apart as {cvd:?}",
                        a.label(),
                        b.label()
                    );
                }
            }
        }
    }

    /// Every class has its own name and its own line of explanation, so a key
    /// built off this table can never show two rows reading the same.
    #[test]
    fn every_class_is_named_once() {
        let mut seen: Vec<&str> = Vec::new();
        for c in ALL_CLASSES {
            assert!(!c.label().is_empty() && !c.note().is_empty());
            assert!(!seen.contains(&c.label()), "duplicate label {}", c.label());
            seen.push(c.label());
        }
    }

    /// The three pairs the code review measured as unreadable, by name, so a
    /// later change that undoes any one of them is caught where it happened.
    ///
    /// The review's figures were 3.8, 3.2 and 5.0.
    #[test]
    fn the_pairs_the_review_measured_are_fixed() {
        use crate::cielab::delta_e;
        let clover = species_hue(Species::WhiteClover);
        let bluegum = species_hue(Species::BlueGum);
        let stored = |h| crate::pollen::band(h);

        // Capped brood against a raw clover-pollen cell beside it.
        let d = delta_e(brood_capping(LEGEND_STAIN), stored(clover));
        assert!(d >= 10.0, "capped brood vs raw clover pollen {d:.1}");
        // Cured clover bee bread against the old comb it is packed into.
        let d = delta_e(cured(stored(clover)), wax(1.0));
        assert!(d >= 6.0, "cured clover vs old comb {d:.1}");
        // Open nectar against a cell of blue-gum pollen.
        let d = delta_e(NECTAR, stored(bluegum));
        assert!(d >= 10.0, "nectar vs blue gum pollen {d:.1}");
    }

    /// No *species* of stored pollen, raw or cured, may land on a class that
    /// is not pollen — the band exists to guarantee that, and a new flower
    /// added to the table has to respect it.
    ///
    /// Six rather than ten: pollen is a dozen colours and the other classes
    /// are eight, and the slack is taken up by the fact that a pollen cell is
    /// drawn packed and granular while the things it could be confused with
    /// are drawn liquid, domed or hollow.
    #[test]
    fn no_species_lands_on_another_class() {
        use crate::cielab::delta_e;
        for s in ALL_SPECIES {
            let raw = crate::pollen::band(species_hue(s));
            let bread = cured(raw);
            for c in ALL_CLASSES {
                if matches!(c, CellClass::Pollen | CellClass::BeeBread | CellClass::Comb) {
                    continue;
                }
                let d = delta_e(raw, c.swatch());
                assert!(d >= 6.0, "{s:?} pollen vs {} only {d:.1}", c.label());
                let d = delta_e(bread, c.swatch());
                assert!(d >= 6.0, "{s:?} bee bread vs {} only {d:.1}", c.label());
            }
            // Raw and cured are the same pollen; the player still has to see
            // which cells have been processed.
            let d = delta_e(raw, bread);
            assert!(d >= 10.0, "{s:?} raw vs cured only {d:.1}");
        }
        // The bought substitute is not pollen and must not pass for it.
        let patty = crate::pollen::band(Source::Patty.hue());
        for s in ALL_SPECIES {
            let d = delta_e(patty, crate::pollen::band(species_hue(s)));
            assert!(d >= 6.0, "patty vs {s:?} only {d:.1}");
        }
    }

    /// A brood capping is a step lighter than the cell wall it is set into, at
    /// every age of comb — so a slab of sealed brood reads as a slab whether
    /// it is in a first-season frame or a black one.
    #[test]
    fn brood_cappings_stand_out_from_their_own_comb() {
        use crate::cielab::{Cvd, delta_e, delta_e_cvd};
        for i in 0..=10 {
            let stain = i as f32 / 10.0;
            let (cap, comb) = (brood_capping(stain), wax(stain));
            let d = delta_e(cap, comb);
            assert!(d >= 8.0, "capping vs comb at stain {stain}: {d:.1}");
            let d = delta_e_cvd(cap, comb, Cvd::Deuteranopia);
            assert!(
                d >= 6.0,
                "capping vs comb at stain {stain} as deutan: {d:.1}"
            );
            assert!(
                luma(cap) > luma(comb),
                "capping must be lighter than its comb at stain {stain}"
            );
        }
        // And the capping still carries the comb's own history, which is the
        // thing it is allowed to say.
        let d = delta_e(brood_capping(0.0), brood_capping(1.0));
        assert!(d >= 10.0, "new vs old brood capping only {d:.1}");
    }
}
