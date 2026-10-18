//! The bridge between the simulation's abstract units and the real world.
//!
//! The simulation is deliberately coarser than a real colony: a `Frame` is one
//! [`FRAME_COLS`]×[`FRAME_ROWS`] grid standing for *both faces* of a Langstroth
//! full-depth frame, a bee agent stands for a handful of real bees, and a game
//! day stands for about a week. Every one of those abstractions has an exchange
//! rate with reality, and until now those rates lived only in scattered comments
//! and in the heads of whoever tuned a constant.
//!
//! This module is their single home. Nothing here changes behaviour: it is the
//! vocabulary the display code (G4), the calibration targets
//! (`crate::sim::calibration`) and the later scale-up work (L1, L2) all speak,
//! so that "180 units of honey" can be stated — once, consistently — as "about
//! 150 g".
//!
//! **Sourcing.** Each constant carries its derivation. Where a figure comes from
//! a paper I have been able to verify, the paper is named in full. Where it is a
//! practitioner's rule of thumb, or a figure taken from the project's review
//! report that I could not trace to a primary source, it says so explicitly
//! rather than borrowing authority it does not have.

use crate::sim::interior::{CELL_UNITS, FRAME_COLS, FRAME_ROWS, POLLEN_CELL_UNITS};
use crate::sim::time::{DAYS_PER_YEAR, TICKS_PER_DAY};

// --- Time ------------------------------------------------------------------

/// Days in a real (Gregorian mean) year. 365.2425 rounded the way an almanac
/// does; the quarter-day is what makes the game year 7.61 rather than 7.6 real
/// days wide, which matters once a target is stated in kilograms per year.
pub const REAL_DAYS_PER_YEAR: f32 = 365.25;

/// Real days each game-day stands for (≈ 7.61).
///
/// The calendar packs a whole year — twelve months of
/// [`crate::sim::time::DAYS_PER_MONTH`] — into [`DAYS_PER_YEAR`] game-days, so
/// one game-day is a real week and a half. Every biological duration in the
/// simulation is stated in real days and converted through here (S2), so the
/// calendar and the bees keep the same time.
pub const REAL_DAYS_PER_GAME_DAY: f32 = REAL_DAYS_PER_YEAR / DAYS_PER_YEAR as f32;

/// Ticks that pass while one real day goes by (≈ 262.8).
///
/// The conversion every biological duration should be written in: a 21-day
/// worker development is `real_days(21.0)` ticks, not a hand-picked round
/// number. (The review report rounds this to "about 286 ticks" by treating a
/// game-day as 7 real days; 7.61 is the calendar's own figure, so that is what
/// is used here.)
pub const TICKS_PER_REAL_DAY: f32 = TICKS_PER_DAY as f32 / REAL_DAYS_PER_GAME_DAY;

/// Ticks in `days` real days — the unit every brood stage, lifespan and
/// cooldown in the simulation ought to be derived from.
pub fn real_days(days: f32) -> u64 {
    (days * TICKS_PER_REAL_DAY).round().max(0.0) as u64
}

/// The same conversion in a form a `const` item can use, rounded to nearest.
///
/// `f32::round` is not available in a constant, so the brood-stage constants in
/// [`crate::sim::interior`] spell the rounding out. Kept beside [`real_days`]
/// so the two can never drift: the round-trip test below holds them to each
/// other.
pub const fn real_days_const(days: f32) -> u64 {
    (days * TICKS_PER_REAL_DAY + 0.5) as u64
}

/// Real days spanned by `ticks` — the inverse of [`real_days`], for reporting
/// an age or a lifespan in figures that can be checked against a paper.
pub fn ticks_to_real_days(ticks: u64) -> f32 {
    ticks as f32 / TICKS_PER_REAL_DAY
}

/// Game-days in `days` real days, as a fraction. Handy for stating a bloom
/// window or a brood stage in the calendar's own units.
pub fn real_days_to_game_days(days: f32) -> f32 {
    days / REAL_DAYS_PER_GAME_DAY
}

// --- Bees ------------------------------------------------------------------

