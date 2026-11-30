//! Free, unlimited yard-local protected storage, performed by queued keeper work.
//!
//! Brood-free, queen-free frames retain all food and comb indefinitely. Storing
//! installs free bare foundation; restoring consumes a pristine blank or stores
//! the outgoing developed frame. Extraction uses the yard's extractor and adds
//! only honey to bulk, leaving packing to the ordinary Pack job.
//!
//! Physical IDs survive moves and saves independently of render generations.
//! Reservations are derived from every keeper's pending/current jobs, so cancelling
//! releases them immediately. Storage transfers deliberately exclude concurrent
//! harvest/split/frame/box work on either affected colony.
use super::keepers::{Assignment, Work};
use super::*;
use crate::sim::apiary::StoredFrame;
use crate::sim::interior::{Cell, FRAME_ROWS_SHALLOW, Frame};

fn storage_move(work: &Work) -> bool {
    matches!(work, Work::StoreFrame { .. } | Work::RestoreFrame { .. })
}

fn stored_claim(work: &Work) -> Option<u64> {
    match work {
        Work::RestoreFrame { stored, .. } | Work::ExtractStored { stored } => Some(*stored),
        _ => None,
    }
}

fn live_claim(work: &Work) -> Option<(usize, u64)> {
    match work {
        Work::StoreFrame { slot, expected } | Work::RestoreFrame { slot, expected, .. } => {
            Some((*slot, *expected))
        }
        _ => None,
    }
}

fn inner(work: &Work) -> &Work {
    match work {
        Work::InspectThen { work, .. } => inner(work),
        _ => work,
    }
}

fn changes_frames(work: &Work) -> bool {
    matches!(
        work,
        Work::Harvest { .. }
            | Work::Split { .. }
            | Work::SwapFrame { .. }
            | Work::MoveBox { .. }
            | Work::RemoveBox
    )
}

fn affected_hives(job: &Assignment) -> [u64; 2] {
    match inner(&job.work) {
        Work::SwapFrame { other, .. } | Work::MoveBox { other, .. } => [job.hive, *other],
        _ => [job.hive, job.hive],
    }
}

fn frame_check(frame: &Frame) -> Result<(), String> {
    if ![FRAME_ROWS, FRAME_ROWS_SHALLOW].contains(&frame.rows)
        || frame.cells.len() != frame.rows * FRAME_COLS
    {
        return Err("Frame is on an unsupported comb grid; contents have been preserved".into());
    }
    if frame.cells.iter().any(|c| c.is_brood()) {
        return Err(
            "Brood is on that frame; storage cannot hold eggs, larvae or capped brood".into(),
        );
    }
    Ok(())
}

fn pristine(frame: &Frame) -> bool {
    frame.cells.iter().all(|c| matches!(c, Cell::Bare))
        && frame.cocoons.iter().all(|&n| n == 0)
        && frame.pollen.iter().all(|&n| n == 0)
        && frame.honey_mix.is_empty()
}

impl App {
    fn pending_frame_work(&self) -> impl Iterator<Item = &Assignment> {
        self.workforce.keepers.iter().flat_map(|k| {
            k.queue
                .iter()
                .chain(k.current.iter().map(|a| &a.assignment))
        })
    }

    pub fn stored_frame_busy(&self, ai: usize, id: u64) -> bool {
        self.pending_frame_work()
            .any(|j| j.apiary == ai && stored_claim(inner(&j.work)) == Some(id))
    }

    /// Eligibility without assigning IDs, moving frames, or changing observations.
    pub fn frame_storage_check(&self, ai: usize, hi: usize, fi: usize) -> Result<(), String> {
        let hive = self
            .apiaries
            .get(ai)
            .and_then(|a| a.hives.get(hi))
            .ok_or("No such colony")?;
        if hive.is_dead() {
            return Err("Colony has died".into());
        }
        let frame = hive.frames.get(fi).ok_or("No such frame")?;
        if !hive.is_queenless() && hive.queen_frame == fi {
            return Err("The queen is on that frame".into());
        }
        frame_check(frame)
    }

    fn stored_frame_index(&self, ai: usize, id: u64) -> Result<usize, String> {
        self.apiaries
            .get(ai)
            .and_then(|a| a.stores.frames.iter().position(|s| s.id == id))
            .ok_or_else(|| "Stored frame is no longer at this yard".into())
    }

