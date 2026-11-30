//! The App's side of wild colonies (ROADMAP §12): running the wild world,
//! noticing what is out there, and the trips the beekeeper books to catch it.

use super::*;
use crate::sim::drones;
use crate::sim::wild::{BaitHive, Caught};

const SWARM_ARRIVAL_GUIDANCE: &str = "Foundation is not drawn comb and this swarm arrives without food. Open the colony/frame bench to check stores and consider a compatible donor food frame. Syrup needs free drawn comb: it may not fit even when you can afford it. No food is supplied automatically.";

/// What booking a wild-colony job would come to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JobQuote {
    /// The yard the trip leaves from: the one selected.
    pub base: usize,
    pub at: (i32, i32),
    pub cost: u64,
    pub starts: u64,
    pub ends: u64,
}

impl App {
    /// Run the wild world for a tick, hang any swarm the player's own hives
    /// just threw, look round, and finish any job that is done.
    pub(super) fn step_wild(&mut self) {
        let tick = self.clock.tick;
        if tick.is_multiple_of(TICKS_PER_DAY) {
            self.refresh_drones();
        }
        self.wild.step(&self.clock, &mut self.world);
        for ai in 0..self.apiaries.len() {
            let pos = self.apiaries[ai].pos;
            for hi in 0..self.apiaries[ai].hives.len() {
                let Some((bees, queen)) = self.apiaries[ai].hives[hi].swarm_out.take() else {
                    continue;
                };
                let tree = self.wild.near(pos, 1, 2);
                let hive_id = self.work_target(ai, hi).expect("swarming colony exists");
                let source = crate::sim::wild::SwarmSource {
                    hive_id,
                    label: format!("Hive {} at {}", hi + 1, self.apiary_name(ai)),
                };
                self.wild.hang(tree, bees as f32, queen, tick, true);
                self.wild.swarms.last_mut().unwrap().source = Some(source);
            }
        }
        if tick.is_multiple_of(wild::LOOK_EVERY) {
            self.look_round();
        }
        self.step_jobs();
    }

    /// Every colony flying drones: the player's yards and the living wild.
    /// Hives on the road fly none.
    pub(super) fn drone_sources(&self) -> Vec<drones::Source> {
        let own = self.apiaries.iter().flat_map(|ap| {
            ap.hives.iter().map(|h| drones::Source {
                pos: ap.pos,
                adults: h.bees.len() as f32,
                crowding: h.crowding(),
                traits: h.queen.traits,
                own: true,
            })
        });
        let wild = self.wild.living().map(|c| drones::Source {
            pos: c.pos,
            adults: c.bees(),
            crowding: c.crowd() / c.cavity,
            traits: c.queen.traits,
            own: false,
        });
        own.chain(wild).collect()
    }

    /// Give every colony the drone pool its next queen would mate with, and
    /// redraw the congregations.
    pub(crate) fn refresh_drones(&mut self) {
        let sources = self.drone_sources();
        for ap in &mut self.apiaries {
            let pool = drones::pool_at(ap.pos, &sources);
            for h in &mut ap.hives {
                h.drones = pool;
            }
        }
        for c in self.wild.colonies.iter_mut().filter(|c| !c.dead) {
            c.drones = drones::pool_at(c.pos, &sources);
        }
        self.congregations = drones::congregations(&self.world, &sources, &self.clock);
    }

    pub(super) fn refresh_congregations(&mut self) {
        let sources = self.drone_sources();
        self.congregations = drones::congregations(&self.world, &sources, &self.clock);
    }

    /// Notice whatever is near a yard or near a patch the foragers are
    /// working, and raise the alarm over any swarm seen for the first time.
    fn look_round(&mut self) {
        let tick = self.clock.tick;
        let yards: Vec<(i32, i32)> = self.apiaries.iter().map(|a| a.pos).collect();
        let mut worked = ahash::AHashSet::new();
        for hive in self.apiaries.iter().flat_map(|a| &a.hives) {
            for m in &hive.known_flowers {
                if tick.saturating_sub(m.seen) <= TICKS_PER_DAY {
                    worked.insert(m.tile);
                }
            }
        }
        let seeing = |p: (i32, i32)| {
            yards
                .iter()
                .any(|&y| hex::distance(p, y) <= wild::APIARY_SEES)
                || (!worked.is_empty()
                    && hex::disc(p.0, p.1, wild::FORAGERS_SEE)
                        .iter()
                        .any(|t| worked.contains(t)))
        };
        let fresh = self.wild.look(tick, seeing);
        self.reveal_sighted(tick);
        for id in fresh {
            let Some(s) = self.wild.swarms.iter().find(|s| s.id == id) else {
                continue;
            };
            let (ai, d) = self.nearest_yard(s.pos);
            let km = d as f32 * crate::sim::tasmania::KM_PER_HEX;
            let whose = if s.from_player {
                "One of your colonies swarmed \u{2014} it"
            } else {
                "A wild swarm"
            };
            let msg = format!(
                "{whose} is hanging in a tree {km:.1} km from {} \u{2014} catch it \
                 from the Wild colonies window before it moves on",
                self.apiary_name(ai)
            );
            self.set_banner(MsgLevel::Alert, msg);
        }
    }