/// Real worker bees each simulated agent stands for.
///
/// `MAX_POP` is 5,000 agents against a strong colony's ~50,000 workers at the
/// December peak, so one agent ≈ 10 bees. Colony-size figures — a nucleus of
/// 5,000–8,000, a peak of 40,000–60,000, a wintering cluster of 10,000–25,000 —
/// are the standard practitioner ranges quoted in the project's review report
/// (§5) and in general beekeeping texts; I have not traced them to a single
/// primary source, and the peak figure in particular varies widely with race
/// and locality. Winston 1987, *The Biology of the Honey Bee*, ch. 12 describes
/// the same seasonal pattern qualitatively.
pub const REAL_BEES_PER_AGENT: f32 = 10.0;

/// Real bees that fully cover one side of a deep frame's worth of comb, taken
/// as the per-frame occupancy of a Langstroth full-depth frame.
///
/// Source: Burgett, M. & Burikam, I. (1985), "Number of Adult Honey Bees
/// (Hymenoptera: Apidae) Occupying a Comb: A Standard for Estimating Colony
/// Populations", *Journal of Economic Entomology* 78(5): 1154–1156 — verified
/// bibliographic record. Their standard is ~1,200 bees per *side* of a deep
/// comb, i.e. ~2,400 for a frame covered on both faces, which is how a
/// beekeeper counts "frames of bees".
pub const BEES_PER_DEEP_FRAME: f32 = 2_400.0;

/// Agents that a fully covered deep frame represents, given
/// [`REAL_BEES_PER_AGENT`] (240 today). The yardstick for "frames of bees" in
/// the UI and for crowding/swarm thresholds.
pub const AGENTS_PER_DEEP_FRAME: f32 = BEES_PER_DEEP_FRAME / REAL_BEES_PER_AGENT;

/// Agents one emerging simulated brood cell is worth (1.25 today).
///
/// A sim cell stands for [`REAL_CELLS_PER_SIM_CELL`] real cells, so when one
/// of them hatches it is 12.5 real bees walking out, and 12.5 real bees are
/// 1.25 agents. The two abstractions — comb scale and bee scale — are not the
/// same number, and pretending they were (one cell, one agent) is what made
/// the colony's brood and its population describe two different colonies. The
/// emerging fraction is carried between steps rather than rounded away.
pub const AGENTS_PER_BROOD_CELL: f32 = REAL_CELLS_PER_SIM_CELL / REAL_BEES_PER_AGENT;

// --- Comb ------------------------------------------------------------------

/// Worker cells on a Langstroth full-depth frame, counting **both faces**.
///
/// Derivation: Winston 1987, *The Biology of the Honey Bee*, ch. 4 gives a
/// worker cell width of 5.2–5.4 mm, which packs to roughly 3.9–4.2 cells per
/// cm² of comb. A full-depth frame's comb area is about 43 × 20 cm ≈ 860 cm²
/// per face, so ~3,300–3,500 worker cells a face and ~7,000 for the frame. The
/// per-face range is also the figure quoted throughout the review report (§5).
pub const REAL_CELLS_PER_DEEP_FRAME: f32 = 7_000.0;

/// Simulated cells on one `Frame` — the grid that stands for both faces of a
/// Langstroth full-depth frame. Named here so the display code (G4) can say
/// "frames of brood" without reaching into the grid's dimensions itself.
pub const SIM_CELLS_PER_DEEP_FRAME: f32 = FRAME_COLS as f32 * FRAME_ROWS as f32;

/// Real comb cells one simulated cell stands for (12.5 today).
///
/// The scale knob the larger-frames work (L1, L2) turns: at the review's scale
/// factor S the grid holds `560 × S` cells and this falls to `12.5 / S`.
/// Durations and per-cell costs are independent of it; per-bee rates, forage
/// loads and store thresholds all scale with it.
pub const REAL_CELLS_PER_SIM_CELL: f32 = REAL_CELLS_PER_DEEP_FRAME / SIM_CELLS_PER_DEEP_FRAME;

// --- the scale factor S ----------------------------------------------------
//
// Everything from here down is L1's contribution: the one number the comb
// scale is turned by, and the two conversions that let a constant tuned at the
// old grid be written so that it still means the same *physical* thing at any
// grid. L2 changes the grid; nothing below should need touching when it does.

