use super::*;
use crate::sim::flora::splitmix;
use crate::sim::time::RainKind;

pub const QUEEN_REARING_COST: u64 = 500;
pub const REARING_BATCH_COST: u64 = 80;
pub const REARING_BATCH_SIZE: u32 = 4;
pub const REARING_DAYS: u64 = 10;
pub const MATING_DAYS: u64 = 4;
pub const REARED_QUEEN_PRICE: u64 = 60;
/// Set to zero to make every mating flight return, including existing batches.
pub const MATING_LOSS_PERCENT: u32 = 10;
pub const BREEDING_HISTORY_LIMIT: usize = 128;

pub fn all_sold_contribution(returned: u32) -> i64 {
    i64::from(returned) * REARED_QUEEN_PRICE as i64 - REARING_BATCH_COST as i64
}

pub fn expected_returns() -> f64 {
    f64::from(REARING_BATCH_SIZE) * (1.0 - f64::from(MATING_LOSS_PERCENT) / 100.0)
}

pub fn remaining_setup_cost(records_owned: bool, rearing_owned: bool) -> u64 {
    u64::from(!records_owned) * super::records::RECORD_KEEPING_COST
        + u64::from(!rearing_owned) * QUEEN_REARING_COST
}

/// Calendar-only lower bound; daylight, temperature and rain may delay mating.
pub fn seasonally_eligible(tick: u64) -> u64 {
    use crate::sim::time::{Clock, DAYS_PER_SEASON, DAYS_PER_YEAR};
    let clock = Clock { tick };
    if matches!(clock.season(), Season::Spring | Season::Summer) {
        tick
    } else {
        let year_ticks = DAYS_PER_YEAR * TICKS_PER_DAY;
        debug_assert!(clock.day_of_year() >= 2 * DAYS_PER_SEASON);
        (tick / year_ticks + 1) * year_ticks
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchTiming {
    pub grafted: u64,
    pub emerges: u64,
    pub mating_age: u64,
    pub season_eligible: u64,
}

impl BatchTiming {
    pub fn from_graft(grafted: u64) -> Self {
        let emerges = grafted + REARING_DAYS * TICKS_PER_DAY;
        let mating_age = emerges + MATING_DAYS * TICKS_PER_DAY;
        Self {
            grafted,
            emerges,
            mating_age,
            season_eligible: seasonally_eligible(mating_age),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SetupPayment {
    pub tick: u64,
    pub amount: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueenUse {
    Sold { revenue: u64 },
    Introduced { hive: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueenUseRecord {
    pub tick: u64,
    pub apiary: usize,
    pub queen: u64,
    /// None means legacy stock or origin outside the retained history.
    pub batch: Option<u64>,
    pub usage: QueenUse,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueenReturn {
    pub queen: u64,
    pub usage: Option<QueenUse>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BatchOutcome {
    pub id: u64,
    pub apiary: usize,
    pub started: u64,
    pub completed: Option<u64>,
    /// Legacy batches have no attributable cost or breeder history.
    pub breeder: Option<u64>,
    pub line: Option<u64>,
    pub cost: Option<u64>,
    pub intended: u32,
    pub returned: Vec<QueenReturn>,
}

impl BatchOutcome {
    pub fn lost(&self) -> Option<u32> {
        self.completed
            .map(|_| self.intended.saturating_sub(self.returned.len() as u32))
    }
}

/// Read-only, bounded detail for operation accounts, not a lifetime ledger.
/// Costs are recognized at successful grafting (not refundable reservation).
/// Setup is separate and must never be charged again per batch. Missing
/// payments/origins mean unknown, not zero. Uses are the cash/introduction
/// events; the same uses inside outcomes are detail, not additional income.
pub struct BreedingAccounting<'a> {
    pub records_setup: Option<&'a SetupPayment>,
    pub rearing_setup: Option<&'a SetupPayment>,
    pub batches: &'a [BatchOutcome],
    pub uses: &'a [QueenUseRecord],
    pub batches_dropped: u64,
    pub uses_dropped: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Breeding {
    pub unlocked: bool,
    pub batches: Vec<QueenBatch>,
    pub queens: Vec<RearedQueen>,
    #[serde(default)]
    records_setup: Option<SetupPayment>,
    #[serde(default)]
    rearing_setup: Option<SetupPayment>,
    #[serde(default)]
    outcomes: Vec<BatchOutcome>,
    #[serde(default)]
    uses: Vec<QueenUseRecord>,
    #[serde(default)]
    next_batch: u64,
    #[serde(default)]
    batches_dropped: u64,
    #[serde(default)]
    uses_dropped: u64,
}

impl Breeding {
    pub fn accounting(&self) -> BreedingAccounting<'_> {
        BreedingAccounting {
            records_setup: self.records_setup.as_ref(),
            rearing_setup: self.rearing_setup.as_ref(),
            batches: &self.outcomes,
            uses: &self.uses,
            batches_dropped: self.batches_dropped,
            uses_dropped: self.uses_dropped,
        }
    }

    pub(super) fn record_records_purchase(&mut self, tick: u64) {
        self.records_setup = Some(SetupPayment {
            tick,
            amount: super::records::RECORD_KEEPING_COST,
        });
    }

    fn record_batch(&mut self, batch: &QueenBatch, attributed: bool) -> u64 {
        let id = batch.accounting_id.unwrap_or_else(|| {
            self.next_batch += 1;
            self.next_batch
        });
        self.outcomes.push(BatchOutcome {
            id,
            apiary: batch.apiary,
            started: batch.started,
            completed: None,
            breeder: attributed.then_some(batch.mother.id),
            line: attributed.then_some(batch.mother.line),
            cost: attributed.then_some(REARING_BATCH_COST),
            intended: REARING_BATCH_SIZE,
            returned: Vec::new(),
        });
        if self.outcomes.len() > BREEDING_HISTORY_LIMIT {
            self.outcomes.remove(0);
            self.batches_dropped += 1;
        }
        id
    }

    pub(super) fn record_queen_use(
        &mut self,
        tick: u64,
        apiary: usize,
        queen: u64,
        usage: QueenUse,
    ) {
        let batch = self.outcomes.iter_mut().find_map(|b| {
            let returned = b.returned.iter_mut().find(|q| q.queen == queen)?;
            returned.usage = Some(usage);
            Some(b.id)
        });
        self.uses.push(QueenUseRecord {
            tick,
            apiary,
            queen,
            batch,
            usage,
        });
        if self.uses.len() > BREEDING_HISTORY_LIMIT {
            self.uses.remove(0);
            self.uses_dropped += 1;
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueenBatch {
    pub apiary: usize,
    pub hive: u64,
    pub mother: Queen,
    pub started: u64,
    pub seed: u64,
    #[serde(default)]
    pub accounting_id: Option<u64>,
}

impl QueenBatch {
    pub fn emerges(&self) -> u64 {
        self.started + REARING_DAYS * TICKS_PER_DAY
    }

    pub fn ready(&self) -> u64 {
        self.emerges() + MATING_DAYS * TICKS_PER_DAY
    }

    fn mate(&self, now: u64, drones: crate::sim::queen::Traits, loss: u32) -> Vec<Queen> {
        let mut seed = self.seed;
        (0..REARING_BATCH_SIZE)
            .filter_map(|_| {
                let lost = splitmix(&mut seed) % 100 < loss;
                let daughter_seed =
                    (u64::from(splitmix(&mut seed)) << 32) | u64::from(splitmix(&mut seed));
                (!lost).then(|| self.mother.daughter_seeded(now, drones, daughter_seed))
            })
            .collect()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RearedQueen {
    pub apiary: usize,
    pub queen: Queen,
}

impl App {
    /// Inventory state only; a reservation is not a sale or introduction.
    pub fn reared_queen_status(&self, id: u64) -> &'static str {
        if self
            .workforce
            .breeding
            .queens
            .iter()
            .any(|q| q.queen.id == id)
        {
            "retained, available"
        } else if self.workforce.keepers.iter().any(|k| {
            k.current
                .iter()
                .map(|w| &w.assignment)
                .chain(&k.queue)
                .any(|job| {
                    job.reserved
                        .as_ref()
                        .and_then(|r| r.queen)
                        .is_some_and(|q| q.id == id)
                })
        }) {
            "reserved, not yet used"
        } else {
            "not in available inventory (status unknown)"
        }
    }

    pub fn buy_queen_rearing(&mut self) {
        let why = if !self.workforce.record_keeping {
            Some("Buy record keeping before queen rearing".to_owned())
        } else if self.workforce.breeding.unlocked {
            Some("Queen rearing is already enabled".to_owned())
        } else if self.wallet < QUEEN_REARING_COST {
            Some(format!("Queen rearing costs ${QUEEN_REARING_COST}"))
        } else {
            None
        };
        if let Some(why) = why {
            self.set_toast(why);
            return;
        }
        self.workforce.breeding.unlocked = true;
        self.workforce.breeding.rearing_setup = Some(SetupPayment {
            tick: self.clock.tick,
            amount: QUEEN_REARING_COST,
        });
        let cost = self
            .breeding_accounting()
            .rearing_setup
            .expect("recorded purchase")
            .amount;
        self.account_expense(Category::RearingSetup, cost, cost);
        self.mark_work_changed();
        self.set_toast("Queen rearing enabled; select a breeder hive in Keepers");
    }

    pub(super) fn rearing_precheck(&self, ai: usize, hi: usize, mother: u64) -> Result<(), String> {
        if !self.workforce.record_keeping || !self.workforce.breeding.unlocked {
            return Err("Record keeping and the queen-rearing upgrade are required".into());
        }
        let hive = self
            .apiaries
            .get(ai)
            .and_then(|a| a.hives.get(hi))
            .ok_or("No breeder colony")?;
        if hive.is_dead() || hive.is_queenless() || hive.queen.id != mother {
            return Err("The chosen breeder queen is no longer in this colony".into());
        }
        if hive.counts.eggs + hive.counts.larvae == 0 {
            return Err("The breeder needs eggs or young larvae".into());
        }
        if self
            .workforce
            .breeding
            .batches
            .iter()
            .any(|b| b.hive == hive.work_id)
        {
            return Err("This breeder already has a batch in progress".into());
        }
        Ok(())
    }

    pub(super) fn start_queen_batch(
        &mut self,
        ai: usize,
        hi: usize,
        mother: u64,
    ) -> Result<String, String> {
        self.rearing_precheck(ai, hi, mother)?;
        if self.wallet < REARING_BATCH_COST {
            return Err(format!("Need ${REARING_BATCH_COST} for a queen batch"));
        }
        let hive = &self.apiaries[ai].hives[hi];
        let mut batch = QueenBatch {
            apiary: ai,
            hive: hive.work_id,
            mother: hive.queen,
            started: self.clock.tick,
            seed: self.rng.random(),
            accounting_id: None,
        };
        batch.accounting_id = Some(self.workforce.breeding.record_batch(&batch, true));
        self.workforce.breeding.batches.push(batch);
        let cost = self
            .breeding_accounting()
            .batches
            .last()
            .and_then(|b| b.cost)
            .expect("recorded graft");
        self.account_expense(Category::QueenBatches, cost, cost);
        Ok(format!(
            "Queen batch started: {REARING_BATCH_SIZE} virgins in {REARING_DAYS} days; mating from day {}",
            REARING_DAYS + MATING_DAYS
        ))
    }

    pub(super) fn reared_queen_index(&self, ai: usize, id: u64) -> Result<usize, String> {
        self.workforce
            .breeding
            .queens
            .iter()
            .position(|q| q.apiary == ai && q.queen.id == id)
            .ok_or_else(|| {
                "That reared queen is unavailable at this yard (used, sold or reserved)".into()
            })
    }

    pub(super) fn step_breeding(&mut self) {
        if self.workforce.breeding.batches.is_empty()
            || !self.clock.is_day()
            || !matches!(self.clock.season(), Season::Spring | Season::Summer)
        {
            return;
        }
        let now = self.clock.tick;
        for i in (0..self.workforce.breeding.batches.len()).rev() {
            let batch = &self.workforce.breeding.batches[i];
            let ap = &self.apiaries[batch.apiary];
            if now < batch.ready()
                || ap.weather.sky.rain_kind() != RainKind::None
                || ap.weather.temperature(&self.clock) < 12.0
            {
                continue;
            }
            // The nursery stays at the grafting yard, even if its breeder moves.
            let pool = crate::sim::drones::pool_at(ap.pos, &self.drone_sources());
            let batch = self.workforce.breeding.batches.remove(i);
            let queens = batch.mate(now, pool.traits, MATING_LOSS_PERCENT);
            let returned = queens.len();
            let breeding = &mut self.workforce.breeding;
            let id = match batch.accounting_id {
                Some(id) if breeding.outcomes.iter().any(|b| b.id == id) => id,
                _ => breeding.record_batch(&batch, batch.accounting_id.is_some()),
            };
            if let Some(outcome) = breeding.outcomes.iter_mut().find(|b| b.id == id) {
                outcome.completed = Some(now);
                outcome.returned = queens
                    .iter()
                    .map(|q| QueenReturn {
                        queen: q.id,
                        usage: None,
                    })
                    .collect();
            }
            self.workforce
                .breeding
                .queens
                .extend(queens.into_iter().map(|queen| RearedQueen {
                    apiary: batch.apiary,
                    queen,
                }));
            self.account_counts().queens_reared += returned as u64;
            let message = format!(
                "Queen batch completed at {}: {returned}/{REARING_BATCH_SIZE} mated queens returned; {} lost (mating outcome, not a failed keeper task)",
                self.apiary_name(batch.apiary),
                REARING_BATCH_SIZE as usize - returned
            );
            self.workforce.notices.push_back(keepers::WorkNotice {
                tick: now,
                keeper: 0,
                message: message.clone(),
                failed: returned < REARING_BATCH_SIZE as usize,
                follow_up: None,
                target: None,
                repeats: 0,
                last_tick: None,
            });
            while self.workforce.notices.len() > 100 {
                self.workforce.notices.pop_front();
            }
            self.mark_work_changed();
            self.set_toast(message);
            if returned < REARING_BATCH_SIZE as usize && self.workforce.pause_on_alert {
                if self.speed != Speed::Paused {
                    self.last_speed = self.speed;
                }
                self.speed = Speed::Paused;
            }
        }
    }
}

#[cfg(test)]
mod tests;
