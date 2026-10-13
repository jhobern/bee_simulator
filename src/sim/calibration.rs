//! The calibration harness: run a colony, and compare it with a real one.
//!
//! Every accuracy work package from S1 to S10 is an argument about a number —
//! how long a bee lives, how much honey a winter costs, when the population
//! peaks. Until now the only way to settle one was to run the ignored
//! `colony_trajectory` dump and read 96 lines of figures by eye.
//!
//! This module replaces that with something a work package can be judged
//! against: a reproducible seeded run ([`run_colony`]) and a set of **targets**
//! (`t1_annual_cycle` and friends) that state a real-world figure, its source,
//! and the band the simulation has to land in.
//!
//! **The targets are expected to fail today.** That is the point: they are the
//! acceptance gates the later work packages have to move the model through, and
//! the numbers they print are the baseline those packages are measured from. A
//! target must never be loosened to make a run green — if the model cannot meet
//! it, the model is what changes.
//!
//! Run them with:
//!
//! ```text
//! cargo test --release --features gui --lib calibration -- --ignored --nocapture
//! ```
//!
//! Each run also writes `target/calibration/<scenario>-<seed>.csv`, one row per
//! game-day, for plotting outside the test harness.
//!
//! ## Sources
//!
//! Figures are attributed where I could verify them and flagged where I could
//! not. Verified bibliographic records:
//!
//! - Burgett, M. & Burikam, I. (1985), *J. Econ. Entomol.* 78(5): 1154–1156 —
//!   bees occupying a comb.
//! - Rortais, A., Arnold, G., Halm, M.-P. & Touffet-Briens, F. (2005),
//!   *Apidologie* 36: 71–83 — pollen and nectar consumed per bee.
//!
//! Cited from the literature but **not independently verified here**: Winston
//! 1987, *The Biology of the Honey Bee* (colony seasonal cycle, ch. 12; cell
//! dimensions, ch. 4) and Seeley 1995, *The Wisdom of the Hive* (colony energy
//! budget). The colony-size, honey-use and pollen-use ranges come from the
//! project's own review report, `files/review-report.md` §5, which collates
//! practitioner figures; each target below says so where that is its only
//! source.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::app::{App, ShopRow};
use crate::sim::scale;
use crate::sim::stats::{DayStats, DeathCause};
use crate::sim::time::{DAYS_PER_MONTH, DAYS_PER_YEAR, Month, TICKS_PER_DAY, YEAR_START_MONTH};

/// Seeds every target is evaluated over. Three is enough to catch a result that
/// only holds for one landscape without making a run take all afternoon.
const SEEDS: [u32; 3] = [7, 11, 42];

/// Game-days a scenario is run for unless a target asks for less: two full
/// years, so year 2 can be read with the colony already established.
const RUN_DAYS: u64 = 2 * DAYS_PER_YEAR;

/// Game-days the nucleus scenario is followed for after it is hived.
const NUC_DAYS: u64 = 120;

/// How the colony is kept — the beekeeping, not the biology.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scenario {
    /// One box, never opened. The worst case, and the one that shows the
    /// annual cycle without a keeper papering over it.
    Unmanaged1Box,
    /// An attentive keeper: a box goes on whenever the colony is running out
    /// of bare comb, up to four. Nothing is ever harvested, so the stores
    /// curve is the colony's own.
    KeeperAddsBoxes,
    /// A bought nucleus hived on 1 June — a small colony facing a Tasmanian
    /// winter, which is where a thermoregulation or brood-rearing error shows
    /// up most sharply.
    NucOnFirstJune,
}

impl Scenario {
    pub fn name(self) -> &'static str {
        match self {
            Scenario::Unmanaged1Box => "unmanaged-1box",
            Scenario::KeeperAddsBoxes => "keeper-adds-boxes",
            Scenario::NucOnFirstJune => "nuc-1-june",
        }
    }

    /// Days a cached run of this scenario covers.
    fn run_days(self) -> u64 {
        match self {
            Scenario::NucOnFirstJune => NUC_DAYS,
            _ => RUN_DAYS,
        }
    }
}

/// Bare comb below which the keeper in [`Scenario::KeeperAddsBoxes`] adds a
/// box. Matches the `BEE_AUTOBOX` rule in the `colony_trajectory` dump, so the
/// two diagnostics describe the same colony.
const AUTOBOX_BARE: u32 = 200;
const AUTOBOX_MAX_BOXES: usize = 4;