/// Simulated cells on one deep frame, as a count rather than a float.
pub const CELLS_PER_DEEP_FRAME: usize = FRAME_COLS * FRAME_ROWS;

/// The grid the simulation's constants were tuned on: 40 × 14 = 560 cells to a
/// deep frame, which is where [`S`] is 1 by definition.
///
/// A fixed historical number, not a view of the current grid: it is the origin
/// the scale factor is measured from, so it must not follow [`FRAME_COLS`].
pub const BASELINE_CELLS_PER_DEEP_FRAME: f32 = 560.0;

/// **The scale factor.** Cells on a deep frame ÷ 560 (review §5).
///
/// S = 1 is the grid every constant in the simulation was tuned on. At S = 4
/// (L2) a frame holds 2,240 cells, one sim cell stands for ~3.1 real cells
/// instead of 12.5, and a store *unit* is worth a quarter of the honey it is
/// worth today. That last point is the whole reason this constant exists:
/// almost every tuned number in the model is a count of units or of cells, and
/// a count means a different quantity of honey, pollen or wax at each scale.
///
/// The rule of thumb, from the review:
///
/// * **Durations** (brood stages, lifespans, cooldowns) do not depend on S —
///   see [`real_days`].
/// * **Per-real-cell and per-real-bee costs** do not depend on S either, and
///   neither do the per-*sim*-cell costs derived from them: a sim cell holds
///   `12.5 / S` real cells but a unit is worth `1 / S` as much, and the two
///   cancel. [`crate::sim::hive`]'s `FOOD_PER_COMB` and the nurse rations are
///   of this kind.
/// * **Counts of units or of cells that were tuned by hand** — a forager's
///   load, a feed pack, a swarm's larder floor — scale with S, through
///   [`store_units`] and [`comb_cells`].
/// * **Rates expressed per unit** — a price, say — scale the other way,
///   through [`per_store_unit`].
/// * **Counts of bee agents** do *not* scale with S. The bee scale
///   ([`REAL_BEES_PER_AGENT`]) is a separate abstraction from the comb scale,
///   and L2's own table keeps the starter colony, the nucleus and the swarm
///   crowding threshold at the same agent counts at S = 4.
pub const S: f32 = CELLS_PER_DEEP_FRAME as f32 / BASELINE_CELLS_PER_DEEP_FRAME;

/// A quantity that was tuned as a count of **store units** at the baseline
/// grid, restated for the current one.
///
/// A unit is a fixed fraction (`1 / CELL_UNITS`) of a cell, so as the comb gets
/// finer a unit gets lighter — [`GRAMS_HONEY_PER_UNIT`] is `0.83 / S` grams.
/// A number of units therefore has to grow with S to stand for the same mass
/// of honey, syrup or bee bread. Write `store_units(0.11)` rather than `0.11`
/// wherever the 0.11 was chosen by watching how much honey a colony got
/// through, which is nearly everywhere.
pub const fn store_units(baseline_units: f32) -> f32 {
    store_units_at(baseline_units, S)
}

/// [`store_units`] at an arbitrary scale.
///
/// The scale is a compile-time constant, so this is the only way a test can
/// ask what a constant would be at the grid L2 is aiming for rather than
/// re-deriving it by hand — and a test that re-derives the implementation
/// proves nothing.
pub const fn store_units_at(baseline_units: f32, s: f32) -> f32 {
    baseline_units * s
}

/// A quantity that was tuned as a count of **comb cells** at the baseline
/// grid, restated for the current one.
///
/// The same argument as [`store_units`], one level up: a sim cell stands for
/// `12.5 / S` real cells, so a count of sim cells has to grow with S to stand
/// for the same area of comb. Used for build rates and for store thresholds
/// quoted in cells.
pub const fn comb_cells(baseline_cells: f32) -> f32 {
    comb_cells_at(baseline_cells, S)
}

/// [`comb_cells`] at an arbitrary scale — see [`store_units_at`].
pub const fn comb_cells_at(baseline_cells: f32, s: f32) -> f32 {
    baseline_cells * s
}

