use std::collections::VecDeque;

use super::records::Instrument;
use super::staff::{Belief, Skill, StandingOrder};
use super::*;
use crate::sim::interior::{FRAMES_PER_BOX, MAX_BOXES};
use crate::sim::observation::Concern;
mod alerts;
mod readiness;
mod reservations;
pub use alerts::{BlockedOrder, InspectionAlert};
pub use readiness::Readiness;
#[cfg(test)]
mod tests;
mod wild_work;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Work {
    Visit,
    QuickInspect,
    Install(Instrument),
    MarkQueen,
    Pack,
    Wild {
        kind: JobKind,
        at: (i32, i32),
    },
    Inspect,
    Feed,
    Patty,
    AddBox {
        deep: bool,
        tier: usize,
    },
    RemoveBox,
    Upgrade,
    Harvest {
        frames: Vec<usize>,
        #[serde(default)]
        max_jars: Option<u32>,
    },
    Requeen(QueenGrade),
    RearQueens {
        mother: u64,
    },
    RequeenReared {
        queen: u64,
    },
    SellRearedQueen {
        queen: u64,
    },
    Split {
        slots: Vec<Option<usize>>,
        queen: Option<QueenGrade>,
    },
    SwapFrame {
        from: usize,
        other: u64,
        to: usize,
    },
    MoveBox {
        from: usize,
        other: u64,
        to: usize,
    },
    Excluder {
        frame: usize,
    },
    InspectThen {
        condition: FollowCondition,
        work: Box<Work>,
    },
    StoreFrame {
        slot: usize,
        expected: u64,
    },
    RestoreFrame {
        stored: u64,
        slot: usize,
        expected: u64,
    },
    ExtractStored {
        stored: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FollowCondition {
    LowStores,
    Crowded,
    StorageFull,
    Queenless,
    PollenShort,
}

impl FollowCondition {
    pub fn label(self) -> &'static str {
        match self {
            Self::LowStores => "stores low",
            Self::Crowded => "laying space low",
            Self::StorageFull => "storage space low",
            Self::Queenless => "queenless",
            Self::PollenShort => "pollen short",
        }
    }

    fn matches(self, snapshot: crate::sim::observation::Snapshot) -> bool {
        // Only this inspection's result, not live instruments or another keeper's beliefs.
        let obs = crate::sim::Observation {
            last: Some(snapshot),
            ..Default::default()
        };
        let concern = match self {
            Self::LowStores => Concern::LowStores,
            Self::Crowded => Concern::Crowded,
            Self::StorageFull => Concern::StorageFull,
            Self::Queenless => Concern::Queenless,
            Self::PollenShort => Concern::PollenShort,
        };
        obs.concerns(snapshot.tick, 0.0, 0.0).contains(&concern)
    }
}

impl Work {
    pub fn can_follow_inspection(&self) -> bool {
        matches!(
            self,
            Self::Feed
                | Self::Patty
                | Self::AddBox { .. }
                | Self::Requeen(_)
                | Self::SwapFrame { .. }
        )
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::InspectThen { .. } => "Inspect with follow-up",
            Self::Visit => "Visit yard",
            Self::QuickInspect => "Quick check",
            Self::Install(_) => "Install instrument",
            Self::MarkQueen => "Mark queen",
            Self::Pack => "Pack bulk honey",
            Self::StoreFrame { .. } => "Store frame",
            Self::RestoreFrame { .. } => "Restore stored frame",
            Self::ExtractStored { .. } => "Extract stored frame into bulk",
            Self::Wild { kind, .. } => kind.verb(),
            Self::Inspect => "Inspect",
            Self::Feed => "Feed syrup",
            Self::Patty => "Feed pollen",
            Self::AddBox { .. } => "Add super",
            Self::RemoveBox => "Remove top box",
            Self::Upgrade => "Upgrade woodenware",
            Self::Harvest { .. } => "Harvest and pack",
            Self::Requeen(_) => "Requeen",
            Self::RearQueens { .. } => "Start queen batch",
            Self::RequeenReared { .. } => "Introduce reared queen",
            Self::SellRearedQueen { .. } => "Sell reared queen",
            Self::Split { .. } => "Split colony",
            Self::SwapFrame { .. } => "Move frame",
            Self::MoveBox { .. } => "Move box",
            Self::Excluder { .. } => "Fit/lift excluder",
        }
    }