    pub(super) fn check_frame_work(&self, job: &Assignment) -> Result<(), String> {
        let work = inner(&job.work);
        if let Some((slot, expected)) = live_claim(work) {
            let hi = self.work_hive(job)?;
            self.frame_storage_check(job.apiary, hi, slot)?;
            if expected == 0 || self.apiaries[job.apiary].hives[hi].frames[slot].id != expected {
                return Err("Planned frame has moved or been replaced".into());
            }
        }
        if let Some(id) = stored_claim(work) {
            let si = self.stored_frame_index(job.apiary, id)?;
            let stored = &self.apiaries[job.apiary].stores.frames[si];
            if stored.unsupported_grid {
                return Err(
                    "Frame is on an unsupported comb grid; contents have been preserved".into(),
                );
            }
            frame_check(&stored.frame)?;
            if id == 0 || stored.frame.id != id {
                return Err("Stored frame identity is invalid".into());
            }
            match work {
                Work::RestoreFrame { slot, .. } => {
                    let hi = self.work_hive(job)?;
                    if self.apiaries[job.apiary].hives[hi].frames[*slot].rows != stored.frame.rows {
                        return Err("Frames of different depth cannot swap slots".into());
                    }
                }
                Work::ExtractStored { .. } => {
                    if !self.apiaries[job.apiary].stores.extractor {
                        return Err("No extractor at this yard".into());
                    }
                    let honey: f32 = stored
                        .frame
                        .cells
                        .iter()
                        .filter(|c| c.is_honey())
                        .map(|c| c.amount())
                        .sum();
                    if honey < 0.5 {
                        return Err("No harvestable honey on the stored frame".into());
                    }
                }
                _ => {}
            }
        }
        for pending in self.pending_frame_work() {
            let other = inner(&pending.work);
            if let (Some(a), Some(b)) = (live_claim(work), live_claim(other))
                && a.1 != 0
                && a.1 == b.1
            {
                return Err("That physical frame is already reserved by a keeper".into());
            }
            if job.apiary != pending.apiary {
                continue;
            }
            if let (Some(a), Some(b)) = (stored_claim(work), stored_claim(other))
                && a == b
            {
                return Err("That stored frame is already reserved by a keeper".into());
            }
            let same_hive = affected_hives(job)
                .iter()
                .any(|id| affected_hives(pending).contains(id));
            if same_hive
                && ((storage_move(work) && changes_frames(other))
                    || (changes_frames(work) && storage_move(other)))
            {
                return Err(
                    "Finish or cancel conflicting harvest, split or frame/box work first".into(),
                );
            }
        }
        Ok(())
    }

    // Scan loaded identities before allocating, including transported colonies.
    // Keeping IDs from outstanding jobs prevents a removed frame's ID being reused.
    pub(super) fn sync_frame_allocator(&mut self) {
        let live = self
            .apiaries
            .iter()
            .flat_map(|a| &a.hives)
            .chain(self.moves.iter().flat_map(|m| m.cargo()))
            .chain(
                self.workforce
                    .keepers
                    .iter()
                    .filter_map(|k| k.delivery.as_ref().map(|d| &d.hive)),
            )
            .flat_map(|h| &h.frames)
            .map(|f| f.id);
        let stored = self
            .apiaries
            .iter()
            .flat_map(|a| &a.stores.frames)
            .flat_map(|s| [s.id, s.frame.id]);
        let pending = self.pending_frame_work().flat_map(|j| {
            [
                live_claim(inner(&j.work)).map_or(0, |(_, id)| id),
                stored_claim(inner(&j.work)).unwrap_or(0),
            ]
        });
        self.workforce.next_frame_id = live
            .chain(stored)
            .chain(pending)
            .max()
            .unwrap_or(0)
            .max(self.workforce.next_frame_id);
    }

    fn assign_frame_id(&mut self, ai: usize, hi: usize, fi: usize) -> Result<u64, String> {
        self.frame_storage_check(ai, hi, fi)?;
        if self.apiaries[ai].hives[hi].frames[fi].id == 0 {
            self.sync_frame_allocator();
            self.workforce.next_frame_id = self
                .workforce
                .next_frame_id
                .checked_add(1)
                .ok_or("Frame identity space exhausted")?;
            self.apiaries[ai].hives[hi].frames[fi].id = self.workforce.next_frame_id;
        }
        Ok(self.apiaries[ai].hives[hi].frames[fi].id)
    }

    pub fn queue_store_frame(&mut self, ai: usize, hi: usize, fi: usize) {
        match self.assign_frame_id(ai, hi, fi) {
            Ok(expected) => self.queue_work(ai, hi, Work::StoreFrame { slot: fi, expected }),
            Err(why) => self.set_toast(format!("Cannot store frame: {why}")),
        }
    }

    pub fn queue_restore_frame(&mut self, ai: usize, hi: usize, fi: usize, stored_id: u64) {
        match self.assign_frame_id(ai, hi, fi) {
            Ok(expected) => self.queue_work(
                ai,
                hi,
                Work::RestoreFrame {
                    stored: stored_id,
                    slot: fi,
                    expected,
                },
            ),
            Err(why) => self.set_toast(format!("Cannot restore frame: {why}")),
        }
    }