/// A rate quoted **per store unit** — a price, a wage, anything whose
/// denominator is a unit — restated for the current grid.
///
/// The inverse of [`store_units`]: if a unit is worth a quarter as much honey,
/// the dollars it fetches must be a quarter as many, or the crop quadruples in
/// value the day the comb gets finer.
pub const fn per_store_unit(baseline_rate: f32) -> f32 {
    per_store_unit_at(baseline_rate, S)
}

/// [`per_store_unit`] at an arbitrary scale — see [`store_units_at`].
pub const fn per_store_unit_at(baseline_rate: f32, s: f32) -> f32 {
    baseline_rate / s
}

/// Store units that stand for `grams` of honey (or nectar, or syrup) — the
/// inverse of [`honey_kg`], for stating a real mass in the simulation's units.
pub fn units_from_grams(grams: f32) -> f32 {
    grams / GRAMS_HONEY_PER_UNIT
}

/// Pollen units that stand for `grams` of bee bread — the inverse of
/// [`pollen_kg`].
pub fn pollen_units_from_grams(grams: f32) -> f32 {
    grams / GRAMS_BEEBREAD_PER_POLLEN_UNIT
}

/// Grams of honey a single *real* comb cell holds when capped.
///
/// Practitioner figure, not a cited measurement: a capped full-depth frame is
/// reckoned at 2.5–3.5 kg of honey, which over ~7,000 cells is 0.36–0.5 g a
/// cell. 0.4 g is the middle of that band. Flagged as a rule of thumb.
pub const GRAMS_HONEY_PER_REAL_CELL: f32 = 0.4;

/// Grams of honey one simulated store **unit** stands for (≈ 0.83 g).
///
/// A sim cell holds [`CELL_UNITS`] units and stands for
/// [`REAL_CELLS_PER_SIM_CELL`] real cells, each worth
/// [`GRAMS_HONEY_PER_REAL_CELL`]. This is the number that turns the game's
/// abstract "u" into kilograms for the UI (G4) and for the calibration targets.
pub const GRAMS_HONEY_PER_UNIT: f32 =
    GRAMS_HONEY_PER_REAL_CELL * REAL_CELLS_PER_SIM_CELL / CELL_UNITS;

/// Honey a full deep frame of sim comb represents, in kilograms (≈ 2.8 kg) —
/// the sanity check that [`GRAMS_HONEY_PER_UNIT`] lands back inside the 2.5–3.5
/// kg a real capped deep frame weighs out at.
pub const KG_HONEY_PER_DEEP_FRAME: f32 =
    GRAMS_HONEY_PER_REAL_CELL * REAL_CELLS_PER_DEEP_FRAME / 1000.0;

/// Grams of cured bee bread a single real cell holds when packed full.
///
/// Practitioner/handbook figure rather than a cited measurement: a packed
/// pollen cell is usually given as 0.2–0.3 g, so 0.25 g. Flagged as a rule of
/// thumb; the review report (§5) uses the same value.
pub const GRAMS_BEEBREAD_PER_REAL_CELL: f32 = 0.25;

/// Grams of bee bread one simulated **pollen unit** stands for (≈ 0.13 g).
///
/// Pollen packs denser than nectar: a sim pollen cell holds
/// [`POLLEN_CELL_UNITS`] units, not [`CELL_UNITS`], so a pollen unit is worth
/// correspondingly less than a honey unit.
pub const GRAMS_BEEBREAD_PER_POLLEN_UNIT: f32 =
    GRAMS_BEEBREAD_PER_REAL_CELL * REAL_CELLS_PER_SIM_CELL / POLLEN_CELL_UNITS;

/// Milligrams of pollen consumed to rear one worker from egg to emergence.
///
/// The work package gives 135 mg, attributing 125–145 mg to Hrassnigg &
/// Crailsheim 2005. **I could not verify that attribution**: the 2005
/// Hrassnigg & Crailsheim paper I can find is about drone and worker
/// physiology, not pollen budgets. The figure is however consistent with a
/// source I *have* verified — Rortais, A., Arnold, G., Halm, M.-P. &
/// Touffet-Briens, F. (2005), "Modes of honeybees exposure to systemic
/// insecticides: estimated amounts of contaminated pollen and nectar consumed
/// by different categories of bees", *Apidologie* 36: 71–83 — which budgets
/// roughly 125–190 mg of pollen per worker reared. Treat 135 mg as the low end
/// of a verified range, not as a precisely sourced constant.
pub const MG_POLLEN_PER_WORKER_REARED: f32 = 135.0;