    /// Clear the fog off anything just seen, so its mark has ground to sit on.
    fn reveal_sighted(&mut self, tick: u64) {
        let seen: Vec<(i32, i32)> = self
            .wild
            .colonies
            .iter()
            .filter(|c| c.seen.is_some_and(|s| s.at == tick))
            .map(|c| c.pos)
            .chain(
                self.wild
                    .swarms
                    .iter()
                    .filter(|s| s.seen.is_some_and(|v| v.at == tick))
                    .map(|s| s.pos),
            )
            .collect();
        for (x, y) in seen {
            self.world.reveal(x, y);
        }
    }

    /// The yard closest to `p`, and how many hexes away it is.
    pub fn nearest_yard(&self, p: (i32, i32)) -> (usize, i32) {
        self.apiaries
            .iter()
            .enumerate()
            .map(|(i, a)| (i, hex::distance(a.pos, p)))
            .min_by_key(|&(_, d)| d)
            .unwrap_or((0, 0))
    }

    /// Where a job is, or `None` when the player doesn't know of its target.
    pub fn job_site(&self, kind: JobKind) -> Option<(i32, i32)> {
        match kind {
            JobKind::Catch(id) => self
                .wild
                .swarms
                .iter()
                .find(|s| s.id == id && s.seen.is_some())
                .map(|s| s.pos),
            JobKind::CollectBait(id) => self.wild.baits.iter().find(|b| b.id == id).map(|b| b.pos),
            JobKind::CutOut(id) => self
                .wild
                .colonies
                .iter()
                .find(|c| c.id == id && c.seen.is_some())
                .map(|c| c.pos),
            JobKind::PlaceBait(p) | JobKind::Explore(p) => Some(p),
        }
    }

    /// When the beekeeper is next free: once the last booked job is done.
    fn jobs_free_from(&self) -> u64 {
        self.jobs
            .last()
            .map_or(self.clock.tick, |j| j.ends.max(self.clock.tick))
    }

    /// What `kind` would cost and when it would be done, from the selected
    /// yard — or why it can't be booked.
    pub fn job_precheck(&self, kind: JobKind) -> Result<JobQuote, String> {
        let base = self.sel_apiary;
        let ap = &self.apiaries[base];
        let Some(at) = self.job_site(kind) else {
            return Err("you don't know where that is".into());
        };
        if self.jobs.iter().any(|j| j.kind == kind) {
            return Err("already booked".into());
        }
        match kind {
            JobKind::PlaceBait(p) => {
                if !self.world.explored(p.0, p.1) {
                    return Err("that ground hasn't been explored".into());
                }
                if !wild::bait_ground(&self.world, p) {
                    return Err("a bait hive needs dry ground".into());
                }
                let taken = self.wild.baits.iter().any(|b| b.pos == p)
                    || self.wild.living().any(|c| c.pos == p);
                if taken {
                    return Err("something already lives there".into());
                }
            }
            JobKind::CollectBait(id) | JobKind::Catch(id) | JobKind::CutOut(id) => {
                // One trip per target, whichever kind it is.
                if self.jobs.iter().any(|j| j.kind.target() == Some(id)) {
                    return Err("already booked".into());
                }
            }
            JobKind::Explore(_) => {}
        }
        if kind.needs_hive() {
            if ap.is_full() {
                return Err(format!("{} is full", self.apiary_name(base)));
            }
            if self.spare_woodenware(base).is_none() {
                return Err(format!(
                    "needs a box, lid and floor at {} to bring them home in",
                    self.apiary_name(base)
                ));
            }
        }
        let cost = wild::fuel(ap.pos, at) + kind.fee();
        if self.wallet < cost {
            return Err(format!("not enough money (needs ${cost})"));
        }
        let (starts, ends) =
            wild::daylight_span(self.jobs_free_from(), wild::work_ticks(kind, ap.pos, at));
        Ok(JobQuote {
            base,
            at,
            cost,
            starts,
            ends,
        })
    }

