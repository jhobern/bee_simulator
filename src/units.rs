//! How quantities are *written down* for the player, in the units a beekeeper
//! actually uses.
//!
//! The division of labour with [`crate::sim::scale`] is deliberate:
//!
//! * `sim::scale` owns the **exchange rates** — how many grams a store unit is
//!   worth, how many real bees an agent stands for, how many real cells fit on
//!   a deep frame. It is the simulation's own vocabulary, and the calibration
//!   targets speak it too.
//! * `units` owns the **phrasing** — grams or kilograms, thousands separators,
//!   "3½ frames of bees", the `~`/`±` of a projected reading. Nothing here
//!   knows a conversion factor; every one it uses comes from `sim::scale`.
//!
//! Keeping them apart means a later scale change (L1, L2) moves one constant in
//! `sim::scale` and every readout in both front-ends follows, and that the
//! wording can be tuned without touching anything the simulation depends on.
//!
//! Why these units and not the raw numbers: a beekeeper weighs a hive in
//! kilograms, counts brood and bees in frames ("three and a half frames of
//! brood"), and never thinks in store units at all. The abstract "u" also hid
//! whether the simulation was realistic — "180 u of honey" could be any amount,
//! where "150 g" is immediately either right or absurd.

use crate::sim::scale;

/// The "about" sign used in front of a rounded figure.
const APPROX: char = '\u{2248}';

