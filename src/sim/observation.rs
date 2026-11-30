//! Fog of information: what the beekeeper *knows* about a colony, as opposed to
//! what is actually true inside it.
//!
//! The simulation always computes a colony's real state in full detail. This
//! module is the lens the player sees it through. A colony is only ever read
//! directly by opening it up — an [`Observation::inspect`] — which takes a
//! [`Snapshot`] of the truth and costs real working time. Between visits the
//! player gets a *projection*: the last snapshot dead-reckoned forward using the
//! trend between the last two visits, with a confidence band that widens the
//! longer it has been since anyone looked.
//!
//! Nothing here reads the colony's current state. That is the point: the number
//! on screen is the beekeeper's belief, and it can be wrong. Opening a hive to
//! find it is not what you expected is the core of the game.
//!
//! Sensors ([`Observation::scale`], [`Observation::counter`]) are the upgrade
//! axis. They don't make a colony more productive — they make it *legible*,
//! narrowing or eliminating the band on one measurement without a visit.

use serde::{Deserialize, Serialize};

use crate::sim::time::TICKS_PER_DAY;

mod crowding;
mod thermal;
pub(crate) use crowding::automatic_harvest_candidate;
pub use crowding::{CrowdingObserved, SpaceObserved, harvest_space_advice};
pub use thermal::{TemperatureSite, ThermalObserved};

/// How fast a reading goes stale, in game-days. Confidence follows
/// `1 / (1 + days / STALE_TAU)`, so a reading is worth half its original
/// confidence after this long.
pub const STALE_TAU: f32 = 5.0;

/// How much of its own value a projection can drift per game-day, per measure.
/// These set how quickly the confidence band opens up, and they are staggered
/// deliberately: brood goes dark first (it turns over in five days end to end,
/// `EGG_TICKS + LARVA_TICKS + CAPPED_TICKS`), then stores, and population last.
/// So an ageing row fades one column at a time rather than all at once, and the
/// order it fades in tells the player what they no longer know.
const POP_DRIFT_PER_DAY: f32 = 0.05;
const FOOD_DRIFT_PER_DAY: f32 = 0.06;
const BROOD_DRIFT_PER_DAY: f32 = 0.10;

/// A band never opens wider than this multiple of the projected value — past
/// that the reading is reported as [`Estimate::Unknown`] instead, since a
/// "somewhere between nothing and double" figure is not information.
const BAND_USELESS_AT: f32 = 0.75;

/// How precisely an entrance counter pins the population, as a fraction of the
/// count. It watches flight traffic continuously, so unlike a projection it
/// never goes stale — but it only ever sees foragers leaving and returning, so
/// it infers colony strength rather than measuring it.
///
/// Simplification worth revisiting: a real counter also has a fixed calibration
/// error per installation, so two hives would read consistently differently.
/// Here the band is centred honestly on the true count.
const COUNTER_PRECISION: f32 = 0.12;

/// A hands-on reading of a colony's true state, taken when the player opens the
/// hive. This is the only place the truth is ever copied out for the player.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    /// The tick this reading was taken at.
    pub tick: u64,
    pub population: f32,
    /// Food stores in units (honey plus nectar).
    pub food: f32,
    /// Brood in cells: eggs, larvae and capped together.
    pub brood: f32,
    /// Empty drawn cells — the room the queen has left to lay into, and the
    /// leading indicator of swarming.
    pub laying_room: f32,
    /// Whole-hive unoccupied cells (including foundation still needing drawing).
    /// Recorded only by a full inspection.
    #[serde(default)]
    pub storage_room: Option<f32>,
    /// Whether the colony had a laying queen when it was opened.
    pub queenright: bool,
    /// Whether the brood nest was short of pollen when it was opened — thin
    /// beebread round the brood, the queen held back. Syrup can't fix this; a
    /// pollen patty can.
    pub pollen_short: bool,
    /// Detailed space is known only after a full inspection, never inferred for old saves.
    #[serde(default)]
    pub crowding: Option<CrowdingObserved>,
    /// Point readings and brood presence, recorded only by a full inspection.
    #[serde(default)]
    pub thermal: Option<ThermalObserved>,
}

/// One projected measurement: a value, the half-width of its confidence band,
/// and how much the reading is worth (1 = just measured, 0 = worthless).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Estimate {
    /// Never inspected, or the band has opened so wide the figure says nothing.
    Unknown,
    Known {
        value: f32,
        band: f32,
        confidence: f32,
    },
}

impl Estimate {
    /// The low end of the confidence band, floored at zero.
    pub fn low(self) -> Option<f32> {
        match self {
            Estimate::Unknown => None,
            Estimate::Known { value, band, .. } => Some((value - band).max(0.0)),
        }
    }

    /// The high end of the confidence band.
    pub fn high(self) -> Option<f32> {
        match self {
            Estimate::Unknown => None,
            Estimate::Known { value, band, .. } => Some(value + band),
        }
    }

    pub fn value(self) -> Option<f32> {
        match self {
            Estimate::Unknown => None,
            Estimate::Known { value, .. } => Some(value),
        }
    }

