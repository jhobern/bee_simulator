//! Per-day colony measurement: what the colony did today, and what it looked
//! like at the end of it.
//!
//! The simulation is full of flows that leave no trace in the state you can
//! read off a [`Hive`] — honey eaten by adults, honey burned for heat, brood
//! chilled, bees worn out — and those flows are exactly what has to be compared
//! with the literature. A colony that eats 1 kg over a winter and one that eats
//! 20 kg can hold identical stores on 1 September.
//!
//! So [`DayCounters`] sits on every hive, tallying those flows at the point
//! they happen, and [`DayStats`] freezes a day's worth of them beside the state
//! at the day's end. The counters are measurement only: nothing in this module
//! feeds back into the simulation, and no hook added for it consumes a random
//! number or changes an order of operations.
//!
//! Consumers:
//! - `crate::sim::calibration` (test-only) turns a run of `DayStats` into the
//!   calibration targets.
//! - G8's colony history and charts will read the same rows.

use serde::{Deserialize, Serialize};

use crate::sim::hive::Hive;
use crate::sim::interior::Cell;
use crate::sim::scale;
use crate::sim::time::{Clock, Month};

/// Why a bee left the colony's books.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeathCause {
    /// She reached the end of the lifespan she was born with.
    OldAge,
    /// The larder was empty and the colony paid its food debt in bees.
    Starved,
    /// She left with a swarm. Not a death — she is alive in a tree somewhere —
    /// but she is off this colony's books, so lifespan statistics must exclude
    /// her rather than record a short life.
    Swarmed,
}

/// One bee's whole adult life, recorded as she leaves the colony. Enough to
/// answer "how long did the bees that emerged in November live?", which is the
/// single clearest test of whether the model's time scale is right.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct BeeDeath {
    /// Tick she emerged as an adult.
    pub born: u64,
    /// Tick she died or left.
    pub died: u64,
    pub cause: DeathCause,
}

impl BeeDeath {
    /// Her adult life in real days (see [`scale::ticks_to_real_days`]).
    pub fn life_real_days(&self) -> f32 {
        scale::ticks_to_real_days(self.died.saturating_sub(self.born))
    }
}

/// Running tallies of everything the colony did today, reset at each daily
/// rollover (`App::record_day`).
///
/// Store amounts are in simulation **units**, kept as `f32` because several of
/// them are shares of a unit — the heating share of the adults' ration, for
/// instance, is a fraction of each unit eaten.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DayCounters {
    // --- income ---
    /// Nectar units the foragers actually got into comb.
    pub nectar_in: f32,
    /// Pollen units the foragers actually got into comb.
    pub pollen_in: f32,
    // --- outgoings (honey/nectar/syrup, in food units) ---
    /// The adults' own ration, excluding the extra burned for warmth.
    pub honey_adults: f32,
    /// The *extra* ration burned to hold the nest warm on a cold day — the
    /// share of each unit eaten that the cold-weather feed factor added.
    pub honey_heating: f32,
    /// Honey the nurses fed to open larvae as the carbohydrate half of brood
    /// food.
    pub honey_brood: f32,
    /// Honey spent secreting wax for freshly drawn comb.
    pub honey_wax: f32,
    /// Honey the house bees glazed over packed pollen to cure it into bee
    /// bread.
    pub honey_curing: f32,
    // --- outgoings (pollen, in pollen units) ---
    /// Pollen fed to open larvae.
    pub pollen_brood: f32,
    /// Pollen eaten by adults as their own protein upkeep.
    pub pollen_adults: f32,
    // --- population flow ---
    /// Brood cells that completed development today.
    pub brood_emerged: u32,
    /// Adults that actually joined the colony. Lower than `brood_emerged` once
    /// the colony is against `MAX_POP`.
    pub bees_emerged: u32,
    /// Every bee that left the books today, with her birth tick and why.
    pub deaths: Vec<BeeDeath>,
    /// Brood cells lost because the cluster could not hold the core warm.
    pub brood_chilled: u32,
    /// Brood cells lost because the nest overheated.
    pub brood_overheated: u32,
    /// Open larvae pulled out because there was no pollen to feed them.
    pub larvae_starved: u32,
    /// Swarms issued today, and the agents that left with them.
    pub swarms: u32,
    pub swarm_bees: u32,
    // --- temperatures, sampled once per economy step ---
    /// Outside air: lowest, highest and the sum/count behind the mean.
    pub out_temp_min: f32,
    pub out_temp_max: f32,
    pub out_temp_sum: f32,
    /// Box-air temperature inside the hive.
    pub nest_temp_min: f32,
    pub nest_temp_max: f32,
    /// Temperature at the brood core, which a cluster holds above the box air.
    pub core_temp_min: f32,
    pub core_temp_max: f32,
    /// Economy steps sampled, so the means can be taken.
    pub temp_samples: u32,
}

