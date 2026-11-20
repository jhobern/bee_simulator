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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Breeding {
    pub unlocked: bool,
    pub batches: Vec<QueenBatch>,
    pub queens: Vec<RearedQueen>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueenBatch {
    pub apiary: usize,
    pub hive: u64,
    pub mother: Queen,
    pub started: u64,
    pub seed: u64,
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
        self.wallet -= QUEEN_REARING_COST;
        self.workforce.breeding.unlocked = true;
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
        self.workforce.breeding.batches.push(QueenBatch {
            apiary: ai,
            hive: hive.work_id,
            mother: hive.queen,
            started: self.clock.tick,
            seed: self.rng.random(),
        });
        self.wallet -= REARING_BATCH_COST;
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
            self.workforce
                .breeding
                .queens
                .extend(queens.into_iter().map(|queen| RearedQueen {
                    apiary: batch.apiary,
                    queen,
                }));
            let message = format!(
                "Queen batch at {}: {returned}/{REARING_BATCH_SIZE} mated queens returned; {} lost",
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