/// Calendar index of a month, 0 = January. `Month` doesn't expose one.
fn month_index(m: Month) -> u64 {
    match m {
        Month::January => 0,
        Month::February => 1,
        Month::March => 2,
        Month::April => 3,
        Month::May => 4,
        Month::June => 5,
        Month::July => 6,
        Month::August => 7,
        Month::September => 8,
        Month::October => 9,
        Month::November => 10,
        Month::December => 11,
    }
}

/// Day of the year (0 = the first day of the game year, 1 September) that
/// `month` begins on.
fn first_day_of(month: Month) -> u64 {
    ((month_index(month) + 12 - YEAR_START_MONTH) % 12) * DAYS_PER_MONTH
}

/// Absolute game-day of the first of `month` in `year` (year 0 is the first).
fn day_of(month: Month, year: u64) -> u64 {
    year * DAYS_PER_YEAR + first_day_of(month)
}

/// Run one colony and collect a row per game-day.
///
/// Uses `App::with_seed`, i.e. the real Tasmania map, so forage, weather and
/// climate are the ones the player gets. Rows are taken exactly on the daily
/// rollover, so each row's counters cover one whole game-day and its state is
/// that day's closing state.
pub fn run_colony(seed: u32, days: u64, scenario: Scenario) -> Vec<DayStats> {
    let mut app = App::with_seed(seed);
    // The clock does not start at tick 0, so step to the next day boundary
    // first; from then on every row lands on a rollover.
    let mut step = TICKS_PER_DAY - app.clock.tick % TICKS_PER_DAY;

    if scenario == Scenario::NucOnFirstJune {
        // Warm up to 1 June of the first year, then buy a nucleus through the
        // shop exactly as the player would: a hive kit into the yard's stores,
        // then the colony itself.
        let warmup = day_of(Month::June, 0) - app.clock.total_days();
        for _ in 0..warmup {
            for _ in 0..step {
                app.tick();
            }
            step = TICKS_PER_DAY;
        }
        app.wallet += 10_000;
        app.shop_do(ShopRow::Kit(0));
        app.shop_do(ShopRow::Nuc);
        assert_eq!(
            app.apiaries[0].hives.len(),
            2,
            "the nucleus was not hived — the shop path refused it"
        );
        app.sel_hive = 1;
    }

    // Which colony the rows describe: the nucleus in its scenario, the starter
    // colony otherwise.
    let hi = app.sel_hive;
    let mut rows = Vec::with_capacity(days as usize);
    for _ in 0..days {
        for _ in 0..step {
            app.tick();
        }
        step = TICKS_PER_DAY;
        if scenario == Scenario::KeeperAddsBoxes {
            while app.apiaries[0].hives[hi].counts.bare < AUTOBOX_BARE
                && app.apiaries[0].hives[hi].boxes() < AUTOBOX_MAX_BOXES
            {
                if !app.apiaries[0].hives[hi].add_box() {
                    break;
                }
            }
        }
        rows.push(app.apiaries[0].hives[hi].day_stats(&app.clock));
    }
    rows
}

/// Runs are expensive (about ten seconds each) and every target wants the same
/// handful, so they are memoised for the lifetime of the test binary. The lock
/// is held across the run, which serialises the first caller of each
/// scenario/seed pair — cheaper than letting several threads compute the same
/// two-year run at once.
type RunCache = Mutex<HashMap<(Scenario, u32), Arc<Vec<DayStats>>>>;

fn cache() -> &'static RunCache {
    static CACHE: OnceLock<RunCache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// A memoised run, written out as CSV the first time it is computed.
fn run(seed: u32, scenario: Scenario) -> Arc<Vec<DayStats>> {
    let mut guard = cache().lock().unwrap();
    if let Some(rows) = guard.get(&(scenario, seed)) {
        return rows.clone();
    }
    let rows = Arc::new(run_colony(seed, scenario.run_days(), scenario));
    write_csv(seed, scenario, &rows);
    guard.insert((scenario, seed), rows.clone());
    rows
}