    pub fn confidence(self) -> f32 {
        match self {
            Estimate::Unknown => 0.0,
            Estimate::Known { confidence, .. } => confidence,
        }
    }

    /// True when the reading is precise enough to act on without checking.
    pub fn is_firm(self) -> bool {
        self.confidence() >= 0.75
    }

    /// The figure as the player sees it: a bare number when it was just
    /// measured, a `~value ±band` otherwise, or `?` when nothing is known.
    pub fn label(self) -> String {
        self.label_with(|v| format!("{}", v.round() as i64))
    }

    /// [`Estimate::label`] in whatever unit the reading is really in.
    ///
    /// The dashboards show stores in kilograms and strength in frames of bees
    /// (see [`crate::units`]), and a band is only worth printing when it is
    /// visible at that unit's precision: "≈18 kg" with a band of 40 g is a
    /// firm reading however many units the 40 g is. So the band is shown only
    /// when the top and bottom of it format differently from the middle, which
    /// makes the rule follow the formatter rather than guessing a threshold.
    pub fn label_with(self, fmt: impl Fn(f32) -> String) -> String {
        match self {
            Estimate::Unknown => "?".to_string(),
            Estimate::Known { value, band, .. } => {
                let mid = fmt(value);
                if fmt((value - band).max(0.0)) == mid && fmt(value + band) == mid {
                    mid
                } else {
                    format!("~{mid} \u{00b1}{}", fmt(band))
                }
            }
        }
    }

    /// [`Estimate::label_with`] with the unit written after it — "≈18.2 ±4.1
    /// kg". An unknown reading stays a bare "?", since "? kg" claims to know
    /// what is being measured when nothing is.
    pub fn label_with_unit(self, fmt: impl Fn(f32) -> String, unit: &str) -> String {
        match self {
            Estimate::Unknown => "?".to_string(),
            _ => format!("{} {unit}", self.label_with(fmt)),
        }
    }

    /// Build a projection, collapsing to [`Estimate::Unknown`] once the band is
    /// too wide to mean anything.
    fn new(value: f32, band: f32, confidence: f32) -> Estimate {
        let value = value.max(0.0);
        if band > value.max(1.0) * BAND_USELESS_AT {
            return Estimate::Unknown;
        }
        Estimate::Known {
            value,
            band,
            confidence,
        }
    }

    /// A reading taken directly off an instrument: exact, and it never goes
    /// stale because the instrument is still fitted.
    fn measured(value: f32) -> Estimate {
        Estimate::Known {
            value: value.max(0.0),
            band: 0.0,
            confidence: 1.0,
        }
    }

    /// A reading from an instrument that infers rather than measures: current,
    /// never stale, but only good to `precision` of the value.
    fn instrument(value: f32, precision: f32) -> Estimate {
        let value = value.max(0.0);
        Estimate::Known {
            value,
            band: value * precision,
            confidence: 0.85,
        }
    }
}