    /// Book `kind` from the selected yard: pay for it, load the empty hive it
    /// needs and hold a slot for the colony. Returns whether it was booked.
    pub fn book_job(&mut self, kind: JobKind) -> bool {
        let q = match self.job_precheck(kind) {
            Ok(q) => q,
            Err(why) => {
                self.set_toast(format!("Can't {}: {why}", kind.verb().to_lowercase()));
                return false;
            }
        };
        let kit = if kind.needs_hive() {
            let kit = self.take_hive_woodenware(q.base);
            self.apiaries[q.base].inbound += 1;
            kit
        } else {
            None
        };
        self.account_reserve(q.cost);
        self.next_job_id += 1;
        self.jobs.push(Job {
            id: self.next_job_id,
            kind,
            base: q.base,
            at: q.at,
            starts: q.starts,
            ends: q.ends,
            paid: q.cost,
            kit,
        });
        let done = self.when(q.ends);
        self.set_toast(format!(
            "Booked: {} \u{2014} ${}, done {done}",
            kind.verb().to_lowercase(),
            q.cost
        ));
        true
    }

    /// A tick as the player would say it: "today at 14:05", "tomorrow at
    /// 09:30", "in 3 days at 11:00".
    pub fn when(&self, tick: u64) -> String {
        let at = Clock { tick };
        let (h, m) = at.hhmm();
        let day = match at.total_days().saturating_sub(self.clock.total_days()) {
            0 => "today".to_string(),
            1 => "tomorrow".to_string(),
            n => format!("in {n} days"),
        };
        format!("{day} at {h:02}:{m:02}")
    }

    /// Call off a job that hasn't started: the money, the empty hive and the
    /// yard slot all come back, and the jobs after it move up.
    pub fn cancel_job(&mut self, id: u32) -> bool {
        let now = self.clock.tick;
        let Some(i) = self.jobs.iter().position(|j| j.id == id && j.starts > now) else {
            return false;
        };
        let job = self.jobs.remove(i);
        self.account_release(job.paid);
        self.give_back(&job);
        self.reschedule_jobs();
        self.set_toast(format!("Cancelled: {}", job.kind.verb().to_lowercase()));
        true
    }

    /// Lay the jobs not yet started end to end again from now.
    fn reschedule_jobs(&mut self) {
        let now = self.clock.tick;
        let mut from = now;
        for j in &mut self.jobs {
            if j.starts <= now {
                from = j.ends.max(now);
                continue;
            }
            let base = self.apiaries[j.base].pos;
            let (s, e) = wild::daylight_span(from, wild::work_ticks(j.kind, base, j.at));
            j.starts = s;
            j.ends = e;
            from = e;
        }
    }

    /// Return a job's empty hive to its yard's stores and free its slot.
    fn give_back(&mut self, job: &Job) {
        let ap = &mut self.apiaries[job.base];
        if job.kind.needs_hive() {
            ap.inbound = ap.inbound.saturating_sub(1);
        }
        if let Some((bt, lt, ft)) = job.kit {
            ap.stores.boxes[bt] += 1;
            ap.stores.lids[lt] += 1;
            ap.stores.floors[ft] += 1;
        }
    }

    /// Set a colony a job brought home down in its yard, in the job's hive.
    fn home_colony(&mut self, job: &Job, mut hive: Hive, carry: bool) -> Option<Hive> {
        let ap = &mut self.apiaries[job.base];
        hive.water_source = self.world.nearest_water(ap.pos);
        if let Some((bt, lt, ft)) = job.kit {
            hive.set_box_material(0, Material::from_tier(bt));
            hive.lid = Material::from_tier(lt);
            hive.floor = Material::from_tier(ft);
        }
        if carry {
            Some(hive)
        } else {
            ap.inbound = ap.inbound.saturating_sub(1);
            ap.hives.push(hive);
            None
        }
    }

    fn step_jobs(&mut self) {
        while self.jobs.first().is_some_and(|j| j.ends <= self.clock.tick) {
            let job = self.jobs.remove(0);
            self.account_consume_reserve(Category::TransportWild, job.paid);
            let (_, msg) = self.finish_wild_job(job, false);
            self.set_toast(msg);
        }
    }