/// An integer with thousands separators — "23,000" rather than "23000".
/// Colony figures run to five digits, which are hard to read unseparated.
pub fn grouped(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A mass in grams, written the way a beekeeper would say it: grams up to a
/// kilogram, kilograms above that, and a bare "0 g" for nothing at all.
///
/// The thresholds are about how the figure reads, not about precision: 850 g of
/// syrup and 12.4 kg of honey are both one glance, where "850 g" and "12400 g"
/// are not.
pub fn fmt_mass_g(g: f32) -> String {
    let g = if g.is_finite() { g } else { 0.0 };
    if g.abs() < 0.5 {
        return "0 g".to_string();
    }
    if g.abs() < 1000.0 {
        let whole = g.round() as i64;
        // 999.6 g must not print as "1000 g": round first, then pick the unit.
        if whole.abs() < 1000 {
            return format!("{whole} g");
        }
    }
    if g.abs() < 100_000.0 {
        format!("{:.1} kg", g / 1000.0)
    } else {
        // Past 100 kg the tenth of a kilogram is noise on a readout.
        format!("{} kg", grouped((g / 1000.0).round() as i64))
    }
}

/// Honey, nectar or syrup stores as a mass. All three are stored in the same
/// unit and are nectar at different stages of ripening, so they share a scale.
pub fn honey_mass(units: f32) -> String {
    fmt_mass_g(scale::honey_kg(units) * 1000.0)
}

/// Pollen stores as a mass of bee bread. Pollen packs denser than honey, so it
/// has its own exchange rate (see [`scale::GRAMS_BEEBREAD_PER_POLLEN_UNIT`]).
pub fn pollen_mass(units: f32) -> String {
    fmt_mass_g(scale::pollen_kg(units) * 1000.0)
}

/// Real bees `agents` simulated bees stand for, rounded to a precision the
/// figure deserves and grouped — "2,300", "23,000".
///
/// A colony's population is never known to the bee, and the simulation's agents
/// are a tenth of it anyway, so printing "4,987" would claim a precision that
/// does not exist. Rounded to roughly two significant figures instead.
pub fn bee_count(agents: f32) -> String {
    let n = (agents.max(0.0) * scale::REAL_BEES_PER_AGENT) as f64;
    let step = if n < 1000.0 {
        10.0
    } else if n < 10_000.0 {
        100.0
    } else {
        1000.0
    };
    grouped(((n / step).round() * step) as i64)
}

/// Real bees with the "about" sign and the noun — "≈23,000 bees".
pub fn bees(agents: f32) -> String {
    if agents <= 0.0 {
        return "no bees".to_string();
    }
    format!("{APPROX}{} bees", bee_count(agents))
}

/// A count of frames rounded to the nearest half, written with the vulgar
/// fraction a beekeeper would — "3½", "½", "4".
///
/// Half a frame is the finest division anyone judges by eye, so rounding
/// further would be false precision.
pub fn half_frames(frames: f32) -> String {
    let halves = (frames.max(0.0) * 2.0).round() as i64;
    let whole = halves / 2;
    let rem = halves % 2;
    match (whole, rem) {
        (0, 0) => "0".to_string(),
        (0, _) => "\u{00bd}".to_string(),
        (w, 0) => grouped(w),
        (w, _) => format!("{}\u{00bd}", grouped(w)),
    }
}

/// `frames` as a phrase with the right noun — "½ frame", "3½ frames".
fn frames_phrase(frames: f32) -> String {
    let n = half_frames(frames);
    if frames <= 1.0 {
        format!("{n} frame")
    } else {
        format!("{n} frames")
    }
}

/// How many deep frames `agents` simulated bees would cover, the way a
/// beekeeper counts colony strength. See [`scale::BEES_PER_DEEP_FRAME`].
pub fn frames_of_bees(agents: f32) -> String {
    frames_phrase(scale::frames_of_bees(agents))
}

/// Frames of bees with no noun, for a column that carries the unit in its own
/// heading or suffix — "3½".
pub fn frames_of_bees_short(agents: f32) -> String {
    half_frames(scale::frames_of_bees(agents))
}

/// How many deep frames of comb `cells` simulated cells of brood amount to —
/// "3½ frames of brood" is the phrase a beekeeper's notebook uses.
pub fn frames_of_brood(cells: f32) -> String {
    frames_phrase(cells / scale::SIM_CELLS_PER_DEEP_FRAME)
}

/// Frames of brood with no noun — "2½".
pub fn frames_of_brood_short(cells: f32) -> String {
    half_frames(cells / scale::SIM_CELLS_PER_DEEP_FRAME)
}

/// Stores in kilograms with no unit word, for a column whose suffix carries it
/// — "18.2". Used where a confidence band has to read beside the figure
/// ("~18.2 ±4.1 kg") and repeating "kg" twice would be noise.
pub fn honey_kg_short(units: f32) -> String {
    format!("{:.1}", scale::honey_kg(units))
}

/// Brood cells, counted exactly as the comb holds them — no scaling.
///
/// Brood is the one tally a player can check by eye: the comb view draws one
/// hexagon per simulated cell, so a brood count put through
/// [`scale::REAL_CELLS_PER_SIM_CELL`] reads 12.5× larger than the hexagons
/// anyone can sit and count, and the readout stops being believable. Owner's
/// ruling (2026-10-18): "if we can't simulate more bees then it should show a
/// smaller number. Just multiplying the number by 12.5 doesn't really make the
/// simulation more accurate."
///
/// So this reports the grid's own count. It is deliberately *not* the
/// literature's 30,000–40,000-at-peak scale — closing that gap means
/// simulating more cells (L1 → L2 → L3), not multiplying fewer. Stats keep
/// [`crate::sim::stats`]'s `real_brood_cells` for comparison against published
/// figures, which is a different job from telling the player what is on the
/// comb.
///
/// Masses are untouched: a frame of honey weighs what it weighs whatever the
/// grid, so stores stay in real units. Only countable things are counted.
pub fn brood_cells(cells: f32) -> String {
    grouped(cells.max(0.0).round() as i64)
}

/// Real comb cells `cells` simulated cells stand for, grouped. Used for the
/// comb build-out figures, which are an estimate of wax drawn rather than
/// something the player counts one by one; see [`brood_cells`] for why brood
/// does not go through here.
pub fn real_cells(cells: f32) -> String {
    grouped((cells.max(0.0) * scale::REAL_CELLS_PER_SIM_CELL).round() as i64)
}

/// A temperature, to the degree. Bees hold the brood nest to about 35 °C and
/// the tenth of a degree is below anything the player can act on.
pub fn fmt_temp_c(c: f32) -> String {
    format!("{:.0}\u{00b0}C", c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::interior::{CELL_UNITS, FRAME_COLS, FRAME_ROWS};

    /// The headline conversion: a deep frame packed with capped honey has to
    /// read as the 2.5–3.5 kg a real one weighs out at. If this drifts, every
    /// kilogram in both front-ends is wrong.
    #[test]
    fn a_full_deep_frame_of_honey_reads_as_about_three_kilos() {
        let units = FRAME_COLS as f32 * FRAME_ROWS as f32 * CELL_UNITS;
        let kg = scale::honey_kg(units);
        assert!((2.6..=3.0).contains(&kg), "{kg} kg");
        assert_eq!(honey_mass(units), "2.8 kg");
    }

    /// A frame of bees is the unit colony strength is judged in; 240 agents is
    /// [`scale::AGENTS_PER_DEEP_FRAME`] and must read as exactly one frame.
    #[test]
    fn two_hundred_and_forty_agents_is_one_frame_of_bees() {
        assert_eq!(frames_of_bees(240.0), "1 frame");
        assert_eq!(frames_of_bees(120.0), "\u{00bd} frame");
        assert_eq!(frames_of_bees(840.0), "3\u{00bd} frames");
    }

    /// The starter colony is the number a reviewer spot-checks: 500 agents is
    /// 5,000 bees, a touch over two frames.
    #[test]
    fn the_starter_colony_reads_plausibly() {
        assert_eq!(bees(500.0), "\u{2248}5,000 bees");
        assert_eq!(frames_of_bees(500.0), "2 frames");
    }

    #[test]
    fn nothing_reads_as_zero_grams() {
        assert_eq!(fmt_mass_g(0.0), "0 g");
        assert_eq!(honey_mass(0.0), "0 g");
        assert_eq!(pollen_mass(0.0), "0 g");
        assert_eq!(bees(0.0), "no bees");
        assert_eq!(half_frames(0.0), "0");
    }

    #[test]
    fn masses_switch_to_kilograms_at_a_kilogram() {
        assert_eq!(fmt_mass_g(850.0), "850 g");
        assert_eq!(fmt_mass_g(999.6), "1.0 kg");
        assert_eq!(fmt_mass_g(12_400.0), "12.4 kg");
        assert_eq!(fmt_mass_g(250_000.0), "250 kg");
    }

    /// A packed pollen cell is 0.2–0.3 g of bee bread, so a sim cell of it
    /// (12.5 real cells) should land near 3 g.
    #[test]
    fn a_sim_cell_of_bee_bread_weighs_about_three_grams() {
        let kg = scale::pollen_kg(crate::sim::interior::POLLEN_CELL_UNITS);
        assert!((0.0025..=0.0040).contains(&kg), "{kg} kg");
    }

    #[test]
    fn thousands_are_separated() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(23_456), "23,456");
        assert_eq!(grouped(-1_234_567), "-1,234,567");
    }

    #[test]
    fn bee_counts_round_to_a_precision_they_deserve() {
        assert_eq!(bee_count(23.0), "230");
        assert_eq!(bee_count(234.0), "2,300");
        assert_eq!(bee_count(2_345.0), "23,000");
    }

    /// One full frame of sim cells of brood is one frame of brood, and the
    /// comb build-out figures still come out on the literature's scale.
    #[test]
    fn brood_reads_in_frames_and_real_cells() {
        let frame = scale::SIM_CELLS_PER_DEEP_FRAME;
        assert_eq!(frames_of_brood(frame), "1 frame");
        assert_eq!(frames_of_brood(frame * 2.5), "2\u{00bd} frames");
        assert_eq!(real_cells(frame), "7,000");
    }

    /// The brood readout counts the hexagons the comb actually draws, so a
    /// player who sits and counts them gets the number the panel shows.
    #[test]
    fn brood_cells_are_the_cells_the_comb_draws() {
        let frame = scale::SIM_CELLS_PER_DEEP_FRAME;
        assert_eq!(brood_cells(frame), "560");
        assert_ne!(brood_cells(frame), real_cells(frame));
        // The hive that prompted this: 284 eggs + 4 larvae + 341 capped, shown
        // as 7,862 before the multiplier came off.
        assert_eq!(brood_cells(629.0), "629");
        assert_eq!(brood_cells(-5.0), "0");
    }

    #[test]
    fn temperatures_are_whole_degrees() {
        assert_eq!(fmt_temp_c(34.6), "35\u{00b0}C");
        assert_eq!(fmt_temp_c(-6.2), "-6\u{00b0}C");
    }
}