/// Write one row per game-day to `target/calibration/<scenario>-<seed>.csv`.
/// Failures are reported but never fail a target: the CSV is for plotting, not
/// for the assertion.
fn write_csv(seed: u32, scenario: Scenario, rows: &[DayStats]) {
    use std::fmt::Write as _;
    let dir = std::path::Path::new("target").join("calibration");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        println!("calibration: could not create {}: {e}", dir.display());
        return;
    }
    let path = dir.join(format!("{}-{seed}.csv", scenario.name()));
    let mut out = String::from(
        "day,month,pop,house,forager,old,eggs,larvae,capped,honey,nectar,pollen,bread,syrup,\
         pollen_cells,comb,bare,boxes,out_min,out_mean,out_max,nest_min,nest_max,core_min,\
         core_max,nectar_in,pollen_in,honey_adults,honey_heating,honey_brood,honey_wax,\
         honey_curing,pollen_brood,pollen_adults,emerged,deaths_age,deaths_starved,\
         brood_chilled,brood_overheated,larvae_starved,swarms\n",
    );
    for r in rows {
        let c = &r.counters;
        let _ = writeln!(
            out,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2},\
             {:.2},{:.2},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{},{},{},{},{},{},{}",
            r.day,
            r.month.short(),
            r.population,
            r.agents_house,
            r.agents_forager,
            r.agents_old,
            r.eggs,
            r.larvae,
            r.capped,
            r.honey,
            r.nectar,
            r.pollen,
            r.bread,
            r.syrup,
            r.pollen_cells,
            r.comb,
            r.bare,
            r.boxes,
            r.out_temp_min,
            r.out_temp_mean,
            r.out_temp_max,
            r.nest_temp_min,
            r.nest_temp_max,
            r.core_temp_min,
            r.core_temp_max,
            c.nectar_in,
            c.pollen_in,
            c.honey_adults,
            c.honey_heating,
            c.honey_brood,
            c.honey_wax,
            c.honey_curing,
            c.pollen_brood,
            c.pollen_adults,
            c.bees_emerged,
            c.died(DeathCause::OldAge),
            c.died(DeathCause::Starved),
            c.brood_chilled,
            c.brood_overheated,
            c.larvae_starved,
            c.swarms,
        );
    }
    if let Err(e) = std::fs::write(&path, out) {
        println!("calibration: could not write {}: {e}", path.display());
    }
}

// --- reading a run ---------------------------------------------------------

/// Rows falling in `month` of `year`.
fn month_rows(rows: &[DayStats], month: Month, year: u64) -> Vec<&DayStats> {
    let start = day_of(month, year);
    rows.iter()
        .filter(|r| r.day >= start && r.day < start + DAYS_PER_MONTH)
        .collect()
}

/// Rows falling in `year` (0 = the first game year).
fn year_rows(rows: &[DayStats], year: u64) -> Vec<&DayStats> {
    rows.iter()
        .filter(|r| r.day / DAYS_PER_YEAR == year)
        .collect()
}

fn mean(xs: impl Iterator<Item = f32>) -> f32 {
    let (sum, n) = xs.fold((0.0, 0u32), |(s, n), x| (s + x, n + 1));
    if n == 0 { 0.0 } else { sum / n as f32 }
}

/// Mean population in each month of `year`, in calendar order.
fn monthly_population(rows: &[DayStats], year: u64) -> Vec<(Month, f32)> {
    (0..12)
        .map(|i| {
            let m = Month::from_index(i);
            let rs = month_rows(rows, m, year);
            (m, mean(rs.iter().map(|r| r.population as f32)))
        })
        .collect()
}

/// The compact monthly table the harness prints beside each run: enough to see
/// the shape of the colony's year at a glance.
pub fn print_monthly(label: &str, rows: &[DayStats]) {
    println!("\n== {label} ==");
    println!(
        "{:>3} {:>4} {:>6} {:>6} {:>6} {:>7} {:>7} {:>6} {:>6} {:>6}",
        "yr", "mon", "pop", "brood", "bees/f", "food kg", "poll kg", "in kg", "out °C", "nest °C"
    );
    let years = rows.last().map_or(0, |r| r.day / DAYS_PER_YEAR) + 1;
    for year in 0..years {
        for i in 0..12 {
            let m = Month::from_index(i);
            let rs = month_rows(rows, m, year);
            if rs.is_empty() {
                continue;
            }
            println!(
                "{:>3} {:>4} {:>6.0} {:>6.0} {:>6.1} {:>7.2} {:>7.2} {:>6.2} {:>6.1} {:>6.1}",
                year,
                m.short(),
                mean(rs.iter().map(|r| r.population as f32)),
                mean(rs.iter().map(|r| r.brood() as f32)),
                mean(rs.iter().map(|r| r.population as f32)) / scale::AGENTS_PER_DEEP_FRAME,
                mean(rs.iter().map(|r| r.food_kg())),
                mean(rs.iter().map(|r| scale::pollen_kg(r.pollen as f32))),
                rs.iter()
                    .map(|r| scale::honey_kg(r.counters.nectar_in))
                    .sum::<f32>(),
                mean(rs.iter().map(|r| r.out_temp_mean)),
                mean(rs.iter().map(|r| r.nest_temp_min)),
            );
        }
    }
}

