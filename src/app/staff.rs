use super::keepers::{Assignment, Keeper, Work, Workforce};
use super::*;
use crate::sim::{Concern, Observation};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Skill {
    Junior,
    #[default]
    Experienced,
    Expert,
}

impl Skill {
    pub fn name(self) -> &'static str {
        match self {
            Self::Junior => "Junior",
            Self::Experienced => "Experienced",
            Self::Expert => "Expert",
        }
    }
    pub fn duration_factor(self) -> f32 {
        match self {
            Self::Junior => 1.5,
            Self::Experienced => 1.0,
            Self::Expert => 0.8,
        }
    }
    pub fn reading_error(self) -> f32 {
        match self {
            Self::Junior => 0.15,
            Self::Experienced => 0.05,
            Self::Expert => 0.0,
        }
    }
    pub fn wage(self) -> u64 {
        match self {
            Self::Junior => 10,
            Self::Experienced => 20,
            Self::Expert => 35,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Belief {
    pub hive: u64,
    pub apiary: usize,
    pub obs: Observation,
    pub harvest_frames: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rule {
    FeedLow,
    InspectStale,
    AddSuper,
    Harvest,
}

impl Rule {
    pub const ALL: [Self; 4] = [
        Self::FeedLow,
        Self::InspectStale,
        Self::AddSuper,
        Self::Harvest,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::FeedLow => "Feed below food-days threshold",
            Self::InspectStale => "Inspect after days since last visit",
            Self::AddSuper => "Add a super when storage space is low",
            Self::Harvest => "Harvest frames last seen 80% capped",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StandingOrder {
    pub enabled: bool,
    pub rule: Rule,
    pub threshold: f32,
    pub priority: u8,
    pub cost_cap: u64,
}

impl StandingOrder {
    pub fn new(rule: Rule) -> Self {
        Self {
            enabled: true,
            rule,
            threshold: if rule == Rule::FeedLow {
                crate::sim::observation::LOW_STORES_DAYS
            } else {
                3.0
            },
            priority: 10,
            cost_cap: 100,
        }
    }
}

pub struct Candidate {
    pub id: u64,
    pub name: String,
    pub skill: Skill,
}

impl App {
    pub fn staff_candidates(&self) -> Vec<Candidate> {
        let round = self.clock.total_days() / 7;
        let names = ["Alex", "Sam", "Riley", "Morgan", "Jo", "Taylor"];
        [Skill::Junior, Skill::Experienced, Skill::Expert]
            .into_iter()
            .enumerate()
            .filter(|(_, skill)| {
                self.business.reputation
                    >= match skill {
                        Skill::Junior => 0,
                        Skill::Experienced => 5,
                        Skill::Expert => 20,
                    }
            })
            .filter_map(|(i, skill)| {
                let id = round * 3 + i as u64;
                (!self.workforce.hired_candidates.contains(&id)).then(|| Candidate {
                    id,
                    name: format!(
                        "{} {}",
                        names[(round as usize + i) % names.len()],
                        round + 1
                    ),
                    skill,
                })
            })
            .collect()
    }

    pub fn hire_keeper(&mut self, id: u64) {
        let Some(candidate) = self.staff_candidates().into_iter().find(|c| c.id == id) else {
            self.set_toast("That candidate is no longer available");
            return;
        };
        if self.wallet < candidate.skill.wage() {
            self.set_toast("Need the first day's wages to hire");
            return;
        }
        self.wallet -= candidate.skill.wage();
        let base = self.sel_apiary;
        let mut k = Workforce::new(self.apiaries[base].pos, self.clock.tick)
            .keepers
            .remove(0);
        k.name = candidate.name;
        k.skill = candidate.skill;
        k.wage = k.skill.wage();
        k.station = base;
        self.workforce.keepers.push(k);
        self.workforce.hired_candidates.push(id);
        self.mark_work_changed();
        self.set_toast("Keeper hired; work vehicle included in wages");
    }

    pub fn dismiss_keeper(&mut self, index: usize) {
        if index == 0 || index >= self.workforce.keepers.len() {
            self.set_toast("Cannot dismiss that keeper");
            return;
        }
        if self.workforce.keepers[index].busy() {
            self.set_toast("Cancel queued/on-site work and let any drive finish before dismissal");
            return;
        }
        self.workforce.keepers.remove(index);
        for n in &mut self.workforce.notices {
            if n.keeper == index {
                n.follow_up = None;
                n.keeper = 0;
            } else if n.keeper > index {
                n.keeper -= 1;
            }
        }
        self.workforce.selected = self
            .workforce
            .selected
            .min(self.workforce.keepers.len() - 1);
        self.mark_work_changed();
        self.set_toast("Keeper dismissed");
    }

    pub(super) fn promote_keeper(&mut self, index: usize) {
        if index == 0 {
            return;
        }
        let k = &mut self.workforce.keepers[index];
        let next = match (k.skill, k.jobs_done) {
            (Skill::Junior, 20..) => Skill::Experienced,
            (Skill::Experienced, 60..) => Skill::Expert,
            _ => return,
        };
        k.skill = next;
        k.wage = next.wage();
        self.set_toast(format!(
            "Keeper promoted to {}; wages now ${}/day",
            next.name(),
            next.wage()
        ));
    }

    pub(super) fn remember_work(&mut self, index: usize, job: &Assignment) {
        if matches!(job.work, Work::AddBox { .. }) {
            for keeper in &mut self.workforce.keepers {
                if let Some(belief) = keeper.beliefs.iter_mut().find(|b| b.hive == job.hive)
                    && let Some(reading) = &mut belief.obs.last
                {
                    // The old shortage-based expansion plan was fulfilled.
                    // Inspect again before ordering another box.
                    reading.storage_room = None;
                }
            }
            return;
        }
        if !matches!(
            job.work,
            Work::Inspect | Work::QuickInspect | Work::InspectThen { .. }
        ) {
            return;
        }
        let Some(h) = self.apiaries[job.apiary]
            .hives
            .iter()
            .find(|h| h.work_id == job.hive)
        else {
            return;
        };
        let mut obs = self.workforce.keepers[index]
            .beliefs
            .iter()
            .find(|b| b.hive == job.hive)
            .map_or_else(Observation::default, |b| b.obs.clone());
        if matches!(job.work, Work::QuickInspect) {
            obs.quick = h.obs.quick;
        } else if let Some(snapshot) = h.obs.last {
            obs.inspect(snapshot);
        }
        obs.scale = false;
        obs.counter = false;
        let harvest_frames = if matches!(job.work, Work::Inspect | Work::InspectThen { .. }) {
            h.frames
                .iter()
                .enumerate()
                .skip(crate::sim::interior::FRAMES_PER_BOX)
                .filter(|(_, f)| {
                    f.cells
                        .iter()
                        .filter(|c| matches!(c, crate::sim::interior::Cell::CappedHoney(_)))
                        .count() as f32
                        >= f.cells.len() as f32 * 0.8
                })
                .map(|(fi, _)| fi)
                .collect()
        } else {
            Vec::new()
        };
        let beliefs = &mut self.workforce.keepers[index].beliefs;
        beliefs.retain(|b| b.hive != job.hive);
        beliefs.push(Belief {
            hive: job.hive,
            apiary: job.apiary,
            obs,
            harvest_frames,
        });
    }

    pub(super) fn step_staff(&mut self) {
        if self.clock.tick.is_multiple_of(TICKS_PER_DAY) {
            let wages: u64 = self.workforce.keepers.iter().map(|k| k.wage).sum();
            let paid = self.wallet.min(wages);
            self.wallet -= paid;
            self.arrears += wages - paid;
            if wages > paid {
                self.set_toast(format!("Unpaid wages: ${} added to arrears", wages - paid));
            }
        }
        if !self.clock.is_day()
            || (Clock {
                tick: self.clock.tick.saturating_sub(1),
            })
            .is_day()
        {
            return;
        }
        for ki in 0..self.workforce.keepers.len() {
            if self.workforce.keepers[ki].busy() {
                continue;
            }
            let mut orders = self.workforce.keepers[ki].orders.clone();
            orders.sort_by_key(|o| o.priority);
            let mut planned = None;
            for order in orders.iter().filter(|o| o.enabled) {
                if let Some(job) = self.order_job(&self.workforce.keepers[ki], order) {
                    planned = Some(job);
                    break;
                }
            }
            if let Some(job) = planned {
                let old = self.workforce.selected;
                self.workforce.selected = ki;
                let result = self.enqueue(job.clone());
                self.workforce.selected = old;
                if let Err(why) = result {
                    self.work_notice(ki, &job, Err(format!("Standing order: {why}")));
                } else if self.workforce.payment == super::keepers::Payment::UpFront {
                    self.workforce.keepers[ki].blocked_order = None;
                }
            } else {
                self.workforce.keepers[ki].blocked_order = None;
            }
        }
    }

    fn order_job(&self, keeper: &Keeper, order: &StandingOrder) -> Option<Assignment> {
        for belief in keeper.beliefs.iter().filter(|b| b.apiary == keeper.station) {
            let obs = &belief.obs;
            let snap = obs.last;
            let food = snap.map_or(0.0, |s| s.food);
            let pop = snap.map_or(0.0, |s| s.population);
            let concerns = obs.concerns(self.clock.tick, food, pop);
            let work = match order.rule {
                Rule::FeedLow
                    if obs
                        .days_of_food(self.clock.tick, food, pop)
                        .is_some_and(|d| d < order.threshold)
                        && order.cost_cap >= FEED_COST =>
                {
                    Work::Feed
                }
                Rule::InspectStale
                    if obs
                        .days_since(self.clock.tick)
                        .is_none_or(|d| d >= order.threshold) =>
                {
                    Work::Inspect
                }
                Rule::AddSuper
                    if concerns.contains(&Concern::StorageFull)
                        && order.cost_cap >= BOX_COST[0] =>
                {
                    Work::AddBox {
                        deep: true,
                        tier: 0,
                    }
                }
                Rule::Harvest if !belief.harvest_frames.is_empty() => Work::Harvest {
                    frames: belief.harvest_frames.clone(),
                    max_jars: Some(
                        (order.cost_cap.saturating_mul(u64::from(JAR_PACK)) / JAR_PACK_COST)
                            .min(u64::from(u32::MAX)) as u32,
                    ),
                },
                _ => continue,
            };
            let job = Assignment {
                apiary: belief.apiary,
                hive: belief.hive,
                work,
                reserved: None,
                automatic: true,
            };
            if self.work_hive(&job).is_ok() {
                return Some(job);
            }
        }
        None
    }
}