impl DayCounters {
    /// Record a bee leaving the colony's books.
    pub fn record_death(&mut self, born: u64, died: u64, cause: DeathCause) {
        self.deaths.push(BeeDeath { born, died, cause });
    }

    /// Take one temperature sample. Called from the economy step, which is the
    /// only place that knows the outside reading and the nest's response to it
    /// in the same breath.
    pub fn sample_temps(&mut self, outside: f32, nest: f32, core: f32) {
        if self.temp_samples == 0 {
            self.out_temp_min = outside;
            self.out_temp_max = outside;
            self.nest_temp_min = nest;
            self.nest_temp_max = nest;
            self.core_temp_min = core;
            self.core_temp_max = core;
        } else {
            self.out_temp_min = self.out_temp_min.min(outside);
            self.out_temp_max = self.out_temp_max.max(outside);
            self.nest_temp_min = self.nest_temp_min.min(nest);
            self.nest_temp_max = self.nest_temp_max.max(nest);
            self.core_temp_min = self.core_temp_min.min(core);
            self.core_temp_max = self.core_temp_max.max(core);
        }
        self.out_temp_sum += outside;
        self.temp_samples += 1;
    }

    /// Mean outside temperature over the day's samples.
    pub fn out_temp_mean(&self) -> f32 {
        if self.temp_samples == 0 {
            0.0
        } else {
            self.out_temp_sum / self.temp_samples as f32
        }
    }

    /// Every food unit the colony consumed today, whatever it went on.
    pub fn food_used(&self) -> f32 {
        self.honey_adults
            + self.honey_heating
            + self.honey_brood
            + self.honey_wax
            + self.honey_curing
    }

    /// Every pollen unit the colony consumed today.
    pub fn pollen_used(&self) -> f32 {
        self.pollen_brood + self.pollen_adults
    }

    /// Bees that died (rather than flew off with a swarm) today.
    pub fn died(&self, cause: DeathCause) -> usize {
        self.deaths.iter().filter(|d| d.cause == cause).count()
    }
}

/// Real-day age bands for the adult population, chosen to match how the
/// literature splits a colony: a bee is a house bee for her first three weeks,
/// a forager for the few weeks after that, and anything past two months is a
/// long-lived "winter bee" (the diutinus caste). The bands therefore read
/// directly as "is the colony's age structure plausible for the season?".
pub const AGE_BAND_HOUSE_DAYS: f32 = 21.0;
pub const AGE_BAND_FORAGER_DAYS: f32 = 60.0;

/// One hive, one game-day: the state at the end of it and the flows through it.
///
/// Deliberately a plain data row. It is written to CSV by the calibration
/// harness, and is what G8's charts will plot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DayStats {
    /// Game-day since the start of the run.
    pub day: u64,
    pub month: Month,
    /// Tick the row was taken at.
    pub tick: u64,

    // --- adults ---
    pub population: usize,
    /// Agents under [`AGE_BAND_HOUSE_DAYS`] real days old.
    pub agents_house: usize,
    /// Agents between the two band edges — foraging age.
    pub agents_forager: usize,
    /// Agents over [`AGE_BAND_FORAGER_DAYS`] real days old.
    pub agents_old: usize,
    /// Live agents grouped by the game-day they emerged, ascending.
    ///
    /// A compact histogram rather than a per-bee list: it is a few dozen
    /// entries at most, it survives serialisation cheaply, and it answers the
    /// one question the age bands cannot — "what fraction of this colony was
    /// born before such-and-such a date?", which is how an inverted annual
    /// cycle shows itself.
    pub live_by_birth_day: Vec<(u64, u32)>,

    // --- brood ---
    pub eggs: u32,
    pub larvae: u32,
    pub capped: u32,

    // --- stores, in units ---
    pub honey: u32,
    pub nectar: u32,
    pub pollen: u32,
    pub bread: u32,
    pub syrup: u32,
    /// Cells holding pollen or bee bread, as opposed to units of it.
    pub pollen_cells: u32,

    // --- comb ---
    pub comb: u32,
    pub bare: u32,
    pub boxes: usize,

    // --- environment ---
    pub out_temp_min: f32,
    pub out_temp_mean: f32,
    pub out_temp_max: f32,
    pub nest_temp_min: f32,
    pub nest_temp_max: f32,
    pub core_temp_min: f32,
    pub core_temp_max: f32,

    /// The day's flows.
    pub counters: DayCounters,
}

