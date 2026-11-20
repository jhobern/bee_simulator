use super::*;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InspectionAlert {
    hive: u64,
    concerns: Vec<Concern>,
    food_days: Option<f32>,
    laying_room: Option<f32>,
    storage_room: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BlockedOrder {
    pub assignment: Assignment,
    pub reason: String,
    pub last_tick: u64,
    pub attempts: u32,
}

impl App {
    pub(super) fn inspection_needs_alert(&mut self, job: &Assignment) -> bool {
        let Ok(hi) = self.work_hive(job) else {
            return false;
        };
        let obs = &self.apiaries[job.apiary].hives[hi].obs;
        let reading = obs
            .last
            .expect("a successful full inspection records a snapshot");
        let mut next = InspectionAlert {
            hive: job.hive,
            concerns: obs.concerns(self.clock.tick, reading.food, reading.population),
            food_days: obs.days_of_food(self.clock.tick, reading.food, reading.population),
            laying_room: obs.laying_room(self.clock.tick).low(),
            storage_room: obs.storage_room(self.clock.tick).low(),
        };
        let old = self
            .workforce
            .inspection_alerts
            .iter_mut()
            .find(|a| a.hive == job.hive);
        let Some(old) = old else {
            let alert = !next.concerns.is_empty();
            self.workforce.inspection_alerts.push(next);
            return alert;
        };
        let mut alert = next.concerns.iter().any(|c| !old.concerns.contains(c));
        for (concern, before, after) in [
            (Concern::LowStores, old.food_days, &mut next.food_days),
            (Concern::Crowded, old.laying_room, &mut next.laying_room),
            (
                Concern::StorageFull,
                old.storage_room,
                &mut next.storage_room,
            ),
        ] {
            if next.concerns.contains(&concern)
                && let (Some(before), Some(now)) = (before, *after)
            {
                if now < before * 0.5 || (now == 0.0 && before > 0.0) {
                    alert = true;
                } else {
                    // Retain a baseline so several smaller declines still trigger.
                    *after = Some(before.max(now));
                }
            }
        }
        *old = next;
        alert
    }

    pub(super) fn record_blocked_order(
        &mut self,
        keeper: usize,
        job: &Assignment,
        message: &str,
    ) -> bool {
        let blocked = &mut self.workforce.keepers[keeper].blocked_order;
        if let Some(old) = blocked
            && old.assignment.apiary == job.apiary
            && old.assignment.hive == job.hive
            && old.assignment.work == job.work
            && old.reason == message
        {
            old.attempts = old.attempts.saturating_add(1);
            old.last_tick = self.clock.tick;
            if let Some(notice) = self.workforce.notices.iter_mut().rev().find(|n| {
                n.keeper == keeper
                    && n.target == Some((job.apiary, job.hive))
                    && n.failed
                    && n.message == message
            }) {
                notice.repeats = notice.repeats.saturating_add(1);
                notice.last_tick = Some(self.clock.tick);
                return true;
            }
        } else {
            *blocked = Some(BlockedOrder {
                assignment: job.clone(),
                reason: message.to_owned(),
                last_tick: self.clock.tick,
                attempts: 1,
            });
        }
        false
    }
}