    pub fn queue_extract_stored(&mut self, ai: usize, stored_id: u64) {
        self.queue_work(ai, 0, Work::ExtractStored { stored: stored_id });
    }

    pub fn discard_stored_frame(&mut self, ai: usize, id: u64) {
        if self.stored_frame_busy(ai, id) {
            self.set_toast(
                "Cannot discard frame: reserved by a keeper; finish or cancel its job first",
            );
            return;
        }
        let si = match self.stored_frame_index(ai, id) {
            Ok(si) => si,
            Err(why) => {
                self.set_toast(format!("Cannot discard frame: {why}"));
                return;
            }
        };
        self.apiaries[ai].stores.frames.remove(si);
        self.mark_work_changed();
        self.set_toast(format!(
            "Discarded frame {id}, its comb and all contents. No refund."
        ));
    }

    pub(super) fn perform_frame_storage(
        &mut self,
        job: &Assignment,
        hi: usize,
    ) -> Result<String, String> {
        let ai = job.apiary;
        let tick = self.clock.tick;
        match job.work {
            Work::StoreFrame { slot, .. } => {
                let hive = &mut self.apiaries[ai].hives[hi];
                let rows = hive.frames[slot].rows;
                let mut frame = std::mem::replace(&mut hive.frames[slot], Frame::with_rows(rows));
                frame.rebuild_bits();
                self.apiaries[ai].stores.frames.push(StoredFrame {
                    id: frame.id,
                    frame,
                    stored_at: tick,
                    unsupported_grid: false,
                });
            }
            Work::RestoreFrame { stored, slot, .. } => {
                let si = self.stored_frame_index(ai, stored)?;
                let incoming = self.apiaries[ai].stores.frames.remove(si);
                let mut outgoing = std::mem::replace(
                    &mut self.apiaries[ai].hives[hi].frames[slot],
                    incoming.frame,
                );
                if !pristine(&outgoing) {
                    outgoing.rebuild_bits();
                    self.apiaries[ai].stores.frames.push(StoredFrame {
                        id: outgoing.id,
                        frame: outgoing,
                        stored_at: tick,
                        unsupported_grid: false,
                    });
                }
            }
            Work::ExtractStored { stored } => {
                let si = self.stored_frame_index(ai, stored)?;
                let frame = &mut self.apiaries[ai].stores.frames[si].frame;
                let kind = Honey::grade(&frame.honey_mix);
                let nectar: f32 = frame
                    .cells
                    .iter()
                    .filter(|c| c.is_nectar())
                    .map(|c| c.amount())
                    .sum();
                let harvested = frame.convert_honey(Cell::Comb);
                self.apiaries[ai].stores.add_honey(kind, harvested);
                self.account_harvest(u64::from(harvested));
                self.mark_work_changed();
                return Ok(format!(
                    "Extracted one stored frame: {} into bulk; {} nectar discarded. Comb retained; use Pack bulk honey to jar.",
                    crate::units::honey_mass(harvested as f32),
                    crate::units::honey_mass(nectar)
                ));
            }
            _ => unreachable!("storage work only"),
        }
        let hive = &mut self.apiaries[ai].hives[hi];
        hive.recount();
        hive.reset_interior_anim();
        for keeper in &mut self.workforce.keepers {
            for belief in keeper.beliefs.iter_mut().filter(|b| b.hive == job.hive) {
                belief.harvest_frames.clear();
            }
        }
        self.frame_swap = None;
        self.mark_work_changed();
        Ok(format!(
            "{} completed; free foundation, protected storage at this yard",
            job.work.name()
        ))
    }

    pub(super) fn rebuild_stored_frames(&mut self, old_cols: usize, old_deep_rows: usize) {
        for stored in self.apiaries.iter_mut().flat_map(|a| &mut a.stores.frames) {
            let frame = &mut stored.frame;
            if !stored.unsupported_grid && (old_cols, old_deep_rows) != (FRAME_COLS, FRAME_ROWS) {
                let old_shallow = (old_deep_rows / 2).max(1);
                let rows = if frame.rows == old_deep_rows {
                    FRAME_ROWS
                } else if frame.rows == old_shallow {
                    FRAME_ROWS_SHALLOW
                } else {
                    frame.rows
                };
                // Resample only a recognized grid; malformed contents remain intact
                // and frame_check explains why they cannot be moved or extracted.
                if old_cols > 0
                    && old_deep_rows > 0
                    && (frame.rows == old_deep_rows || frame.rows == old_shallow)
                    && old_cols.checked_mul(frame.rows) == Some(frame.cells.len())
                {
                    frame.resample(old_cols, frame.rows, rows);
                } else {
                    stored.unsupported_grid = true;
                }
            }
            frame.rebuild_bits();
        }
        self.sync_frame_allocator();
    }
}

#[cfg(test)]
mod tests;