/// Real comb cells of bee bread it takes to rear one worker (≈ 0.54).
///
/// [`MG_POLLEN_PER_WORKER_REARED`] over [`GRAMS_BEEBREAD_PER_REAL_CELL`]. The
/// review report's "0.5–1 cell of bee bread per worker reared" is the same
/// statement; S6 is the work package that makes the simulation charge it.
pub const REAL_BEEBREAD_CELLS_PER_WORKER: f32 =
    MG_POLLEN_PER_WORKER_REARED / 1000.0 / GRAMS_BEEBREAD_PER_REAL_CELL;

// --- Conversions -----------------------------------------------------------

/// Kilograms of honey (or nectar, or syrup) `units` store units stand for.
pub fn honey_kg(units: f32) -> f32 {
    units * GRAMS_HONEY_PER_UNIT / 1000.0
}

/// Kilograms of bee bread `units` pollen units stand for.
pub fn pollen_kg(units: f32) -> f32 {
    units * GRAMS_BEEBREAD_PER_POLLEN_UNIT / 1000.0
}

/// Real bees `agents` simulated bees stand for.
pub fn real_bees(agents: usize) -> f32 {
    agents as f32 * REAL_BEES_PER_AGENT
}

/// Real comb cells `cells` simulated cells stand for — the conversion that puts
/// brood counts on the 30,000–40,000-cells-at-peak scale the literature uses.
pub fn real_cells(cells: u32) -> f32 {
    cells as f32 * REAL_CELLS_PER_SIM_CELL
}

/// Deep frames of comb `cells` simulated cells amount to.
pub fn deep_frames(cells: u32) -> f32 {
    cells as f32 / SIM_CELLS_PER_DEEP_FRAME
}

