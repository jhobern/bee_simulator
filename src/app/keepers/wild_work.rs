use super::*;

impl App {
    /// A failed trip can confirm absence only once the keeper is at its site.
    /// Remote readiness checks do not add observations to the notebook.
    pub(super) fn record_swarm_failure(&mut self, keeper: usize, job: &Assignment) {
        if let Work::Wild {
            kind: JobKind::Catch(id),
            at,
        } = job.work
            && self.workforce.keepers[keeper].at == at
            && !self.wild.swarms.iter().any(|s| s.id == id && !s.gone)
        {
            self.wild
                .incidents
                .resolve(id, wild::SwarmOutcome::Departed, self.clock.tick);
        }
    }

    pub(super) fn work_site(&self, job: &Assignment) -> (i32, i32) {
        match job.work {
            Work::Wild { at, .. } => at,
            _ => self.apiaries[job.apiary].pos,
        }
    }

    pub(super) fn validate_wild_work(
        &self,
        base: usize,
        kind: JobKind,
        at: (i32, i32),
    ) -> Result<(), String> {
        if base >= self.apiaries.len() {
            return Err("No home yard".into());
        }
        if self.world.get(at.0, at.1).is_none() {
            return Err("That site is outside the map".into());
        }
        match kind {
            JobKind::Catch(id) => {
                if !self
                    .wild
                    .swarms
                    .iter()
                    .any(|s| s.id == id && !s.gone && s.seen.is_some())
                {
                    return Err("The swarm is no longer there".into());
                }
            }
            JobKind::CutOut(id) => {
                if !self.wild.living().any(|c| c.id == id && c.seen.is_some()) {
                    return Err("The wild colony is no longer there".into());
                }
            }
            JobKind::CollectBait(id) => {
                if !self.wild.baits.iter().any(|b| b.id == id) {
                    return Err("The bait hive is no longer there".into());
                }
            }
            JobKind::PlaceBait(p) => {
                if !self.world.explored(p.0, p.1) || !wild::bait_ground(&self.world, p) {
                    return Err("A bait hive needs explored dry ground".into());
                }
                if self.wild.baits.iter().any(|b| b.pos == p)
                    || self.wild.living().any(|c| c.pos == p)
                {
                    return Err("Something already lives there".into());
                }
            }
            JobKind::Explore(_) => {}
        }
        Ok(())
    }

    pub fn keeper_job_precheck(&self, kind: JobKind) -> Result<JobQuote, String> {
        let base = self.sel_apiary;
        let at = self.job_site(kind).ok_or("You don't know where that is")?;
        self.validate_wild_work(base, kind, at)?;
        let booked = self.workforce.keepers.iter().any(|k| {
            k.queue.iter().chain(k.current.iter().map(|c| &c.assignment))
                .chain(k.delivery.iter().map(|d| &d.assignment))
                .any(|j| matches!(j.work, Work::Wild { kind: other, .. } if other == kind || (kind.target().is_some() && kind.target() == other.target())))
        }) || self.jobs.iter().any(|j| j.kind == kind);
        if booked {
            return Err("Already booked".into());
        }
        let ap = &self.apiaries[base];
        let cost = wild::fuel(ap.pos, at) + kind.fee();
        if self.workforce.payment == Payment::UpFront {
            if self.wallet < cost {
                return Err(format!("Need ${cost} to pay up front"));
            }
            if kind.needs_hive() && self.spare_woodenware(base).is_none() {
                return Err("Needs a spare box, lid and floor to reserve".into());
            }
        }
        let ki = self.workforce.selected;
        let keeper = self.workforce.keepers.get(ki).ok_or("No keeper selected")?;
        let end_site = |j: &Assignment| {
            if matches!(j.work, Work::Wild { kind, .. } if kind.needs_hive()) {
                self.apiaries[j.apiary].pos
            } else {
                self.work_site(j)
            }
        };
        let from = keeper
            .queue
            .back()
            .map(end_site)
            .or_else(|| keeper.current.as_ref().map(|c| end_site(&c.assignment)))
            .or_else(|| keeper.journey.as_ref().map(|j| j.to))
            .unwrap_or(keeper.at);
        let free = self
            .work_eta(ki)
            .last()
            .map_or(self.clock.tick, |(_, tick)| *tick);
        let starts = free + Self::keeper_drive_ticks(from, at);
        let work = (kind.hours() * TICKS_PER_DAY as f32 / 24.0 * keeper.skill.duration_factor())
            .ceil() as u64;
        let mut ends = wild::daylight_span(starts, work).1;
        if kind.needs_hive() {
            ends += Self::keeper_drive_ticks(at, ap.pos);
        }
        Ok(JobQuote {
            base,
            at,
            cost,
            starts,
            ends,
        })
    }

    pub fn queue_wild_work(&mut self, kind: JobKind) {
        let result = self.keeper_job_precheck(kind).and_then(|q| {
            self.enqueue(Assignment {
                apiary: q.base,
                hive: 0,
                work: Work::Wild { kind, at: q.at },
                reserved: None,
                automatic: false,
            })
        });
        match result {
            Ok(()) => self.set_toast("Wild-colony work queued; manage it in Keepers"),
            Err(why) => self.set_toast(format!("Cannot queue {}: {why}", kind.verb())),
        }
    }

    pub(super) fn perform_wild_work(
        &mut self,
        job: &Assignment,
        kind: JobKind,
        at: (i32, i32),
    ) -> Result<(Option<Hive>, String), String> {
        self.validate_wild_work(job.apiary, kind, at)?;
        let ap = &self.apiaries[job.apiary];
        let cost = wild::fuel(ap.pos, at) + kind.fee();
        if self.wallet < cost {
            return Err(format!("Needs ${cost} for supplies and fuel"));
        }
        if kind.needs_hive() && ap.is_full() {
            return Err("The home yard is full".into());
        }
        let kit = if kind.needs_hive() {
            Some(
                self.take_hive_woodenware(job.apiary)
                    .ok_or("No box, lid and floor available")?,
            )
        } else {
            None
        };
        if kind.needs_hive() {
            self.apiaries[job.apiary].inbound += 1;
        }
        self.account_expense(Category::TransportWild, cost, cost);
        Ok(self.finish_wild_job(
            Job {
                id: 0,
                kind,
                base: job.apiary,
                at,
                starts: self.clock.tick,
                ends: self.clock.tick,
                paid: cost,
                kit,
            },
            true,
        ))
    }
}