    pub(super) fn finish_wild_job(&mut self, job: Job, carry: bool) -> (Option<Hive>, String) {
        let tick = self.clock.tick;
        let mut cargo = None;
        let yard = self.apiary_name(job.base);
        let home = self.apiaries[job.base].pos;
        let msg = match job.kind {
            JobKind::Catch(id) => {
                let found = self.wild.swarms.iter().position(|s| s.id == id && !s.gone);
                match found {
                    Some(i) => {
                        self.wild
                            .incidents
                            .resolve(id, wild::SwarmOutcome::Recovered, tick);
                        let s = self.wild.swarms.remove(i);
                        let n = s.bees.round() as usize;
                        let hive = Hive::from_swarm(home, tick, n, s.queen, &mut self.rng);
                        cargo = self.home_colony(&job, hive, carry);
                        format!("Caught the swarm and hived it at {yard}. {SWARM_ARRIVAL_GUIDANCE}")
                    }
                    None => {
                        self.wild
                            .incidents
                            .resolve(id, wild::SwarmOutcome::Departed, tick);
                        self.wild.swarms.retain(|s| s.id != id);
                        self.give_back(&job);
                        "The swarm had moved on by the time you got there".to_string()
                    }
                }
            }
            JobKind::PlaceBait(p) => {
                let id = self.wild.fresh_id();
                self.wild.baits.push(BaitHive {
                    id,
                    pos: p,
                    placed: tick,
                    caught: None,
                    seen_full: false,
                });
                "Bait hive set out".to_string()
            }
            JobKind::CollectBait(id) => {
                let found = self.wild.baits.iter().position(|b| b.id == id);
                match found.map(|i| self.wild.baits.remove(i)) {
                    Some(BaitHive {
                        caught: Some(Caught { bees, queen, .. }),
                        ..
                    }) => {
                        let n = bees.round() as usize;
                        let hive = Hive::from_swarm(home, tick, n, queen, &mut self.rng);
                        cargo = self.home_colony(&job, hive, carry);
                        format!(
                            "The bait hive had a swarm in it \u{2014} hived at {yard}. {SWARM_ARRIVAL_GUIDANCE}"
                        )
                    }
                    Some(_) => {
                        self.give_back(&job);
                        "The bait hive was empty \u{2014} brought it home".to_string()
                    }
                    None => {
                        self.give_back(&job);
                        "The bait hive's swarm had made it their own \u{2014} it's a wild \
                         colony now"
                            .to_string()
                    }
                }
            }
            JobKind::CutOut(id) => {
                let found = self
                    .wild
                    .colonies
                    .iter()
                    .position(|c| c.id == id && !c.dead);
                match found {
                    Some(i) => {
                        let c = self.wild.colonies.remove(i);
                        let survived = self.rng.random::<f32>() < wild::CUTOUT_QUEEN_SURVIVES;
                        let queen = if survived { Ok(c.queen) } else { Err(c.queen) };
                        let mut hive = Hive::from_cutout(
                            home,
                            tick,
                            c.bees().round() as usize,
                            c.comb_frames(),
                            queen,
                            c.drones,
                            &mut self.rng,
                        );
                        hive.reorient_until = tick + wild::CUTOUT_SETBACK_DAYS * TICKS_PER_DAY;
                        let honey = (c.stores * wild::CUTOUT_HONEY_SHARE) as u32;
                        self.apiaries[job.base]
                            .stores
                            .add_honey(Honey::Blend, honey);
                        cargo = self.home_colony(&job, hive, carry);
                        let queen = if survived {
                            "with their queen"
                        } else {
                            "but the queen was lost \u{2014} they're rearing another"
                        };
                        format!(
                            "Cut the colony out and hived it at {yard}, {queen}; {} of comb \
                             honey crushed",
                            crate::units::honey_mass(honey as f32)
                        )
                    }
                    None => {
                        self.wild.colonies.retain(|c| c.id != id);
                        self.give_back(&job);
                        "The hollow was empty \u{2014} the colony had died out".to_string()
                    }
                }
            }
            JobKind::Explore(p) => {
                for (x, y) in hex::disc(p.0, p.1, wild::EXPLORE_RADIUS) {
                    self.world.reveal(x, y);
                }
                self.wild
                    .look(tick, |q| hex::distance(q, p) <= wild::EXPLORE_RADIUS);
                self.reveal_sighted(tick);
                let colonies = self
                    .wild
                    .living()
                    .filter(|c| hex::distance(c.pos, p) <= wild::EXPLORE_RADIUS)
                    .count();
                let swarms = self
                    .wild
                    .hanging()
                    .filter(|s| hex::distance(s.pos, p) <= wild::EXPLORE_RADIUS)
                    .count();
                match (colonies, swarms) {
                    (0, 0) => "Explored: no bees living wild round there".to_string(),
                    _ => format!(
                        "Explored: found {colonies} wild {} and {swarms} {}",
                        if colonies == 1 { "colony" } else { "colonies" },
                        if swarms == 1 { "swarm" } else { "swarms" },
                    ),
                }
            }
        };
        (cargo, msg)
    }
}