/// Deep frames of bees `agents` simulated bees would cover — colony strength
/// in the unit beekeepers actually count in ("four frames of bees").
pub fn frames_of_bees(agents: f32) -> f32 {
    agents / AGENTS_PER_DEEP_FRAME
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_year_is_a_real_year() {
        // 48 game-days times 7.61 real days each must come back to a year.
        let real = DAYS_PER_YEAR as f32 * REAL_DAYS_PER_GAME_DAY;
        assert!((real - REAL_DAYS_PER_YEAR).abs() < 0.01, "{real}");
    }

    #[test]
    fn tick_conversions_round_trip() {
        for d in [1.0f32, 3.0, 21.0, 24.0, 180.0] {
            let back = ticks_to_real_days(real_days(d));
            assert!((back - d).abs() < 0.01, "{d} -> {back}");
        }
    }

    #[test]
    fn sim_cell_is_twelve_and_a_half_real_cells() {
        assert!((REAL_CELLS_PER_SIM_CELL - 12.5).abs() < 1e-4);
    }

    /// The honey exchange rate has to put a full deep frame back inside the
    /// 2.5–3.5 kg a real one weighs, or every kilogram the UI prints is wrong.
    #[test]
    fn a_deep_frame_of_honey_weighs_what_it_should() {
        assert!(
            (2.5..=3.5).contains(&KG_HONEY_PER_DEEP_FRAME),
            "{KG_HONEY_PER_DEEP_FRAME} kg"
        );
        let units = FRAME_COLS as f32 * FRAME_ROWS as f32 * CELL_UNITS;
        let kg = honey_kg(units);
        assert!((kg - KG_HONEY_PER_DEEP_FRAME).abs() < 0.01, "{kg} kg");
    }

    /// A frame of bees is a unit beekeepers actually count in, so the agent
    /// scale has to make `MAX_POP` a believable number of frames.
    #[test]
    fn a_colony_cap_is_a_believable_stack_of_frames() {
        let frames = 5_000.0 / AGENTS_PER_DEEP_FRAME;
        assert!((20.0..=22.0).contains(&frames), "{frames} frames of bees");
    }

    #[test]
    fn bee_bread_per_worker_matches_the_literature_band() {
        assert!(
            (0.4..=1.0).contains(&REAL_BEEBREAD_CELLS_PER_WORKER),
            "{REAL_BEEBREAD_CELLS_PER_WORKER} cells"
        );
    }

    /// The `const` conversion and the runtime one have to agree, or a brood
    /// stage written as a constant would not be the same duration as the same
    /// span written as a lifespan.
    #[test]
    fn the_const_tick_conversion_agrees_with_the_runtime_one() {
        for d in [0.5f32, 1.0, 3.0, 5.5, 6.0, 12.0, 21.0, 45.0, 240.0] {
            assert_eq!(real_days(d), real_days_const(d), "{d} real days");
        }
    }

    /// Comb scale and bee scale are different numbers; an emerging cell is
    /// worth more than one agent and the simulation has to say so.
    #[test]
    fn an_emerging_cell_is_worth_more_than_one_bee() {
        assert!((AGENTS_PER_BROOD_CELL - 1.25).abs() < 1e-4);
        assert!(
            (real_cells(1) - AGENTS_PER_BROOD_CELL * REAL_BEES_PER_AGENT).abs() < 1e-3,
            "a cell's worth of bees must be the cell's worth of bees"
        );
    }

    /// L1 ships at S = 1, and S = 1 has to be exactly the grid every constant
    /// in the simulation was tuned on. If this fails, every `store_units` and
    /// `comb_cells` call in the crate has silently moved.
    #[test]
    fn the_scale_factor_ships_at_one() {
        assert_eq!(CELLS_PER_DEEP_FRAME, 560);
        assert_eq!(S, 1.0);
        assert_eq!(store_units(0.11), 0.11);
        assert_eq!(comb_cells(5.0), 5.0);
        assert_eq!(per_store_unit(0.1), 0.1);
    }

    /// The two conversions have to be each other's inverse at every scale, or
    /// a price and the thing it prices would drift apart when L2 turns the
    /// knob. Checked at synthetic scales by doing the arithmetic `S` would do.
    #[test]
    fn the_scale_conversions_invert_each_other() {
        for s in [1.0f32, 2.0, 4.0, 12.5] {
            let units = store_units_at(500.0, s);
            let price = per_store_unit_at(0.1, s);
            assert!(
                ((units * price) - 50.0).abs() < 1e-3,
                "a feed pack must cost the same at S = {s}: {units} units at ${price}"
            );
            // A feed pack is a mass of sugar, and the mass is what must hold
            // still: 500 units of the baseline grid is 417 g of honey-
            // equivalent, and it is 417 g at every scale.
            let grams = units * GRAMS_HONEY_PER_UNIT / s;
            assert!(
                (grams - 416.7).abs() < 1.0,
                "a feed pack is {grams} g at S = {s}"
            );
            // And a count of comb cells covers the same area of comb.
            let cells = comb_cells_at(180.0, s);
            assert!(
                ((cells * REAL_CELLS_PER_SIM_CELL / s) - 2250.0).abs() < 1.0,
                "{cells} sim cells is the wrong patch of comb at S = {s}"
            );
        }
    }

    /// A store unit is a mass, and the mass has to move with the scale: the
    /// whole reason `store_units` exists is that 500 units is 415 g today and
    /// would be 104 g at S = 4.
    #[test]
    fn a_unit_is_a_mass_and_the_mass_tracks_the_scale() {
        let grams = GRAMS_HONEY_PER_UNIT;
        assert!((grams - 0.83).abs() < 0.01, "{grams} g");
        // At S = 1, `store_units` is the identity and the round trip is exact.
        let units = units_from_grams(415.0);
        assert!((honey_kg(units) * 1000.0 - 415.0).abs() < 0.01);
        // A pollen unit is lighter, because a pollen cell holds four times as
        // many of them.
        let p = pollen_units_from_grams(100.0);
        assert!((pollen_kg(p) * 1000.0 - 100.0).abs() < 0.01);
    }
}