/// Everything the player knows about one colony, and the instruments fitted to
/// it. Lives on the [`Hive`](crate::sim::Hive) alongside the truth, but is only
/// ever written by an inspection or a sensor read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Observation {
    /// The most recent inspection.
    pub last: Option<Snapshot>,
    /// The inspection before that, kept so two visits establish a *trend*. A
    /// colony you have seen twice can be projected forward; one you have seen
    /// once can only be assumed static, so its band opens much faster.
    pub prev: Option<Snapshot>,
    /// A hive scale under the floor: reports stores exactly, without a visit.
    pub scale: bool,
    /// An entrance counter: narrows the population band, sees nothing else.
    pub counter: bool,
    #[serde(default)]
    pub managed_instruments: bool,
    #[serde(default)]
    pub gateway: bool,
    #[serde(default)]
    pub sensor: Option<Snapshot>,
    #[serde(default)]
    pub quick: Option<QuickReading>,
    #[serde(default)]
    pub history: Vec<InspectionRecord>,
    #[serde(default)]
    pub notebook: String,
    #[serde(default)]
    pub marked_queen: Option<u64>,
    #[serde(default)]
    pub sensor_low_stores: bool,
    #[serde(default)]
    pub queen_sighting: Option<QueenSighting>,
    #[serde(default)]
    pub probes: Vec<Option<Probe>>,
    #[serde(default)]
    pub acoustic: bool,
    #[serde(default)]
    pub acoustic_reading: Option<AcousticReading>,
    #[serde(default)]
    pub acoustic_alerted: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Probe {
    pub reading: Option<ProbeReading>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct ProbeReading {
    pub tick: u64,
    pub temperature: f32,
    /// There is no relative-humidity model. This is a coarse uncapped-nectar
    /// moisture-load indicator, not an invented %RH measurement.
    pub moist: bool,
    /// Bounds on occupied brood cells, deliberately quantised per box.
    pub brood_low: f32,
    pub brood_high: f32,
    pub capacity: f32,
    /// Missing in legacy readings: do not guess which temperature was measured.
    #[serde(default)]
    pub temperature_site: Option<TemperatureSite>,
}

impl ProbeReading {
    pub fn brood(self, now: u64) -> Estimate {
        let days = now.saturating_sub(self.tick) as f32 / TICKS_PER_DAY as f32;
        let value = (self.brood_low + self.brood_high) * 0.5;
        Estimate::new(
            value,
            (self.brood_high - self.brood_low) * 0.5
                + self.capacity.max(1.0) * BROOD_DRIFT_PER_DAY * days,
            0.7 / (1.0 + days / STALE_TAU),
        )
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct AcousticReading {
    pub tick: u64,
    pub queenless: bool,
    pub swarm_risk: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct ColonyProjection {
    pub population: Estimate,
    pub food: Estimate,
    pub brood: Estimate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForecastReadiness {
    NeedsVisits { collected: usize, next_visit: u64 },
    Stale,
    Uncertain,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct QueenSighting {
    pub tick: u64,
    pub queen: super::Queen,
    pub marked: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct QuickReading {
    pub tick: u64,
    pub population: f32,
    pub food: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct InspectionRecord {
    pub reading: QuickReading,
    pub brood: Option<f32>,
    pub queen: Option<super::Queen>,
    #[serde(default)]
    pub thermal: Option<ThermalObserved>,
}

impl Observation {
    pub fn has_instruments(&self) -> bool {
        self.scale || self.counter || self.acoustic || self.probes.iter().any(Option::is_some)
    }

    /// A bounded quadratic extrapolation from recorded visits only. Nearly
    /// simultaneous visits cannot establish acceleration. Curvature increases
    /// the uncertainty rather than pretending three points predict the future.
    pub fn forecast(&self, now: u64) -> ColonyProjection {
        self.forecast_with_readiness(now).0
    }

    pub fn forecast_with_readiness(&self, now: u64) -> (ColonyProjection, [ForecastReadiness; 3]) {
        let estimate = |pick: fn(&InspectionRecord) -> Option<f32>, drift: f32| {
            let mut points = Vec::new();
            for record in self.history.iter().rev() {
                let tick = record.reading.tick;
                if tick > now
                    || points
                        .last()
                        .is_some_and(|&(t, _)| t < tick + TICKS_PER_DAY / 2)
                {
                    continue;
                }
                if let Some(value) = pick(record) {
                    points.push((tick, value));
                    if points.len() == 3 {
                        break;
                    }
                }
            }
            if points.len() < 3 {
                return (
                    Estimate::Unknown,
                    ForecastReadiness::NeedsVisits {
                        collected: points.len(),
                        next_visit: points.first().map_or(0, |&(t, _)| t + TICKS_PER_DAY / 2),
                    },
                );
            }
            let [(t2, y2), (t1, y1), (t0, y0)] = [points[0], points[1], points[2]];
            let day = TICKS_PER_DAY as f32;
            let a = (t1 - t0) as f32 / day;
            let b = (t2 - t1) as f32 / day;
            let age = (now - t2) as f32 / day;
            if age > 2.0 {
                return (Estimate::Unknown, ForecastReadiness::Stale);
            }
            let slope = (y2 - y1) / b;
            let acceleration = 2.0 * (slope - (y1 - y0) / a) / (a + b);
            let curve = 0.5 * acceleration * age * (b + age);
            let value = (y2 + slope * age + curve).max(0.0);
            let band = y2.max(value).max(1.0) * drift * age + curve.abs();
            let estimate = Estimate::new(value, band, 1.0 / (1.0 + age / STALE_TAU));
            let readiness = if estimate == Estimate::Unknown {
                ForecastReadiness::Uncertain
            } else {
                ForecastReadiness::Ready
            };
            (estimate, readiness)
        };
        let (population, pop_state) = estimate(|r| Some(r.reading.population), POP_DRIFT_PER_DAY);
        let (food, food_state) = estimate(|r| Some(r.reading.food), FOOD_DRIFT_PER_DAY);
        let (brood, brood_state) = estimate(|r| r.brood, BROOD_DRIFT_PER_DAY);
        (
            ColonyProjection {
                population,
                food,
                brood,
            },
            [pop_state, food_state, brood_state],
        )
    }

    pub fn observe_queen(&mut self, tick: u64, queen: super::Queen) {
        self.queen_sighting = Some(QueenSighting {
            tick,
            queen,
            marked: self.marked_queen == Some(queen.id),
        });
    }

    pub fn last_queen_sighting(&self) -> Option<QueenSighting> {
        self.queen_sighting.or_else(|| {
            // Older saves kept sightings only in inspection history.
            self.history.iter().rev().find_map(|r| {
                r.queen.map(|queen| QueenSighting {
                    tick: r.reading.tick,
                    queen,
                    marked: self.marked_queen == Some(queen.id),
                })
            })
        })
    }

    /// Record a hands-on reading, pushing the previous one back to form a trend.
    pub fn inspect(&mut self, snap: Snapshot) {
        self.prev = self.last;
        self.last = Some(snap);
    }

    /// Whether this colony has ever been opened.
    pub fn seen(&self) -> bool {
        self.last.is_some()
    }

    /// Game-days since the last inspection, or `None` if never inspected.
    pub fn days_since(&self, now: u64) -> Option<f32> {
        self.last
            .map(|s| now.saturating_sub(s.tick) as f32 / TICKS_PER_DAY as f32)
    }

    /// How much the last reading is still worth, from 1 (just taken) to 0.
    /// A colony seen only once decays faster, because there is no trend to
    /// project along — the figure is just "what it was when I looked".
    pub fn confidence(&self, now: u64) -> f32 {
        let Some(days) = self.days_since(now) else {
            return 0.0;
        };
        let tau = if self.prev.is_some() {
            STALE_TAU
        } else {
            STALE_TAU * 0.6
        };
        1.0 / (1.0 + days / tau)
    }

    /// The per-day trend for one measure, from the gap between the last two
    /// inspections. Returns 0 when there is only one reading to go on.
    fn rate(&self, pick: fn(&Snapshot) -> f32) -> f32 {
        let (Some(last), Some(prev)) = (self.last, self.prev) else {
            return 0.0;
        };
        let dt = last.tick.saturating_sub(prev.tick) as f32 / TICKS_PER_DAY as f32;
        if dt < 0.5 {
            return 0.0;
        }
        (pick(&last) - pick(&prev)) / dt
    }

    /// Dead-reckon one measure forward from the last snapshot along its measured
    /// trend, widening the band by `drift` of the value per day elapsed.
    fn project(&self, now: u64, pick: fn(&Snapshot) -> f32, drift: f32) -> Estimate {
        let (Some(last), Some(days)) = (self.last, self.days_since(now)) else {
            return Estimate::Unknown;
        };
        let value = (pick(&last) + self.rate(pick) * days).max(0.0);
        // The band opens around the *projection*, and a projection that has run
        // a long way from its anchor is itself suspect, so scale by whichever of
        // the two is larger.
        let anchor = pick(&last).max(value);
        let band = anchor * drift * days;
        Estimate::new(value, band, self.confidence(now))
    }

    /// Projected adult population, from the last visit alone. See
    /// [`Observation::population_measured`] for the reading a fitted counter
    /// gives.
    pub fn population(&self, now: u64) -> Estimate {
        if let Some(q) = self
            .quick
            .filter(|q| self.last.is_none_or(|s| q.tick > s.tick))
        {
            return Self::cached(now, q.tick, q.population, POP_DRIFT_PER_DAY, 0.0);
        }
        self.project(now, |s| s.population, POP_DRIFT_PER_DAY)
    }

    /// Adult population as the player sees it, given `true_pop` from the hive's
    /// own entrance counter.
    ///
    /// Instruments and inspections fail in opposite directions, which is the
    /// point of having both: an inspection is *exact but instantly stale*, while
    /// a counter is *imprecise but never stale*. So a wired colony always reads
    /// roughly right, and you still have to open it to learn anything a counter
    /// cannot see — brood, and whether there is still a queen.
    pub fn population_measured(&self, now: u64, true_pop: f32) -> Estimate {
        if self.counter {
            if self.managed_instruments && !self.gateway {
                self.sensor.map_or_else(
                    || self.population(now),
                    |s| {
                        Self::cached(
                            now,
                            s.tick,
                            s.population,
                            POP_DRIFT_PER_DAY,
                            COUNTER_PRECISION,
                        )
                    },
                )
            } else {
                Estimate::instrument(true_pop, COUNTER_PRECISION)
            }
        } else {
            self.population(now)
        }
    }

    /// Projected food stores, in units. A fitted scale replaces this with a
    /// direct reading — see [`Observation::food_measured`].
    pub fn food(&self, now: u64) -> Estimate {
        if let Some(q) = self
            .quick
            .filter(|q| self.last.is_none_or(|s| q.tick > s.tick))
        {
            return Self::cached(now, q.tick, q.food, FOOD_DRIFT_PER_DAY, 0.0);
        }
        self.project(now, |s| s.food, FOOD_DRIFT_PER_DAY)
    }

    /// Food stores as the player sees them, given `true_food` from the hive's
    /// own scale. Passing the truth in is deliberate: a scale really does report
    /// the current weight, and it is the only measure that works this way.
    pub fn food_measured(&self, now: u64, true_food: f32) -> Estimate {
        if self.scale {
            if self.managed_instruments && !self.gateway {
                self.sensor.map_or_else(
                    || self.food(now),
                    |s| Self::cached(now, s.tick, s.food, FOOD_DRIFT_PER_DAY, 0.0),
                )
            } else {
                Estimate::measured(true_food)
            }
        } else {
            self.food(now)
        }
    }

    /// Projected brood in cells.
    pub fn brood(&self, now: u64) -> Estimate {
        if !self.probes.is_empty() && self.probes.iter().all(Option::is_some) {
            let mut value = 0.0;
            let mut band = 0.0;
            let mut confidence: f32 = 1.0;
            for probe in self.probes.iter().flatten() {
                let Some(reading) = probe.reading else {
                    return self.project(now, |s| s.brood, BROOD_DRIFT_PER_DAY);
                };
                let Estimate::Known {
                    value: v,
                    band: b,
                    confidence: c,
                } = reading.brood(now)
                else {
                    return self.project(now, |s| s.brood, BROOD_DRIFT_PER_DAY);
                };
                value += v;
                band += b;
                confidence = confidence.min(c);
            }
            return Estimate::new(value, band, confidence);
        }
        self.project(now, |s| s.brood, BROOD_DRIFT_PER_DAY)
    }

    fn cached(now: u64, tick: u64, value: f32, drift: f32, precision: f32) -> Estimate {
        let days = now.saturating_sub(tick) as f32 / TICKS_PER_DAY as f32;
        Estimate::new(
            value,
            value * (precision + drift * days),
            1.0 / (1.0 + days / STALE_TAU),
        )
    }

    /// Projected empty drawn cells — how much room the queen has left.
    pub fn laying_room(&self, now: u64) -> Estimate {
        self.project(now, |s| s.laying_room, BROOD_DRIFT_PER_DAY)
    }

    pub fn storage_room(&self, now: u64) -> Estimate {
        let Some((tick, room)) = self
            .last
            .and_then(|s| s.storage_room.map(|room| (s.tick, room)))
        else {
            return Estimate::Unknown;
        };
        Self::cached(now, tick, room, BROOD_DRIFT_PER_DAY, 0.0)
    }

    /// How many days the colony could feed itself on what the beekeeper believes
    /// it is holding, taking the pessimistic end of both bands.
    ///
    /// `None` when either figure is unknown — an unmeasured colony raises no
    /// flag at all, which is the point: the dashboard reports the beekeeper's
    /// picture, blind spots included.
    pub fn days_of_food(&self, now: u64, true_food: f32, true_pop: f32) -> Option<f32> {
        let food = self.food_measured(now, true_food).low()?;
        let pop = self.population_measured(now, true_pop).high()?;
        let burn = pop * FOOD_PER_BEE_DAY;
        if burn <= 0.0 {
            return None;
        }
        Some(food / burn)
    }

    /// Last known queen status and how old that knowledge is. A queen can fail
    /// or leave with a swarm at any time, so this is belief, not fact — which is
    /// exactly why it is worth driving out to check.
    pub fn queenright(&self, now: u64) -> Option<(bool, f32)> {
        let last = self.last?;
        Some((last.queenright, self.days_since(now).unwrap_or(0.0)))
    }
}

/// A flag raised by reading the projections — never by reading the truth. These
/// are what the player triages on, and they can be both wrong and missing: a
/// colony nobody has looked at in a fortnight raises nothing at all, because
/// there is nothing to raise it from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Concern {
    SuspectedQueenless,
    SwarmRisk,
    /// Never opened. No idea what is in there.
    Unseen,
    /// The last reading is too old to act on.
    Stale,
    /// Projected stores are low enough to be worth a look.
    LowStores,
    /// Projected laying room is nearly gone — swarm risk.
    Crowded,
    /// Last inspected storage space is nearly gone.
    StorageFull,
    /// Known queenless at the last visit.
    Queenless,
    /// The brood was short of pollen at the last visit.
    PollenShort,
    BroodCold,
    BroodHot,
}

impl Concern {
    pub fn label(self) -> &'static str {
        match self {
            Concern::SuspectedQueenless => "queenless sound?",
            Concern::SwarmRisk => "swarm piping?",
            Concern::Unseen => "never opened",
            Concern::Stale => "stale",
            Concern::LowStores => "stores low?",
            Concern::Crowded => "laying space low?",
            Concern::StorageFull => "storage space low?",
            Concern::Queenless => "queenless",
            Concern::PollenShort => "pollen short",
            Concern::BroodCold => "brood cold (recorded)",
            Concern::BroodHot => "brood hot (recorded)",
        }
    }

    /// Sort key for triage: the lower the number, the sooner you should go.
    pub fn urgency(self) -> u8 {
        match self {
            Concern::SuspectedQueenless => 0,
            Concern::SwarmRisk => 3,
            Concern::Queenless => 0,
            Concern::LowStores => 1,
            Concern::BroodCold | Concern::BroodHot => 1,
            Concern::PollenShort => 2,
            Concern::Crowded | Concern::StorageFull => 3,
            Concern::Unseen => 4,
            Concern::Stale => 5,
        }
    }
}

/// Days of food in hand below which a colony is worth a trip.
///
/// Measured in *days the colony can feed itself for*, not in bare units, so the
/// flag means the same thing for a 2,000-bee nucleus as for a 30,000-bee
/// production hive — a big colony eats through a big store fast. Compared
/// against the low end of the confidence band, so a vague reading raises the
/// flag early: not knowing is itself a reason to go and look.
pub(crate) const LOW_STORES_DAYS: f32 = 12.0;
/// What one bee eats a day, in honey units. Shared with the colony model rather
/// than repeated, so retuning the burn rate can't leave the dashboard reckoning
/// days of food on a stale figure.
const FOOD_PER_BEE_DAY: f32 = crate::sim::hive::FEED_PER_BEE_DAY;
/// Empty drawn cells below which a colony is projected to be running out of room.
pub(crate) const CROWDED_CELLS: f32 = 300.0;
/// Days after which a reading is flagged as stale regardless of what it says.
const STALE_DAYS: f32 = 8.0;

impl Observation {
    /// Everything worth flagging about this colony, most urgent first. Derived
    /// purely from the projections, so it inherits all of their blind spots.
    pub fn concerns(&self, now: u64, true_food: f32, true_pop: f32) -> Vec<Concern> {
        let mut out = self.thermal_concerns(now);
        if let Some(reading) = self
            .acoustic_reading
            .filter(|r| self.acoustic && now.saturating_sub(r.tick) < TICKS_PER_DAY)
        {
            if reading.queenless {
                out.push(Concern::SuspectedQueenless);
            }
            if reading.swarm_risk {
                out.push(Concern::SwarmRisk);
            }
        }
        if !self.seen() {
            out.push(Concern::Unseen);
        }
        if let Some((false, _)) = self.queenright(now) {
            out.push(Concern::Queenless);
        }
        if let Some(days) = self.days_of_food(now, true_food, true_pop)
            && days < LOW_STORES_DAYS
        {
            out.push(Concern::LowStores);
        }
        if self.last.is_some_and(|s| s.pollen_short) {
            out.push(Concern::PollenShort);
        }
        if let Some(low) = self.laying_room(now).low()
            && low < CROWDED_CELLS
        {
            out.push(Concern::Crowded);
        }
        if let Some(low) = self.storage_room(now).low()
            && low < CROWDED_CELLS
        {
            out.push(Concern::StorageFull);
        }
        if self.days_since(now).is_some_and(|d| d >= STALE_DAYS) {
            out.push(Concern::Stale);
        }
        out.sort_by_key(|c| c.urgency());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_snapshots_do_not_invent_storage_space() {
        let mut encoded = serde_json::to_value(snap(0, 1000.0, 1000.0)).unwrap();
        encoded.as_object_mut().unwrap().remove("storage_room");
        let snapshot: Snapshot = serde_json::from_value(encoded).unwrap();
        let mut obs = Observation::default();
        obs.inspect(snapshot);
        assert_eq!(obs.storage_room(0), Estimate::Unknown);
        assert!(!obs.concerns(0, 0.0, 0.0).contains(&Concern::StorageFull));
    }

    #[test]
    fn projection_readiness_uses_the_same_field_specific_spaced_readings() {
        let mut obs = Observation::default();
        for tick in [0, TICKS_PER_DAY / 4, TICKS_PER_DAY / 2] {
            obs.history.push(InspectionRecord {
                reading: QuickReading {
                    tick,
                    food: 100.0,
                    population: 1000.0,
                },
                brood: None,
                queen: None,
                thermal: None,
            });
        }
        let (_, readiness) = obs.forecast_with_readiness(TICKS_PER_DAY);
        assert_eq!(
            readiness[0],
            ForecastReadiness::NeedsVisits {
                collected: 2,
                next_visit: TICKS_PER_DAY
            }
        );
        assert_eq!(
            readiness[2],
            ForecastReadiness::NeedsVisits {
                collected: 0,
                next_visit: 0
            }
        );
        obs.history.push(InspectionRecord {
            reading: QuickReading {
                tick: TICKS_PER_DAY,
                food: 100.0,
                population: 1000.0,
            },
            brood: Some(200.0),
            queen: None,
            thermal: None,
        });
        let (projection, readiness) = obs.forecast_with_readiness(2 * TICKS_PER_DAY);
        assert!(projection.food.value().is_some());
        assert_eq!(readiness[1], ForecastReadiness::Ready);
        assert!(matches!(
            readiness[2],
            ForecastReadiness::NeedsVisits { collected: 1, .. }
        ));
        let (projection, readiness) = obs.forecast_with_readiness(4 * TICKS_PER_DAY);
        assert_eq!(projection.food, Estimate::Unknown);
        assert_eq!(readiness[1], ForecastReadiness::Stale);
        for record in &mut obs.history {
            record.reading.food = if record.reading.tick == TICKS_PER_DAY / 2 {
                1000.0
            } else {
                0.0
            };
        }
        let (projection, readiness) = obs.forecast_with_readiness(2 * TICKS_PER_DAY);
        assert_eq!(projection.food, Estimate::Unknown);
        assert_eq!(readiness[1], ForecastReadiness::Uncertain);
    }

    fn snap(tick: u64, population: f32, food: f32) -> Snapshot {
        Snapshot {
            tick,
            population,
            food,
            brood: 400.0,
            laying_room: 900.0,
            storage_room: None,
            crowding: None,
            thermal: None,
            queenright: true,
            pollen_short: false,
        }
    }

    const DAY: u64 = TICKS_PER_DAY;

    #[test]
    fn curvature_forecasts_use_three_spaced_records_and_grow_uncertainty() {
        let mut obs = Observation::default();
        for (day, value) in [(0, 1000.0), (1, 1100.0), (2, 1300.0)] {
            obs.history.push(InspectionRecord {
                reading: QuickReading {
                    tick: day * DAY,
                    population: value,
                    food: value,
                },
                brood: None,
                queen: None,
                thermal: None,
            });
        }
        let next = obs.forecast(3 * DAY);
        assert_eq!(
            next.food.value(),
            Some(1600.0),
            "curvature, not the 1500 linear estimate"
        );
        assert_eq!(
            next.brood,
            Estimate::Unknown,
            "quick readings reveal no brood"
        );
        assert!(
            next.food.low().unwrap() < 1500.0,
            "curvature costs confidence"
        );
        assert!(obs.forecast(4 * DAY).food.confidence() < next.food.confidence());
        assert_eq!(obs.forecast(4 * DAY + 1).food, Estimate::Unknown);
        // Live sensor truth and snapshots cannot enter this projection.
        obs.scale = true;
        obs.gateway = true;
        obs.sensor = Some(snap(3 * DAY, 9.0, 9.0));
        obs.last = obs.sensor;
        assert_eq!(obs.forecast(3 * DAY).food, next.food);
        obs.history.push(*obs.history.last().unwrap());
        assert_eq!(
            obs.forecast(3 * DAY).food,
            next.food,
            "duplicates do not add evidence"
        );
    }

    #[test]
    fn projections_need_three_full_brood_readings_and_do_not_use_future_records() {
        let mut obs = Observation::default();
        for day in 0..3 {
            obs.history.push(InspectionRecord {
                reading: QuickReading {
                    tick: day * DAY,
                    population: 1000.0,
                    food: 500.0,
                },
                brood: Some(200.0),
                queen: None,
                thermal: None,
            });
        }
        assert_eq!(obs.forecast(DAY).brood, Estimate::Unknown);
        assert_eq!(obs.forecast(3 * DAY).brood.value(), Some(200.0));
        obs.history[1].brood = None;
        assert_eq!(obs.forecast(3 * DAY).brood, Estimate::Unknown);
        obs.history[1].reading.tick = 2 * DAY;
        assert_eq!(obs.forecast(3 * DAY).population, Estimate::Unknown);
    }

    #[test]
    fn empty_probe_readings_do_not_forecast_zero_brood_indefinitely() {
        let reading = ProbeReading {
            tick: DAY,
            temperature: 20.0,
            moist: false,
            brood_low: 0.0,
            brood_high: 0.0,
            capacity: 1000.0,
            temperature_site: None,
        };
        assert_eq!(reading.brood(DAY).value(), Some(0.0));
        assert_eq!(reading.brood(2 * DAY), Estimate::Unknown);
        let mut obs = Observation {
            acoustic: true,
            acoustic_reading: Some(AcousticReading {
                tick: DAY,
                queenless: true,
                swarm_risk: true,
            }),
            ..Default::default()
        };
        assert!(
            obs.concerns(DAY, 0.0, 0.0)
                .contains(&Concern::SuspectedQueenless)
        );
        assert_eq!(
            obs.queenright(DAY),
            None,
            "sound cannot assert queen status"
        );
        assert!(
            !obs.concerns(2 * DAY, 0.0, 0.0)
                .contains(&Concern::SwarmRisk)
        );
        obs.acoustic = false;
        assert!(
            !obs.concerns(DAY, 0.0, 0.0)
                .contains(&Concern::SuspectedQueenless)
        );
    }

    #[test]
    fn an_uninspected_colony_tells_you_nothing() {
        let obs = Observation::default();
        assert!(!obs.seen());
        assert_eq!(obs.population(0), Estimate::Unknown);
        assert_eq!(obs.food(0), Estimate::Unknown);
        assert_eq!(obs.concerns(0, 999.0, 2000.0), vec![Concern::Unseen]);
    }

    #[test]
    fn partial_observations_warn_about_food_without_inventing_brood_or_queen_knowledge() {
        let quick = Observation {
            quick: Some(QuickReading {
                tick: 0,
                population: 800.0,
                food: 1.0,
            }),
            ..Observation::default()
        };
        let instruments = Observation {
            scale: true,
            counter: true,
            managed_instruments: true,
            sensor: Some(snap(0, 800.0, 1.0)),
            ..Observation::default()
        };
        for obs in [quick, instruments] {
            assert_eq!(
                obs.concerns(0, 50_000.0, 0.0),
                vec![Concern::LowStores, Concern::Unseen]
            );
            assert_eq!(obs.brood(0), Estimate::Unknown);
            assert_eq!(obs.queenright(0), None);
            assert_eq!(obs.concerns(30 * DAY, 1.0, 800.0), vec![Concern::Unseen]);
        }
        let scale_only = Observation {
            scale: true,
            ..Observation::default()
        };
        assert_eq!(scale_only.concerns(0, 1.0, 800.0), vec![Concern::Unseen]);
    }

    #[test]
    fn a_fresh_reading_is_exact_and_certain() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 2000.0, 1500.0));
        let pop = obs.population(0);
        assert_eq!(pop.value(), Some(2000.0));
        assert_eq!(pop.confidence(), 1.0);
        assert!(pop.is_firm());
        // No band at all the moment you close the lid.
        assert_eq!(pop.label(), "2000");
    }

    #[test]
    fn confidence_decays_and_the_band_opens_with_age() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 2000.0, 1500.0));

        let mut last_conf = f32::INFINITY;
        let mut last_band = 0.0f32;
        for days in [1u64, 2, 3, 4] {
            let est = obs.population(days * DAY);
            let conf = est.confidence();
            let band = est.high().unwrap() - est.value().unwrap();
            assert!(conf < last_conf, "confidence should fall every day");
            assert!(band > last_band, "the band should open every day");
            last_conf = conf;
            last_band = band;
        }
    }

    #[test]
    fn a_reading_eventually_becomes_worthless() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 2000.0, 1500.0));
        // Far enough out that the band swamps the value entirely.
        assert_eq!(obs.population(30 * DAY), Estimate::Unknown);
    }

    #[test]
    fn two_visits_establish_a_trend_that_is_projected_forward() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 1000.0, 1000.0));
        obs.inspect(snap(4 * DAY, 1400.0, 1000.0));
        // +100 bees/day measured, so two days on it should read about 1600.
        let est = obs.population(6 * DAY);
        let v = est.value().expect("a trend should project");
        assert!((v - 1600.0).abs() < 1.0, "projected {v}, expected ~1600");
    }

    #[test]
    fn a_single_visit_holds_its_value_but_decays_faster() {
        let mut once = Observation::default();
        once.inspect(snap(0, 1000.0, 1000.0));

        let mut twice = Observation::default();
        twice.inspect(snap(0, 600.0, 1000.0));
        twice.inspect(snap(4 * DAY, 1000.0, 1000.0));

        // Same last reading age; the colony with a trend behind it is trusted more.
        let a = once.confidence(6 * DAY);
        let b = twice.confidence(6 * DAY);
        assert!(b > a, "a trend should be worth more than a single reading");
    }

    #[test]
    fn a_scale_reports_stores_exactly_however_stale_the_visit() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 2000.0, 1500.0));
        obs.scale = true;
        // Twenty days on, the projection would be worthless; the scale is not.
        let est = obs.food_measured(20 * DAY, 640.0);
        assert_eq!(est.value(), Some(640.0));
        assert_eq!(est.confidence(), 1.0);
        assert_eq!(est.label(), "640");
    }

    #[test]
    fn a_counter_reports_current_strength_however_stale_the_visit() {
        let mut plain = Observation::default();
        plain.inspect(snap(0, 2000.0, 1500.0));
        let mut wired = plain.clone();
        wired.counter = true;

        // Twenty days on the projection is worthless, but the counter is still
        // watching the front door — and it tracks the colony as it is *now*,
        // not as it was when somebody last opened it.
        let at = 20 * DAY;
        assert_eq!(plain.population_measured(at, 900.0), Estimate::Unknown);

        let est = wired.population_measured(at, 900.0);
        assert_eq!(est.value(), Some(900.0));
        assert!(
            est.high().unwrap() > 900.0,
            "a counter infers, so it has a band"
        );
        assert!(est.is_firm(), "but it is still worth acting on");
    }

    #[test]
    fn instruments_never_replace_opening_the_hive() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 2000.0, 1500.0));
        obs.scale = true;
        obs.counter = true;

        // Every instrument fitted, and brood is still a mystery a fortnight on:
        // nothing short of pulling frames can see it.
        let at = 20 * DAY;
        assert_eq!(obs.brood(at), Estimate::Unknown);
        assert_eq!(obs.laying_room(at), Estimate::Unknown);
        // And the queen is still only a three-week-old belief.
        let (_, age) = obs.queenright(at).unwrap();
        assert!(age >= 20.0);
    }

    #[test]
    fn concerns_come_from_the_projection_not_the_truth() {
        let mut obs = Observation::default();
        // Looked healthy when we saw it, and we saw it just now.
        obs.inspect(snap(0, 2000.0, 5000.0));
        // The colony is *actually* starving, but with no scale nobody knows.
        let concerns = obs.concerns(0, 5.0, 2000.0);
        assert!(
            !concerns.contains(&Concern::LowStores),
            "an unmeasured colony can't raise a flag it has no way of seeing"
        );

        // Fit a scale and the same situation is caught immediately.
        obs.scale = true;
        assert!(obs.concerns(0, 5.0, 2000.0).contains(&Concern::LowStores));
    }

    #[test]
    fn a_stale_reading_is_flagged_for_a_revisit() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 2000.0, 5000.0));
        assert!(!obs.concerns(DAY, 5000.0, 2000.0).contains(&Concern::Stale));
        assert!(
            obs.concerns(10 * DAY, 5000.0, 2000.0)
                .contains(&Concern::Stale)
        );
    }

    #[test]
    fn queen_status_is_belief_carrying_its_own_age() {
        let mut obs = Observation::default();
        obs.inspect(snap(0, 2000.0, 5000.0));
        let (queenright, age) = obs.queenright(3 * DAY).expect("seen once");
        assert!(queenright);
        assert!((age - 3.0).abs() < 0.01);
    }

    #[test]
    fn a_visit_that_finds_the_brood_short_of_pollen_flags_it() {
        let mut obs = Observation::default();
        obs.inspect(Snapshot {
            pollen_short: true,
            ..snap(0, 2000.0, 9000.0)
        });
        assert!(
            obs.concerns(DAY, 9000.0, 2000.0)
                .contains(&Concern::PollenShort)
        );
        obs.inspect(snap(2 * DAY, 2000.0, 9000.0));
        assert!(
            !obs.concerns(2 * DAY, 9000.0, 2000.0)
                .contains(&Concern::PollenShort)
        );
    }
}