impl DayStats {
    /// All brood cells, whatever the stage.
    pub fn brood(&self) -> u32 {
        self.eggs + self.larvae + self.capped
    }

    /// Real bees this colony stands for.
    pub fn real_bees(&self) -> f32 {
        scale::real_bees(self.population)
    }

    /// Real brood cells this colony stands for — the 30,000–40,000-at-peak
    /// figure the literature quotes.
    pub fn real_brood_cells(&self) -> f32 {
        scale::real_cells(self.brood())
    }

    /// Brood cells per adult bee, both converted to real-world counts. A real
    /// colony at its peak carries roughly half to one brood cell per adult.
    pub fn brood_per_adult(&self) -> f32 {
        let adults = self.real_bees();
        if adults <= 0.0 {
            0.0
        } else {
            self.real_brood_cells() / adults
        }
    }

    /// Food stores (honey, nectar and fed syrup) in kilograms.
    pub fn food_kg(&self) -> f32 {
        scale::honey_kg((self.honey + self.nectar + self.syrup) as f32)
    }

    /// Live agents that emerged before game-day `day`.
    pub fn born_before(&self, day: u64) -> u32 {
        self.live_by_birth_day
            .iter()
            .filter(|(d, _)| *d < day)
            .map(|(_, n)| *n)
            .sum()
    }
}

impl Hive {
    /// Freeze this colony's state and the day's counters into one row.
    ///
    /// Reads [`Hive::prev_day`], so it must be called just after a daily
    /// rollover, when that holds the day just finished.
    pub fn day_stats(&self, clock: &Clock) -> DayStats {
        let tick = clock.tick;
        let house = scale::real_days(AGE_BAND_HOUSE_DAYS);
        let forager = scale::real_days(AGE_BAND_FORAGER_DAYS);
        let (mut agents_house, mut agents_forager, mut agents_old) = (0, 0, 0);
        let mut by_birth: Vec<(u64, u32)> = Vec::new();
        for bee in &self.bees {
            let age = tick.saturating_sub(bee.born);
            if age < house {
                agents_house += 1;
            } else if age < forager {
                agents_forager += 1;
            } else {
                agents_old += 1;
            }
            let born_day = bee.born / crate::sim::time::TICKS_PER_DAY;
            match by_birth.binary_search_by_key(&born_day, |(d, _)| *d) {
                Ok(i) => by_birth[i].1 += 1,
                Err(i) => by_birth.insert(i, (born_day, 1)),
            }
        }
        let pollen_cells = self
            .frames
            .iter()
            .flat_map(|f| f.cells.iter())
            .filter(|c| matches!(c, Cell::Pollen(_) | Cell::BeeBread(_)))
            .count() as u32;
        let c = &self.counts;
        let d = &self.prev_day;
        DayStats {
            day: clock.total_days(),
            month: clock.month(),
            tick,
            population: self.bees.len(),
            agents_house,
            agents_forager,
            agents_old,
            live_by_birth_day: by_birth,
            eggs: c.eggs,
            larvae: c.larvae,
            capped: c.capped,
            honey: c.honey,
            nectar: c.nectar,
            pollen: c.pollen,
            bread: c.bread,
            syrup: c.syrup,
            pollen_cells,
            comb: c.comb,
            bare: c.bare,
            boxes: self.boxes(),
            out_temp_min: d.out_temp_min,
            out_temp_mean: d.out_temp_mean(),
            out_temp_max: d.out_temp_max,
            nest_temp_min: d.nest_temp_min,
            nest_temp_max: d.nest_temp_max,
            core_temp_min: d.core_temp_min,
            core_temp_max: d.core_temp_max,
            counters: d.clone(),
        }
    }
}