    pub(crate) fn ticks(&self) -> u64 {
        match self {
            Self::InspectThen { .. } => TICKS_PER_DAY / 6,
            Self::Visit => 1,
            Self::QuickInspect => TICKS_PER_DAY / 12,
            Self::Pack => TICKS_PER_DAY / 12,
            Self::Wild { kind, .. } => (kind.hours() * TICKS_PER_DAY as f32 / 24.0).ceil() as u64,
            Self::Inspect => TICKS_PER_DAY / 6,
            Self::Split { .. } => TICKS_PER_DAY / 3,
            Self::Harvest { frames, .. } => (frames.len() as u64 * TICKS_PER_DAY / 48).max(1),
            Self::RearQueens { .. } => TICKS_PER_DAY / 6,
            Self::Upgrade | Self::Requeen(_) | Self::RequeenReared { .. } => TICKS_PER_DAY / 12,
            _ => TICKS_PER_DAY / 24,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Assignment {
    pub apiary: usize,
    pub hive: u64,
    pub work: Work,
    #[serde(default)]
    pub reserved: Option<Reservation>,
    #[serde(default)]
    pub automatic: bool,
}

pub struct HarvestPreview {
    pub frames: usize,
    pub harvested: u32,
    pub nectar_lost: u32,
    pub food_left: u32,
    pub jars_available: u32,
    pub packed: u32,
    pub bulk_after: u32,
}

impl Assignment {
    fn packing_limit(&self) -> u32 {
        match self.work {
            Work::Harvest { max_jars, .. } => {
                // Old automatic jobs did not retain a budget: keep their harvest in bulk.
                max_jars.unwrap_or(if self.automatic { 0 } else { u32::MAX })
            }
            _ => u32::MAX,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Reservation {
    pub cash: u64,
    pub boxes: [u16; N_TIERS],
    pub half_boxes: [u16; N_TIERS],
    pub lids: [u16; N_TIERS],
    pub floors: [u16; N_TIERS],
    pub jars: u32,
    #[serde(default)]
    pub honey: Vec<(Honey, u32)>,
    #[serde(default)]
    pub queen: Option<Queen>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Payment {
    #[default]
    UpFront,
    OnCompletion,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActiveWork {
    pub assignment: Assignment,
    pub remaining: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Journey {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub remaining: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Keeper {
    pub name: String,
    pub at: (i32, i32),
    pub queue: VecDeque<Assignment>,
    pub current: Option<ActiveWork>,
    pub journey: Option<Journey>,
    pub idle_since: u64,
    pub worked: u64,
    pub available: u64,
    #[serde(default)]
    pub delivery: Option<Delivery>,
    #[serde(default)]
    pub skill: Skill,
    #[serde(default)]
    pub wage: u64,
    #[serde(default)]
    pub station: usize,
    #[serde(default)]
    pub jobs_done: u32,
    #[serde(default)]
    pub beliefs: Vec<Belief>,
    #[serde(default)]
    pub orders: Vec<StandingOrder>,
    #[serde(default)]
    pub blocked_order: Option<BlockedOrder>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub hive: Hive,
    pub assignment: Assignment,
    pub message: String,
}

impl Keeper {
    pub fn busy(&self) -> bool {
        self.current.is_some() || self.journey.is_some() || !self.queue.is_empty()
    }

    pub fn utilisation(&self) -> f32 {
        self.worked as f32 / self.available.max(1) as f32
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkNotice {
    pub tick: u64,
    pub keeper: usize,
    pub message: String,
    pub failed: bool,
    pub follow_up: Option<Assignment>,
    #[serde(default)]
    pub target: Option<(usize, u64)>,
    #[serde(default)]
    pub repeats: u32,
    #[serde(default)]
    pub last_tick: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Workforce {
    #[serde(default)]
    pub next_frame_id: u64,
    pub keepers: Vec<Keeper>,
    pub selected: usize,
    pub next_hive_id: u64,
    pub notices: VecDeque<WorkNotice>,
    pub pause_on_alert: bool,
    pub completed: u64,
    pub last: Option<Assignment>,
    #[serde(default)]
    pub payment: Payment,
    #[serde(default)]
    pub record_keeping: bool,
    #[serde(default)]
    pub forecast: Option<super::records::SeasonalForecast>,
    #[serde(default)]
    pub hired_candidates: Vec<u64>,
    #[serde(default)]
    pub breeding: super::breeding::Breeding,
    #[serde(default)]
    pub inspection_alerts: Vec<InspectionAlert>,
}

impl Workforce {
    pub fn new(at: (i32, i32), tick: u64) -> Self {
        Self {
            keepers: vec![Keeper {
                name: "You".into(),
                at,
                queue: VecDeque::new(),
                current: None,
                journey: None,
                idle_since: tick,
                worked: 0,
                available: 0,
                delivery: None,
                skill: Skill::Experienced,
                wage: 0,
                station: 0,
                jobs_done: 0,
                beliefs: Vec::new(),
                orders: Vec::new(),
                blocked_order: None,
            }],
            ..Self::default()
        }
    }

    pub fn any_busy(&self) -> bool {
        self.keepers.iter().any(Keeper::busy)
    }
}

impl App {
    pub fn harvest_preview(&self, job: &Assignment) -> Result<HarvestPreview, String> {
        let Work::Harvest { frames, .. } = &job.work else {
            return Err("Not a harvest job".into());
        };
        let hi = self.work_hive(job)?;
        let ap = &self.apiaries[job.apiary];
        let hive = &ap.hives[hi];
        if !ap.stores.extractor {
            return Err("No extractor at this yard".into());
        }
        if frames.is_empty() || frames.iter().any(|&fi| fi >= hive.frames.len()) {
            return Err("No valid harvest frames selected".into());
        }
        let mut stores = ap.stores.clone();
        let mut harvested = 0;
        let mut nectar_lost = 0;
        let unique: std::collections::BTreeSet<_> = frames.iter().copied().collect();
        for &fi in &unique {
            let amount = hive.frame_honey(fi);
            if amount > 0 {
                stores.add_honey(hive.frame_variety(fi), amount);
                harvested += amount;
                nectar_lost += hive.frame_nectar(fi);
            }
        }
        let packed = if harvested > 0 {
            Self::packable(&stores).min(job.packing_limit())
        } else {
            0
        };
        Ok(HarvestPreview {
            frames: unique.len(),
            harvested,
            nectar_lost,
            food_left: hive.counts.food().saturating_sub(harvested + nectar_lost),
            jars_available: stores.jars,
            packed,
            bulk_after: stores.honey - packed * HONEY_PER_JAR,
        })
    }

    pub fn work_target(&mut self, ai: usize, hi: usize) -> Result<u64, String> {
        let hive = self
            .apiaries
            .get_mut(ai)
            .and_then(|a| a.hives.get_mut(hi))
            .ok_or("No such colony")?;
        if hive.work_id == 0 {
            self.workforce.next_hive_id += 1;
            hive.work_id = self.workforce.next_hive_id;
        }
        Ok(hive.work_id)
    }

    pub(super) fn work_hive(&self, job: &Assignment) -> Result<usize, String> {
        if matches!(
            job.work,
            Work::Visit
                | Work::Pack
                | Work::ExtractStored { .. }
                | Work::Install(Instrument::Gateway)
                | Work::SellRearedQueen { .. }
        ) {
            return self
                .apiaries
                .get(job.apiary)
                .map(|_| 0)
                .ok_or("No such yard".into());
        }
        if let Work::Wild { kind, at } = job.work {
            self.validate_wild_work(job.apiary, kind, at)?;
            return Ok(0);
        }
        self.apiaries
            .get(job.apiary)
            .and_then(|a| {
                a.hives
                    .iter()
                    .position(|h| h.work_id == job.hive && !h.is_dead())
            })
            .ok_or_else(|| "Colony has died or moved from the planned yard".into())
    }

    pub fn queue_work(&mut self, ai: usize, hi: usize, work: Work) {
        let target = if matches!(
            work,
            Work::Visit
                | Work::Pack
                | Work::ExtractStored { .. }
                | Work::Install(Instrument::Gateway)
                | Work::SellRearedQueen { .. }
        ) {
            Ok(0)
        } else {
            self.work_target(ai, hi)
        };
        let result = target.and_then(|hive| {
            self.enqueue(Assignment {
                apiary: ai,
                hive,
                work,
                reserved: None,
                automatic: false,
            })
        });
        match result {
            Ok(()) => self.set_toast("Queued for the selected keeper"),
            Err(why) => self.set_toast(format!("Cannot queue work: {why}")),
        }
    }

    pub fn enqueue(&mut self, job: Assignment) -> Result<(), String> {
        self.enqueue_with_readiness(job, false)
    }

    /// Explicit advance planning, without changing the chosen payment mode.
    pub fn enqueue_for_later(&mut self, job: Assignment) -> Result<(), String> {
        self.enqueue_with_readiness(job, true)
    }

    fn enqueue_with_readiness(&mut self, mut job: Assignment, later: bool) -> Result<(), String> {
        let hi = self.work_hive(&job)?;
        self.check_frame_work(&job)?;
        if let Work::RearQueens { mother } = job.work {
            self.rearing_precheck(job.apiary, hi, mother)?;
        }
        if let Work::RequeenReared { queen } | Work::SellRearedQueen { queen } = job.work {
            self.reared_queen_index(job.apiary, queen)?;
        }
        if let Work::InspectThen { work, .. } = &job.work
            && !work.can_follow_inspection()
        {
            return Err(
                "Choose feeding, a super, requeening or a frame transfer as the follow-up".into(),
            );
        }
        if self.workforce.selected >= self.workforce.keepers.len() {
            return Err("No keeper selected".into());
        }
        job.reserved = None;
        let readiness = self.work_readiness(&job);
        if !readiness.ready() && !(later && readiness.can_queue_later) {
            return Err(format!(
                "{}. {}",
                readiness.problem(),
                if readiness.can_queue_later {
                    "Restock first or explicitly choose Queue for later - supplies required"
                } else if !readiness.missing.is_empty() && readiness.blocked.is_empty() {
                    "Up-front payment requires these supplies now; choose Pay when performed to plan for future supplies"
                } else {
                    "Review the planned target"
                }
            ));
        }
        let last = job.clone();
        if self.workforce.payment == Payment::UpFront {
            job.reserved = Some(self.reserve_work(&job)?);
        }
        let queue = &mut self.workforce.keepers[self.workforce.selected].queue;
        if job.automatic {
            queue.push_back(job);
        } else {
            let at = queue
                .iter()
                .position(|j| j.automatic)
                .unwrap_or(queue.len());
            queue.insert(at, job);
            self.workforce.last = Some(last);
        }
        self.mark_work_changed();
        Ok(())
    }

    pub(crate) fn mark_work_changed(&mut self) {
        // Queue edits must count as unsaved progress even while paused.
        self.last_saved_tick = u64::MAX;
    }

    pub fn repeat_work(&mut self) {
        let result = self
            .workforce
            .last
            .clone()
            .ok_or("No previous action".to_string())
            .and_then(|j| self.enqueue(j));
        match result {
            Ok(()) => self.set_toast("Repeated the last queued action"),
            Err(why) => self.set_toast(why),
        }
    }

    pub fn edit_work_queue(&mut self, keeper: usize, index: usize, move_to: Option<usize>) {
        let Some(k) = self.workforce.keepers.get_mut(keeper) else {
            self.set_toast("No such keeper");
            return;
        };
        if index >= k.queue.len() || move_to.is_some_and(|i| i >= k.queue.len()) {
            self.set_toast("That queued job no longer exists");
            return;
        }

        if let Some(to) = move_to {
            let job = k.queue.remove(index).expect("checked index");
            k.queue.insert(to, job);
        } else {
            let job = k.queue.remove(index).expect("checked index");
            self.refund_work(&job);
        }
        self.mark_work_changed();
    }

    pub fn condition_queued_work(
        &mut self,
        keeper: usize,
        index: usize,
        condition: Option<FollowCondition>,
    ) {
        let Some(job) = self
            .workforce
            .keepers
            .get_mut(keeper)
            .and_then(|k| k.queue.get_mut(index))
        else {
            return;
        };
        let work = match &job.work {
            Work::InspectThen { work, .. } => *work.clone(),
            work if work.can_follow_inspection() => work.clone(),
            _ => return,
        };
        job.work = condition.map_or_else(
            || work.clone(),
            |condition| Work::InspectThen {
                condition,
                work: Box::new(work.clone()),
            },
        );
        self.mark_work_changed();
    }

    pub fn cancel_work(&mut self, keeper: usize) {
        let Some(k) = self.workforce.keepers.get_mut(keeper) else {
            self.set_toast("No such keeper");
            return;
        };
        let Some(active) = k.current.take() else {
            self.set_toast("No on-site job is running; queued work can be removed separately");
            return;
        };
        k.idle_since = self.clock.tick;
        self.refund_work(&active.assignment);
        self.mark_work_changed();
        self.set_toast("Cancelled; working time is lost, travel is not undone");
    }

    pub fn work_label(&self, job: &Assignment) -> String {
        if let Work::InspectThen { condition, work } = &job.work {
            let action = Assignment {
                work: *work.clone(),
                ..job.clone()
            };
            return format!(
                "Inspect; if {}, {}",
                condition.label(),
                self.work_label(&action)
            );
        }
        let yard = self
            .apiaries
            .get(job.apiary)
            .map(|_| self.apiary_name(job.apiary))
            .unwrap_or_else(|| "Removed yard".into());
        if let Work::SellRearedQueen { queen } = job.work {
            return format!("Sell queen {:06X}: {yard}", queen & 0xFFFFFF);
        }
        if matches!(
            job.work,
            Work::Visit
                | Work::Pack
                | Work::ExtractStored { .. }
                | Work::Install(Instrument::Gateway)
                | Work::SellRearedQueen { .. }
        ) {
            return format!("{}: {yard}", job.work.name());
        }
        if let Work::Wild { at, .. } = job.work {
            return format!("{}: {:?}, home {yard}", job.work.name(), at);
        }
        let hive = self
            .work_hive(job)
            .map_or_else(|_| "departed colony".into(), |h| format!("hive {}", h + 1));
        let action = match job.work {
            Work::Harvest { .. } if job.packing_limit() == 0 => "Harvest into bulk".into(),
            Work::RequeenReared { queen } => format!("Introduce queen {:06X}", queen & 0xFFFFFF),
            Work::Install(Instrument::Probe { box_index }) => {
                format!("Install probe in box {}", box_index + 1)
            }
            Work::Install(instrument) => format!("Install {}", instrument.name()),
            _ => job.work.name().into(),
        };
        format!("{action}: {yard}, {hive}")
    }

    pub fn keeper_drive_ticks(from: (i32, i32), to: (i32, i32)) -> u64 {
        (hex::distance(from, to) as f32 * Self::TRAVEL_TICKS_PER_TILE).ceil() as u64
    }

    pub fn work_eta(&self, keeper: usize) -> Vec<(String, u64)> {
        let Some(k) = self.workforce.keepers.get(keeper) else {
            return Vec::new();
        };
        let mut at = k.at;
        let mut tick = self.clock.tick;
        let mut out = Vec::new();
        if let Some(drive) = &k.journey {
            tick += drive.remaining;
            at = drive.to;
            out.push(("Drive".into(), tick));
        }
        if let Some(active) = &k.current {
            tick = wild::daylight_span(tick, active.remaining).1;
            out.push((self.work_label(&active.assignment), tick));
            if matches!(active.assignment.work, Work::Wild { kind, .. } if kind.needs_hive()) {
                let home = self.apiaries[active.assignment.apiary].pos;
                tick += Self::keeper_drive_ticks(at, home);
                at = home;
                out.push(("Bring colony home".into(), tick));
            }
        }
        for job in &k.queue {
            let Some(ap) = self.apiaries.get(job.apiary) else {
                continue;
            };
            let site = self.work_site(job);
            let drive = Self::keeper_drive_ticks(at, site);
            if drive > 0 {
                tick += drive;
                at = site;
                out.push((format!("Drive to {site:?}"), tick));
            }
            tick = wild::daylight_span(tick, self.work_duration(job, keeper)).1;
            out.push((self.work_label(job), tick));
            if let Work::InspectThen { work, .. } = &job.work {
                let action = Assignment {
                    work: *work.clone(),
                    ..job.clone()
                };
                tick = wild::daylight_span(tick, self.work_duration(&action, keeper)).1;
                out.push(("Conditional follow-up (if triggered)".into(), tick));
            }
            if matches!(job.work, Work::Wild { kind, .. } if kind.needs_hive()) {
                tick += Self::keeper_drive_ticks(at, ap.pos);
                at = ap.pos;
                out.push(("Bring colony home".into(), tick));
            }
        }
        out
    }

    fn work_duration(&self, job: &Assignment, keeper: usize) -> u64 {
        let skill = self.workforce.keepers[keeper].skill.duration_factor();
        if matches!(
            job.work,
            Work::Visit
                | Work::Wild { .. }
                | Work::Pack
                | Work::ExtractStored { .. }
                | Work::Install(Instrument::Gateway)
                | Work::SellRearedQueen { .. }
        ) {
            return (job.work.ticks() as f32 * skill).ceil().max(1.0) as u64;
        }
        let temper = self.work_hive(job).ok().map_or(0.0, |hi| {
            self.apiaries[job.apiary].hives[hi].queen.traits.temper
        });
        (job.work.ticks() as f32 * skill * (1.0 - 0.15 * temper))
            .ceil()
            .max(1.0) as u64
    }

    pub(super) fn step_keepers(&mut self) {
        let day = self.clock.is_day();
        for ki in 0..self.workforce.keepers.len() {
            let k = &mut self.workforce.keepers[ki];
            if let Some(delivery) = &mut k.delivery {
                let ap = &self.apiaries[delivery.assignment.apiary];
                delivery.hive.economy_step(
                    &self.clock,
                    ap.weather.temperature(&self.clock),
                    &mut self.rng,
                );
            }
            if day || k.journey.is_some() {
                k.available += 1;
            }
            if let Some(drive) = &mut k.journey {
                k.worked += 1;
                drive.remaining = drive.remaining.saturating_sub(1);
                if drive.remaining == 0 {
                    k.at = drive.to;
                    k.journey = None;
                    if let Some(mut delivery) = k.delivery.take() {
                        let ap = &mut self.apiaries[delivery.assignment.apiary];
                        ap.inbound = ap.inbound.saturating_sub(1);
                        delivery.hive.foraged_to = self.clock.tick;
                        self.workforce.next_hive_id += 1;
                        delivery.hive.work_id = self.workforce.next_hive_id;
                        delivery.assignment.hive = delivery.hive.work_id;
                        ap.hives.push(delivery.hive);
                        self.work_notice(ki, &delivery.assignment, Ok(delivery.message));
                        continue;
                    }
                    if !k.busy() {
                        k.idle_since = self.clock.tick;
                    }
                }
                continue;
            }
            if k.current.is_none() {
                let Some(job) = k.queue.front().cloned() else {
                    continue;
                };
                if let Err(why) = self.work_hive(&job) {
                    self.workforce.keepers[ki].queue.pop_front();
                    self.refund_work(&job);
                    self.work_notice(ki, &job, Err(why));
                    continue;
                }
                let site = self.work_site(&job);
                let k = &mut self.workforce.keepers[ki];
                if k.at != site {
                    let ticks = Self::keeper_drive_ticks(k.at, site);
                    k.journey = Some(Journey {
                        from: k.at,
                        to: site,
                        remaining: ticks,
                        total: ticks,
                    });
                    continue;
                }
                if !day {
                    continue;
                }
                if let Err(why) = self.require_work_ready(&job) {
                    self.workforce.keepers[ki].queue.pop_front();
                    self.refund_work(&job);
                    self.work_notice(ki, &job, Err(why));
                    continue;
                }
                let ticks = self.work_duration(&job, ki);
                let k = &mut self.workforce.keepers[ki];
                k.queue.pop_front();
                k.current = Some(ActiveWork {
                    assignment: job,
                    remaining: ticks,
                    total: ticks,
                });
            }
            if !day {
                continue;
            }
            let k = &mut self.workforce.keepers[ki];
            k.worked += 1;
            let current = k.current.as_mut().expect("started work");
            current.remaining -= 1;
            if current.remaining != 0 {
                continue;
            }
            let job = k.current.take().expect("completed work").assignment;
            k.idle_since = self.clock.tick;
            if !matches!(job.work, Work::InspectThen { .. }) {
                self.refund_work(&job);
            }
            let mut result = if let Work::Wild { kind, at } = job.work {
                match self.perform_wild_work(&job, kind, at) {
                    Ok((Some(hive), message)) => {
                        let home = self.apiaries[job.apiary].pos;
                        let k = &mut self.workforce.keepers[ki];
                        let total = Self::keeper_drive_ticks(k.at, home).max(1);
                        k.journey = Some(Journey {
                            from: k.at,
                            to: home,
                            remaining: total,
                            total,
                        });
                        k.delivery = Some(Delivery {
                            hive,
                            assignment: Assignment {
                                reserved: None,
                                ..job
                            },
                            message,
                        });
                        continue;
                    }
                    Ok((None, message)) => Ok(message),
                    Err(why) => Err(why),
                }
            } else {
                self.execute_work(&job, ki)
            };
            if result.is_ok() {
                self.remember_work(ki, &job);
            }
            if let Work::InspectThen { condition, work } = &job.work {
                let triggered = result.is_ok()
                    && self.work_hive(&job).ok().is_some_and(|hi| {
                        self.apiaries[job.apiary].hives[hi]
                            .obs
                            .last
                            .is_some_and(|s| s.tick == self.clock.tick && condition.matches(s))
                    });
                if triggered {
                    self.workforce.keepers[ki].queue.push_front(Assignment {
                        work: *work.clone(),
                        ..job.clone()
                    });
                    result = Ok(format!(
                        "Inspection: {}; {} activated",
                        condition.label(),
                        work.name()
                    ));
                } else {
                    self.refund_work(&job);
                    if result.is_ok() {
                        result = Ok(format!(
                            "Inspection: condition '{}' not met; follow-up skipped, reservation refunded",
                            condition.label()
                        ));
                    }
                }
            }
            self.work_notice(ki, &job, result);
        }
    }

    pub(super) fn work_notice(
        &mut self,
        keeper: usize,
        job: &Assignment,
        result: Result<String, String>,
    ) {
        let failed = result.is_err();
        if failed {
            self.record_swarm_failure(keeper, job);
        }
        let message = match result {
            Ok(msg) => msg,
            Err(why) => format!("{} failed: {why}", job.work.name()),
        };
        let follow_up = if !failed && matches!(job.work, Work::Inspect) {
            self.work_hive(job).ok().and_then(|hi| {
                let h = &self.apiaries[job.apiary].hives[hi];
                let concerns = h.obs.concerns(
                    self.clock.tick,
                    h.counts.food() as f32,
                    h.population() as f32,
                );
                let work = if concerns.contains(&Concern::LowStores) {
                    Work::Feed
                } else if concerns.contains(&Concern::PollenShort) {
                    Work::Patty
                } else if concerns.contains(&Concern::StorageFull) {
                    Work::AddBox {
                        deep: true,
                        tier: 0,
                    }
                } else {
                    return None;
                };
                Some(Assignment {
                    work,
                    reserved: None,
                    automatic: false,
                    ..job.clone()
                })
            })
        } else {
            None
        };
        let repeated = failed && job.automatic && self.record_blocked_order(keeper, job, &message);
        let inspection_alert = !failed
            && matches!(job.work, Work::Inspect | Work::InspectThen { .. })
            && self.inspection_needs_alert(job);
        let alert = (failed && !repeated) || inspection_alert;
        if !failed && job.automatic {
            self.workforce.keepers[keeper].blocked_order = None;
        }
        if !repeated {
            self.workforce.notices.push_back(WorkNotice {
                tick: self.clock.tick,
                keeper,
                message: message.clone(),
                failed,
                follow_up,
                target: Some((job.apiary, job.hive)),
                repeats: 0,
                last_tick: None,
            });
        }
        while self.workforce.notices.len() > 100 {
            self.workforce.notices.pop_front();
        }
        self.workforce.completed += 1;
        if !failed {
            self.workforce.keepers[keeper].jobs_done += 1;
            self.promote_keeper(keeper);
        }
        if !self.workforce.keepers[keeper].busy() {
            self.workforce.keepers[keeper].idle_since = self.clock.tick;
        }
        if !repeated {
            self.set_toast(message);
        }
        if alert && self.workforce.pause_on_alert {
            if self.speed != Speed::Paused {
                self.last_speed = self.speed;
            }
            self.speed = Speed::Paused;
        }
    }

    fn execute_work(&mut self, job: &Assignment, keeper: usize) -> Result<String, String> {
        let hi = self.work_hive(job)?;
        self.check_frame_work(job)?;
        // Reservations have just been returned to stock. Do not count them twice.
        self.require_work_ready(&Assignment {
            reserved: None,
            ..job.clone()
        })?;
        // Existing economy operations use the UI selection. Restore it before
        // returning so work in another yard never steals the player's focus.
        let selection = (self.sel_apiary, self.sel_hive, self.view, self.build_tier);
        self.sel_apiary = job.apiary;
        self.sel_hive = hi;
        self.view = ViewMode::Hive;
        let result = self.perform_work(job, hi, keeper);
        self.read_local_instruments(job.apiary);
        (self.sel_apiary, self.sel_hive, self.view, self.build_tier) = selection;
        self.clamp_selection();
        result
    }

    fn perform_work(
        &mut self,
        job: &Assignment,
        hi: usize,
        keeper: usize,
    ) -> Result<String, String> {
        let ai = job.apiary;
        match &job.work {
            Work::StoreFrame { .. } | Work::RestoreFrame { .. } | Work::ExtractStored { .. } => {
                return self.perform_frame_storage(job, hi);
            }
            Work::Visit => {}
            Work::RearQueens { mother } => return self.start_queen_batch(ai, hi, *mother),
            Work::RequeenReared { queen } => {
                let i = self.reared_queen_index(ai, *queen)?;
                let queen = self.workforce.breeding.queens.remove(i).queen;
                self.apiaries[ai].hives[hi].requeen(queen);
                self.workforce.breeding.record_queen_use(
                    self.clock.tick,
                    ai,
                    queen.id,
                    super::breeding::QueenUse::Introduced { hive: job.hive },
                );
                self.account_counts().queens_introduced += 1;
            }
            Work::SellRearedQueen { queen } => {
                let i = self.reared_queen_index(ai, *queen)?;
                self.workforce.breeding.queens.remove(i);
                self.workforce.breeding.record_queen_use(
                    self.clock.tick,
                    ai,
                    *queen,
                    super::breeding::QueenUse::Sold {
                        revenue: super::breeding::REARED_QUEEN_PRICE,
                    },
                );
                let revenue = match self
                    .breeding_accounting()
                    .uses
                    .last()
                    .expect("recorded queen sale")
                    .usage
                {
                    super::breeding::QueenUse::Sold { revenue } => revenue,
                    super::breeding::QueenUse::Introduced { .. } => {
                        unreachable!("a sale records a Sold queen use")
                    }
                };
                self.account_income(Category::QueenSales, revenue);
                self.account_counts().queens_sold += 1;
                return Ok(format!(
                    "Reared queen sold for ${}",
                    super::breeding::REARED_QUEEN_PRICE
                ));
            }
            Work::Install(instrument) => return self.install_instrument(ai, hi, *instrument),
            Work::MarkQueen => {
                if self.current_hive().is_queenless() {
                    return Err("No laying queen to mark".into());
                }
                let tick = self.clock.tick;
                let hive = self.current_hive_mut();
                hive.obs.marked_queen = Some(hive.queen.id);
                hive.obs.observe_queen(tick, hive.queen);
            }
            Work::QuickInspect => {
                self.record_inspection(ai, hi, true, keeper);
                let reading = self.apiaries[ai].hives[hi]
                    .obs
                    .quick
                    .expect("inspection just recorded");
                return Ok(format!(
                    "{} completed: {} bees; {} food. Brood not checked.",
                    self.work_label(job),
                    crate::units::bee_count(reading.population),
                    crate::units::honey_mass(reading.food)
                ));
            }
            Work::Pack => {
                if Self::packable(&self.apiaries[ai].stores) == 0 {
                    return Err("Need bulk honey and empty jars".into());
                }
                self.pack_jars();
            }
            Work::Wild { .. } => unreachable!("wild work is performed at its field site"),
            Work::Inspect | Work::InspectThen { .. } => {
                self.record_inspection(ai, hi, false, keeper);
                let hive = &self.apiaries[ai].hives[hi];
                let concerns = hive.obs.concerns(
                    self.clock.tick,
                    hive.counts.food() as f32,
                    hive.population() as f32,
                );
                let reading = hive.obs.last.expect("inspection just recorded");
                let advice = hive.obs.crowding_summary(self.clock.tick);
                let thermal = reading
                    .thermal
                    .map_or_else(|| "Thermal unknown".into(), |t| t.summary());
                let concerns = if concerns.is_empty() {
                    "No concerns in the recorded checks".into()
                } else {
                    concerns
                        .iter()
                        .map(|c| c.label())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                return Ok(format!(
                    "{} completed: {} bees; {} food; {} brood. {concerns}. {thermal}. {advice}",
                    self.work_label(job),
                    crate::units::bee_count(reading.population),
                    crate::units::honey_mass(reading.food),
                    crate::units::frames_of_brood(reading.brood)
                ));
            }
            Work::Feed | Work::Patty => {
                let (cost, amount) = if matches!(job.work, Work::Feed) {
                    (FEED_COST, FEED_PACK)
                } else {
                    (PATTY_COST, PATTY_PACK)
                };
                if self.wallet < cost {
                    return Err(format!("Not enough money (needs ${cost})"));
                }
                let hive = &mut self.apiaries[ai].hives[hi];
                let placed = if matches!(job.work, Work::Feed) {
                    hive.feed_syrup(amount)
                } else {
                    hive.store(Resource::Pollen, amount, Some(crate::pollen::Source::Patty))
                };
                if placed == 0 {
                    return Err(if matches!(job.work, Work::Feed) {
                        "No free drawn comb to store syrup; foundation cannot hold it. Open the colony/frame bench and consider a compatible food frame from a donor. No syrup charged".into()
                    } else {
                        "No space on the comb".into()
                    });
                }
                hive.note(MsgLevel::Notice, format!("{} supplied", job.work.name()));
                self.account_expense(Category::Feed, cost, cost);
            }
            Work::AddBox { deep, tier } => {
                if *tier >= N_TIERS {
                    return Err("Unknown material".into());
                }
                let stock = if *deep {
                    &self.apiaries[ai].stores.boxes
                } else {
                    &self.apiaries[ai].stores.half_boxes
                };
                if stock[*tier] == 0 {
                    return Err("Chosen super is no longer in stores".into());
                }
                if !self.apiaries[ai].hives[hi].add_box_of(*deep, Material::from_tier(*tier)) {
                    return Err("Hive cannot take another box".into());
                }
                if *deep {
                    self.apiaries[ai].stores.boxes[*tier] -= 1;
                } else {
                    self.apiaries[ai].stores.half_boxes[*tier] -= 1;
                }
            }
            Work::RemoveBox => {
                let before = self.current_hive().boxes();
                self.remove_top_box();
                if self.current_hive().boxes() == before {
                    return Err("Top box is occupied or is the brood box".into());
                }
            }
            Work::Upgrade => {
                let before = self.current_hive().woodenware();
                self.upgrade_woodenware();
                if self.current_hive().woodenware() == before {
                    return Err("No better woodenware available".into());
                }
            }
            Work::Harvest { frames, .. } => {
                if !self.apiaries[ai].stores.extractor {
                    return Err("No extractor at this yard".into());
                }
                // Opening the planned frames retires this keeper's old harvest plan,
                // even when the comb has since been emptied or moved away.
                if let Some(belief) = self.workforce.keepers[keeper]
                    .beliefs
                    .iter_mut()
                    .find(|b| b.hive == job.hive)
                {
                    belief.harvest_frames.retain(|fi| !frames.contains(fi));
                }
                if frames.is_empty()
                    || frames
                        .iter()
                        .any(|&fi| fi >= self.current_hive().frames.len())
                {
                    return Err("Harvest frames no longer exist".into());
                }
                let mut harvested = 0;
                for &fi in frames {
                    let kind = self.current_hive().frame_variety(fi);
                    let n = self.current_hive_mut().extract_frame(fi);
                    self.apiaries[ai].stores.add_honey(kind, n);
                    harvested += n;
                }
                if harvested == 0 {
                    return Err("No capped honey on the planned frames".into());
                }
                self.account_harvest(u64::from(harvested));
                let limit = job.packing_limit();
                let packed = if limit > 0 && Self::packable(&self.apiaries[ai].stores) > 0 {
                    self.pack_jars_up_to(limit)
                } else {
                    0
                };
                return Ok(format!(
                    "Harvested {}; packed {packed} jars, remainder in bulk",
                    crate::units::honey_mass(harvested as f32)
                ));
            }
            Work::Requeen(grade) => self.buy_queen(*grade).map_err(str::to_owned)?,
            Work::Split { slots, queen } => {
                self.split_precheck().map_err(str::to_owned)?;
                if slots.len() > FRAMES_PER_BOX
                    || slots
                        .iter()
                        .flatten()
                        .any(|&fi| fi >= self.current_hive().frames.len())
                {
                    return Err("Split frames no longer exist".into());
                }
                let mut chosen: Vec<_> = slots.iter().flatten().copied().collect();
                chosen.sort_unstable();
                if chosen.is_empty() || chosen.windows(2).any(|w| w[0] == w[1]) {
                    return Err("Choose distinct frames for the split".into());
                }
                let eligible = self.current_hive().splittable_frames();
                if chosen.iter().any(|fi| !eligible.contains(fi)) {
                    return Err(
                        "Split needs drawn deep frames; the planned frames have changed".into(),
                    );
                }
                if queen.is_some_and(|g| self.wallet < g.cost()) {
                    return Err("Not enough money for the requested queen".into());
                }
                self.perform_split_slots(slots, *queen)
                    .map_err(str::to_owned)?;
            }
            Work::SwapFrame { from, other, to } | Work::MoveBox { from, other, to } => {
                let dst = self.apiaries[ai]
                    .hives
                    .iter()
                    .position(|h| h.work_id == *other && !h.is_dead())
                    .ok_or("Destination colony has died or moved")?;
                if matches!(job.work, Work::SwapFrame { .. }) {
                    return self.move_frame(
                        FrameRef {
                            hive: hi,
                            frame: *from,
                        },
                        FrameRef {
                            hive: dst,
                            frame: *to,
                        },
                    );
                }
                if *to > self.apiaries[ai].hives[dst].boxes()
                    || self.apiaries[ai].hives[dst].boxes() > MAX_BOXES
                {
                    return Err("Destination box slot no longer exists".into());
                }
                return self.move_box(
                    BoxRef {
                        hive: hi,
                        box_i: *from,
                    },
                    BoxRef {
                        hive: dst,
                        box_i: *to,
                    },
                );
            }
            Work::Excluder { frame } => {
                if *frame >= self.current_hive().frames.len() {
                    return Err("Box no longer exists".into());
                }
                let previous = self.current_hive().selected_frame;
                self.current_hive_mut().selected_frame = *frame;
                self.current_hive_mut().toggle_excluder();
                self.current_hive_mut().selected_frame = previous;
            }
        }
        Ok(format!("{} completed", self.work_label(job)))
    }
}