// --- targets ---------------------------------------------------------------

/// One target's verdict for one seed.
struct Verdict {
    seed: u32,
    observed: String,
    pass: bool,
}

/// Print a target's results, returning the failure message if any seed missed.
///
/// A failure is a statement about the model, not about the test: the message
/// names the target so the work package that owns it is obvious. Reporting is
/// separated from asserting so a target covering several scenarios prints all
/// of them before the first one fails the test.
#[must_use]
fn report(target: &str, want: &str, verdicts: &[Verdict]) -> Option<String> {
    println!("\n### {target}\n    target: {want}");
    for v in verdicts {
        println!(
            "    seed {:>2}: {}  [{}]",
            v.seed,
            v.observed,
            if v.pass { "PASS" } else { "FAIL" }
        );
    }
    let failed: Vec<u32> = verdicts
        .iter()
        .filter(|v| !v.pass)
        .map(|v| v.seed)
        .collect();
    if failed.is_empty() {
        None
    } else {
        Some(format!(
            "{target} fails on seeds {failed:?} — target: {want}"
        ))
    }
}

/// Fail the test if any target reported a miss, naming every one of them.
fn assert_targets_met(failures: Vec<String>) {
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// **T1 — the annual cycle.** A southern-hemisphere colony peaks in late spring
/// and early summer and is at its thinnest in midwinter, and it restarts
/// brood-rearing well before the spring flow: Tasmanian colonies are usually
/// rearing brood again through August on wattle and gorse pollen.
///
/// Source: the seasonal pattern is standard (Winston 1987 ch. 12, cited but not
/// independently verified here); the "winter low is 25–40% of the peak" figure
/// and the Tasmanian August brood observation come from the project's review
/// report §2a and §5.
///
/// Owned by: **S2** (life cycle on one time scale), with **S1** (climate).
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t1_annual_cycle() {
    let mut verdicts = Vec::new();
    for seed in SEEDS {
        let rows = run(seed, Scenario::KeeperAddsBoxes);
        let monthly = monthly_population(&rows, 1);
        let (peak_month, peak) =
            monthly
                .iter()
                .copied()
                .fold((Month::January, 0.0f32), |best, (m, p)| {
                    if p > best.1 { (m, p) } else { best }
                });
        let july = monthly
            .iter()
            .find(|(m, _)| *m == Month::July)
            .map_or(0.0, |(_, p)| *p);
        let august = month_rows(&rows, Month::August, 1);
        let brood_days = august.iter().filter(|r| r.brood() > 0).count();
        let brood_frac = if august.is_empty() {
            0.0
        } else {
            brood_days as f32 / august.len() as f32
        };
        let peak_ok = matches!(
            peak_month,
            Month::November | Month::December | Month::January | Month::February
        );
        let winter_ok = peak > 0.0 && july <= 0.45 * peak;
        let august_ok = brood_frac >= 0.5;
        verdicts.push(Verdict {
            seed,
            observed: format!(
                "peak {} ({peak:.0} bees); July {july:.0} = {:.0}% of peak; brood on {:.0}% of \
                 August days",
                peak_month.short(),
                if peak > 0.0 { july / peak * 100.0 } else { 0.0 },
                brood_frac * 100.0
            ),
            pass: peak_ok && winter_ok && august_ok,
        });
    }
    assert_targets_met(
        report(
            "T1 annual cycle (KeeperAddsBoxes, year 2)",
            "peak month in Nov–Feb; July ≤ 45% of peak; brood on ≥50% of August days",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// **T2 — brood against adults at the peak.** A colony at its summer peak
/// carries roughly 30,000–40,000 brood cells against 40,000–60,000 adults, so
/// between about 0.4 and 1.0 brood cells per adult bee. Getting this wrong in
/// either direction means the queen's laying rate and the bees' lifespans do
/// not describe the same colony.
///
/// Source: the peak brood and colony-size ranges are collated in the review
/// report §5 from practitioner figures; Winston 1987 ch. 12 gives the same
/// orders of magnitude (cited, not independently verified here).
///
/// Owned by: **S2**.
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t2_brood_per_adult_at_peak() {
    let mut verdicts = Vec::new();
    for seed in SEEDS {
        let rows = run(seed, Scenario::KeeperAddsBoxes);
        let peak = rows
            .iter()
            .max_by_key(|r| r.population)
            .expect("the run produced no rows");
        let ratio = peak.brood_per_adult();
        verdicts.push(Verdict {
            seed,
            observed: format!(
                "peak {} day {}: {:.0} bees, {:.0} real brood cells, ratio {ratio:.2}",
                peak.month.short(),
                peak.day,
                peak.real_bees(),
                peak.real_brood_cells(),
            ),
            pass: (0.4..=1.0).contains(&ratio),
        });
    }
    assert_targets_met(
        report(
            "T2 brood per adult at the population peak (KeeperAddsBoxes)",
            "real brood cells ÷ real adults ∈ [0.4, 1.0]",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// **T3 — swarms per year.** An unmanaged colony in a single box swarms once a
/// season and may throw an afterswarm, so two a year is already generous; a
/// colony given supers before it gets crowded mostly does not swarm at all.
/// The review report measured **nine swarms in two years** from a hands-off
/// colony, because the queen keeps laying after the swarm leaves and the
/// cooldown is only five game-days.
///
/// Source: review report §1 (bug 8) and §2c.
///
/// Owned by: **S3** (queen events).
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t3_swarms_per_year() {
    let mut failures = Vec::new();
    // The unmanaged colony is judged seed by seed; the managed one on the mean
    // over seeds, because "a well-kept colony swarms at most once a year" is a
    // statement about an apiary, not about one hive in one landscape.
    for (scenario, limit, per_seed) in [
        (Scenario::Unmanaged1Box, 2.0f32, true),
        (Scenario::KeeperAddsBoxes, 1.0f32, false),
    ] {
        let mut verdicts = Vec::new();
        let mut totals = Vec::new();
        for seed in SEEDS {
            let rows = run(seed, scenario);
            // Rows are one per game-day, so the run's length in years is just
            // how many of them there are.
            let years = rows.len() as f32 / DAYS_PER_YEAR as f32;
            let swarms: u32 = rows.iter().map(|r| r.counters.swarms).sum();
            let per_year = swarms as f32 / years;
            totals.push(per_year);
            verdicts.push(Verdict {
                seed,
                observed: format!("{swarms} swarms over {years:.1} years = {per_year:.1}/year"),
                pass: !per_seed || per_year <= limit,
            });
        }
        let avg = mean(totals.iter().copied());
        let target = format!("T3 swarms per year ({})", scenario.name());
        let want = if per_seed {
            format!("≤ {limit:.0} per year, every seed")
        } else {
            format!("≤ {limit:.0} per year on the mean over seeds")
        };
        failures.extend(report(&target, &want, &verdicts));
        println!("    mean over seeds: {avg:.2} swarms/year");
        if !per_seed && avg > limit {
            failures.push(format!(
                "{target} fails on the mean: {avg:.2} — target: {want}"
            ));
        }
    }
    assert_targets_met(failures);
}

/// **T4 — what a winter costs.** A colony in a cool-temperate climate eats
/// roughly 8–25 kg of honey getting from June to the spring flow; Tasmanian
/// practice is to leave a colony about 15–20 kg going into winter. A model that
/// burns far less has no reason for the beekeeper to leave stores behind; one
/// that burns far more starves every colony it simulates.
///
/// Source: review report §5 ("annual use 60–90 kg honey") and standard
/// overwintering practice. **Not traced to a primary source**; the band is
/// deliberately wide for that reason.
///
/// Owned by: **S5** (thermoregulation) and **S6** (nutrition).
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t4_winter_honey_use() {
    let mut verdicts = Vec::new();
    for seed in SEEDS {
        let rows = run(seed, Scenario::KeeperAddsBoxes);
        let used: f32 = [Month::June, Month::July, Month::August]
            .iter()
            .flat_map(|m| month_rows(&rows, *m, 1))
            .map(|r| r.counters.food_used())
            .sum();
        let kg = scale::honey_kg(used);
        verdicts.push(Verdict {
            seed,
            observed: format!("{kg:.1} kg over June–August of year 2 ({used:.0} units)"),
            pass: (8.0..=25.0).contains(&kg),
        });
    }
    assert_targets_met(
        report(
            "T4 winter honey use (KeeperAddsBoxes, year 2)",
            "8–25 kg real honey consumed June–August",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// **T5 — a flow has to be worth working.** On its best days a colony takes in
/// several times what it consumes; that surplus is the crop. The review report
/// measured income running **40–50× consumption**, which is why honey piles up
/// regardless of how the colony is managed.
///
/// Source: review report §5 ("honey intake on a flow is 3–10× use") and §2 on
/// foraging economics. Practitioner figure; not traced to a primary source.
///
/// Owned by: **S6** (food costs) and **S8** (foraging economics).
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t5_flow_income_against_use() {
    let mut verdicts = Vec::new();
    for seed in SEEDS {
        let rows = run(seed, Scenario::KeeperAddsBoxes);
        let mut best: Vec<&DayStats> = rows.iter().collect();
        best.sort_by(|a, b| {
            b.counters
                .nectar_in
                .total_cmp(&a.counters.nectar_in)
                .then(a.day.cmp(&b.day))
        });
        best.truncate(10);
        let income: f32 = best.iter().map(|r| r.counters.nectar_in).sum();
        let used: f32 = best.iter().map(|r| r.counters.food_used()).sum();
        let ratio = if used > 0.0 {
            income / used
        } else {
            f32::INFINITY
        };
        verdicts.push(Verdict {
            seed,
            observed: format!(
                "10 best days: {:.1} kg in, {:.1} kg used, ratio {ratio:.1}",
                scale::honey_kg(income),
                scale::honey_kg(used)
            ),
            pass: (3.0..=12.0).contains(&ratio),
        });
    }
    assert_targets_met(
        report(
            "T5 nectar income ÷ food use on the 10 best intake days (KeeperAddsBoxes)",
            "ratio ∈ [3, 12]",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// **T6 — the pollen budget.** A colony collects something like 20–57 kg of
/// pollen a year, and it never hoards more than a couple of frames of bee
/// bread: pollen is perishable and the nest has no room for a year's worth of
/// it. The band is widened to 15–60 kg here because the simulated colony is a
/// tenth-scale abstraction and the real range is itself very wide.
///
/// The per-worker figure behind it — about 125–190 mg of pollen per bee reared
/// — is from Rortais et al. (2005), *Apidologie* 36: 71–83 (verified record;
/// see [`scale::MG_POLLEN_PER_WORKER_REARED`]). The annual-total band is from
/// the review report §5 and is **not traced to a primary source**.
///
/// Owned by: **S6** (nutrition) and **S8** (foraging).
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t6_pollen_income_and_hoard() {
    let mut verdicts = Vec::new();
    // Two deep frames of bee bread is as much as a nest will hold.
    let hoard_cap =
        2.0 * crate::sim::interior::FRAME_COLS as f32 * crate::sim::interior::FRAME_ROWS as f32;
    for seed in SEEDS {
        let rows = run(seed, Scenario::KeeperAddsBoxes);
        let income: f32 = year_rows(&rows, 1)
            .iter()
            .map(|r| r.counters.pollen_in)
            .sum();
        let kg = scale::pollen_kg(income);
        let peak_cells = rows.iter().map(|r| r.pollen_cells).max().unwrap_or(0);
        let income_ok = (15.0..=60.0).contains(&kg);
        let hoard_ok = peak_cells as f32 <= hoard_cap;
        verdicts.push(Verdict {
            seed,
            observed: format!(
                "year 2 income {kg:.1} kg; peak pollen hoard {peak_cells} cells = {:.1} deep \
                 frames",
                scale::deep_frames(peak_cells)
            ),
            pass: income_ok && hoard_ok,
        });
    }
    assert_targets_met(
        report(
            "T6 annual pollen income and hoard (KeeperAddsBoxes)",
            "income 15–60 kg/year; stored pollen never over 2 deep frames",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// **T7 — a small colony in winter.** A nucleus hived on 1 June has barely any
/// brood through June and July, and a broodless cluster does **not** hold
/// itself at brood temperature: it lets its core fall to roughly 20–30 °C and
/// only warms to 34–35 °C when there is brood to warm. The review report found
/// 250 bees heating a whole box to 35 °C at −6 °C outside, which is why a tiny
/// colony never dies of cold in the current model.
///
/// Source: the broodless-cluster core temperature is a standard result
/// (Seeley 1995 and the thermoregulation literature; cited here but **not
/// independently verified**). The 150-cell brood ceiling is a scaled reading of
/// "a nucleus rears almost nothing midwinter".
///
/// Owned by: **S5** (thermoregulation and the winter cluster).
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t7_winter_nucleus() {
    let mut verdicts = Vec::new();
    for seed in SEEDS {
        let rows = run(seed, Scenario::NucOnFirstJune);
        // Only the first winter after hiving: the run is long enough to reach
        // later Junes, by which time the nucleus is an ordinary colony.
        let first_spring = day_of(Month::August, 0) + DAYS_PER_MONTH;
        let winter: Vec<&DayStats> = rows
            .iter()
            .filter(|r| r.day < first_spring)
            .filter(|r| r.month == Month::June || r.month == Month::July)
            .collect();
        let peak_brood = winter.iter().map(|r| r.brood()).max().unwrap_or(0);
        let cold_broodless: Vec<&DayStats> = rows
            .iter()
            .filter(|r| r.brood() == 0 && r.out_temp_min < 5.0)
            .collect();

        let hottest_core = cold_broodless
            .iter()
            .map(|r| r.core_temp_max)
            .fold(f32::NEG_INFINITY, f32::max);
        let brood_ok = peak_brood <= 150;
        let temp_ok = cold_broodless.is_empty() || hottest_core < 34.0;
        verdicts.push(Verdict {
            seed,
            observed: format!(
                "June–July peak brood {peak_brood} cells; {} cold broodless days, hottest core {}",
                cold_broodless.len(),
                if cold_broodless.is_empty() {
                    "n/a".to_string()
                } else {
                    format!("{hottest_core:.1} °C")
                }
            ),
            pass: brood_ok && temp_ok,
        });
    }
    assert_targets_met(
        report(
            "T7 a nucleus hived on 1 June",
            "June–July brood ≤ 150 sim cells; broodless core < 34 °C on days below 5 °C outside",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// **T8 — lifespans.** A summer worker lives about 15–38 days as an adult; a
/// bee reared in autumn (the diutinus "winter bee") lives through to spring,
/// three to six months. The current model gives summer bees 11–20 *game*-days,
/// i.e. 84–152 real days, and autumn bees 3.5× that — longer than the game year
/// itself, so the colony never turns over.
///
/// Source: Winston 1987, *The Biology of the Honey Bee*, ch. 4 and 12 for both
/// the summer and the winter-bee figures (cited; **not independently verified
/// here**). The review report §2a gives the same ranges.
///
/// Owned by: **S2** (time scale) and **S9** (forager wear-out).
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t8_lifespans() {
    let summer = [
        Month::October,
        Month::November,
        Month::December,
        Month::January,
        Month::February,
    ];
    let winter_bees = [Month::April, Month::May, Month::June];
    let mut verdicts = Vec::new();
    for seed in SEEDS {
        let rows = run(seed, Scenario::KeeperAddsBoxes);
        // Group each completed life by the month the bee emerged in. Bees that
        // left with a swarm are alive elsewhere, so they are excluded.
        let mut by_month = [(0.0f32, 0u32); 12];
        for d in rows
            .iter()
            .flat_map(|r| r.counters.deaths.iter())
            .filter(|d| d.cause == DeathCause::OldAge)
        {
            let born_day = d.born / TICKS_PER_DAY;
            let m = (YEAR_START_MONTH + (born_day % DAYS_PER_YEAR) / DAYS_PER_MONTH) % 12;
            let e = &mut by_month[m as usize];
            e.0 += d.life_real_days();
            e.1 += 1;
        }
        let band = |months: &[Month]| -> (f32, u32) {
            let (sum, n) = months
                .iter()
                .map(|m| by_month[month_index(*m) as usize])
                .fold((0.0, 0u32), |(s, n), (x, c)| (s + x, n + c));
            (if n == 0 { 0.0 } else { sum / n as f32 }, n)
        };
        let (summer_life, summer_n) = band(&summer);
        let (winter_life, winter_n) = band(&winter_bees);
        let summer_ok = summer_n > 0 && (15.0..=45.0).contains(&summer_life);
        let winter_ok = winter_n > 0 && (90.0..=240.0).contains(&winter_life);
        verdicts.push(Verdict {
            seed,
            observed: format!(
                "Oct–Feb bees: {summer_life:.0} real days (n={summer_n}); Apr–Jun bees: \
                 {winter_life:.0} real days (n={winter_n})"
            ),
            pass: summer_ok && winter_ok,
        });
    }
    assert_targets_met(
        report(
            "T8 adult lifespans by month of emergence (KeeperAddsBoxes)",
            "Oct–Feb 15–45 real days; Apr–Jun 90–240 real days",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// **T9 — the colony turns over.** By January almost every bee in a colony was
/// reared since the spring build-up: the autumn bees that carried it through
/// winter are long dead. The review report found **89%** of the January
/// population was the *previous* autumn's bees, which is the clearest single
/// symptom of lifespans being on the wrong time scale.
///
/// Source: review report §2a; the underlying biology is Winston 1987 ch. 12
/// (cited, **not independently verified here**).
///
/// Owned by: **S2**.
#[test]
#[ignore = "calibration target; run with --release --ignored --nocapture"]
fn t9_colony_composition() {
    let mut verdicts = Vec::new();
    // "Before the previous 1 May" — everything reared in or before the autumn
    // ahead of this summer.
    let cutoff = day_of(Month::May, 0);
    for seed in SEEDS {
        let rows = run(seed, Scenario::KeeperAddsBoxes);
        let january = month_rows(&rows, Month::January, 1);
        let old: u32 = january.iter().map(|r| r.born_before(cutoff)).sum();
        let total: usize = january.iter().map(|r| r.population).sum();
        let frac = if total == 0 {
            0.0
        } else {
            old as f32 / total as f32
        };
        verdicts.push(Verdict {
            seed,
            observed: format!(
                "{:.1}% of January bees emerged before game-day {cutoff} (1 May of year 1)",
                frac * 100.0
            ),
            pass: total > 0 && frac < 0.05,
        });
    }
    assert_targets_met(
        report(
            "T9 colony composition in January of year 2 (KeeperAddsBoxes)",
            "< 5% of bees emerged before the previous 1 May",
            &verdicts,
        )
        .into_iter()
        .collect(),
    );
}

/// The monthly tables for every scenario and seed, in one place.
///
/// Not a target: this is the human-readable companion to the CSVs, and the
/// thing to read first when a target fails.
#[test]
#[ignore = "calibration report; run with --release --ignored --nocapture"]
fn calibration_report() {
    for scenario in [
        Scenario::Unmanaged1Box,
        Scenario::KeeperAddsBoxes,
        Scenario::NucOnFirstJune,
    ] {
        for seed in SEEDS {
            let rows = run(seed, scenario);
            print_monthly(&format!("{} seed {seed}", scenario.name()), &rows);
        }
    }
}

#[cfg(test)]
mod harness_tests {
    use super::*;

    /// The calendar helpers have to agree with the clock, or every month-scoped
    /// target reads the wrong days.
    #[test]
    fn calendar_helpers_match_the_clock() {
        use crate::sim::time::Clock;
        for month in (0..12).map(Month::from_index) {
            let day = day_of(month, 1);
            let clock = Clock {
                tick: day * TICKS_PER_DAY,
            };
            assert_eq!(clock.month(), month, "day {day}");
            assert_eq!(clock.total_days() / DAYS_PER_YEAR, 1);
        }
    }

    /// A short run must produce one row per game-day, each stamped with the day
    /// the clock was on, and each carrying a full day of temperature samples.
    #[test]
    fn a_run_yields_one_aligned_row_per_day() {
        let rows = run_colony(42, 3, Scenario::Unmanaged1Box);
        assert_eq!(rows.len(), 3);
        for (i, r) in rows.iter().enumerate() {
            assert_eq!(r.day, i as u64 + 1, "rows are off the daily rollover");
            assert_eq!(r.tick % TICKS_PER_DAY, 0, "row taken mid-day");
            assert!(r.counters.temp_samples > 0, "no temperatures sampled");
        }
    }

    /// The counters have to describe the same colony the state does: every bee
    /// that emerged, minus every one that died or swarmed, is the change in
    /// population.
    #[test]
    fn counters_balance_the_population() {
        let rows = run_colony(42, 4, Scenario::Unmanaged1Box);
        for pair in rows.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let gained = b.counters.bees_emerged as i64;
            let lost = b.counters.deaths.len() as i64;
            assert_eq!(
                b.population as i64 - a.population as i64,
                gained - lost,
                "day {} does not balance",
                b.day
            );
        }
    }
}
