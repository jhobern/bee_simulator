use super::*;
use crate::sim::time::Clock;
use rand::{Rng, RngExt};

impl Hive {
    /// Simplified, purely-cosmetic in-hive traffic + queen, animated while the
    /// player is inside the hive. Hall bees mirror the foraging going on in the
    /// overworld (bees walking in to stash a load, or leaving to forage); the
    /// actual stores are owned by `forage_step`.
    pub fn interior_step(&mut self, clock: &Clock, forage_factor: f32, rng: &mut impl Rng) {
        let tick = clock.tick;
        let sel = self.selected_frame;

        // Make sure the queen's animated position is live and on her current
        // frame before anything else. On a fresh entry snap her onto her cell;
        // otherwise, when her logical frame has changed, crawl her across to it
        // (off the top edge and back in on the far face) rather than snapping,
        // so a frame change doesn't read as a teleport. A crossing already in
        // flight is left to finish.
        if !self.queen_anim.ready {
            self.snap_queen();
        } else if !self.queen_anim.crossing && self.queen_anim.frame != self.queen_frame {
            self.begin_frame_change(tick);
        }
        // Hand a finished exit leg over to the destination frame: once she has
        // crawled off the old face, drop her just above the new one and walk her
        // in to her cell.
        if self.queen_anim.crossing && tick >= self.queen_anim.arrive {
            self.queen_anim.crossing = false;
            self.enter_frame_walk(tick);
        }

        // 0. Detect freshly built/filled cells on the viewed frame and dispatch
        //    a worker to walk over and loiter on each one before it is revealed,
        //    so building and filling look like real jobs rather than pop into
        //    place.
        self.stage_work(sel, tick, rng);

        // 1. Advance bees that finished their current leg; retarget or retire.
        let bees = std::mem::take(&mut self.hall_bees);
        let mut survivors: Vec<HallBee> = Vec::with_capacity(bees.len());
        for mut b in bees {
            if !b.arrived(tick) {
                survivors.push(b);
                continue;
            }
            match b.job {
                HallJob::Deliver(_) => {
                    // Reached the storage/brood cell. The deposit is purely
                    // visual — the real stores are owned by forage_step — so we
                    // just turn the bee around and send it back down and out.
                    let rows = self.frames[b.frame].rows as f32;
                    b.from = b.to;
                    b.to = (b.to.0, rows + ENTRANCE_DEPTH);
                    b.depart = tick;
                    b.arrive = tick + leg_ticks(b.from, b.to);
                    b.job = HallJob::Leaving;
                    survivors.push(b);
                }
                HallJob::Leaving => {} // reached the exit — gone from the view
                HallJob::Resident => {
                    self.wander_resident(&mut b, tick, rng);
                    survivors.push(b);
                }
                HallJob::Working { until } => {
                    if tick >= until {
                        // The cell is finished; melt back into the resting crowd.
                        self.wander_resident(&mut b, tick, rng);
                        b.job = HallJob::Resident;
                        survivors.push(b);
                    } else {
                        // Loiter on the cell while the work completes.
                        b.from = b.to;
                        b.depart = tick;
                        b.arrive = until;
                        survivors.push(b);
                    }
                }
                HallJob::Dancing { .. } => {
                    // The dance is over; the recruiter rejoins the milling crowd.
                    self.wander_resident(&mut b, tick, rng);
                    b.job = HallJob::Resident;
                    survivors.push(b);
                }
            }
        }
        self.hall_bees = survivors;

        // Retire reveals whose worker has finished loitering — the real cell
        // contents now show through.
        self.work_spots.retain(|w| tick < w.reveal_at);

        // 2. Keep the resting house-bee population in step with how many bees
        // are currently home (nearly all of them at night or in the rain).
        self.restock_residents(tick, rng);

        // Entrance traffic follows the actual daylight: at night (or in heavy
        // weather that drops the forage factor) the doorway falls quiet and the
        // hive is all resting residents; by day foragers stream in and out.
        let light = clock.light();
        let traffic = self
            .hall_bees
            .iter()
            .filter(|b| matches!(b.job, HallJob::Deliver(_) | HallJob::Leaving))
            .count();
        // The entrance is always at the base of the stack, so a forager only
        // passes through the viewed frame if it lies between the doorway and the
        // bee's destination. `boxes_above` is how many boxes are stacked over
        // the viewed one; traffic bound for them transits up through here.
        let sel_rows = self.frames[sel].rows as f32;
        let box_i = frame_box(sel);
        let boxes_above = self.boxes().saturating_sub(box_i + 1);
        let has_comb = self.frames[sel].cells.iter().any(|c| !c.is_bare());
        let below_y = sel_rows + ENTRANCE_DEPTH; // just past the bottom edge
        let above_y = -ENTRANCE_DEPTH; // just past the top edge, up the stack

        // 2b. Waggle dancers: when foragers are actively advertising a rich
        //     patch, a few of them dance a figure-eight on the comb near the
        //     entrance to recruit nestmates — the classic waggle dance. Purely
        //     cosmetic; the recruitment itself is handled in `choose_flower`.
        let best_ad = self.flower_ads.values().copied().fold(0.0_f32, f32::max);
        let dancers = self
            .hall_bees
            .iter()
            .filter(|b| matches!(b.job, HallJob::Dancing { .. }))
            .count();
        if has_comb && light > 0.05 && best_ad > WAGGLE_DANCE_MIN && dancers < WAGGLE_DANCERS_MAX {
            let vigor = (best_ad / WAGGLE_MAX).clamp(0.0, 1.0);
            if rng.random::<f32>() < 0.18 * vigor {
                // Anchor on drawn comb in the lower-central "dance floor".
                let anchor_guess = (FRAME_COLS as f32 / 2.0, sel_rows * 0.72);
                if let Some((cx, cy)) = self.nearest_comb(sel, anchor_guess) {
                    let anchor = (cx as f32, cy as f32);
                    let until = tick + rng.random_range(70..=150);
                    self.hall_bees.push(HallBee {
                        frame: sel,
                        from: anchor,
                        to: anchor,
                        depart: tick,
                        arrive: until,
                        job: HallJob::Dancing { until },
                    });
                }
            }
        }

        // 3. Forager climbing up from the entrance to stash a load on THIS
        //    frame — only if the frame actually has drawn comb to store into.
        if has_comb && traffic < HALL_CAP && rng.random::<f32>() < 0.24 * forage_factor * light {
            let near = self.frame_center(sel);
            if let Some((cx, cy)) = self.nearest_comb(sel, near) {
                let to = (cx as f32, cy as f32);
                let from = (to.0, below_y);
                let kind = if rng.random::<f32>() < self.effective_pollen_ratio(clock.season()) {
                    Resource::Pollen
                } else {
                    Resource::Nectar
                };
                self.hall_bees.push(HallBee {
                    frame: sel,
                    from,
                    to,
                    depart: tick,
                    arrive: tick + leg_ticks(from, to),
                    job: HallJob::Deliver(kind),
                });
            }
        }

        // 4. Outbound forager leaving THIS frame down toward the entrance —
        //    again only where there is comb it could have been working.
        if has_comb && traffic < HALL_CAP && rng.random::<f32>() < 0.09 * light {
            let sx = rng.random_range(2..FRAME_COLS - 2);
            let sy = rng.random_range(1..sel_rows as usize).max(1);
            if !self.frames[sel].get(sx, sy).is_bare() {
                let from = (sx as f32, sy as f32);
                let to = (from.0, below_y);
                self.hall_bees.push(HallBee {
                    frame: sel,
                    from,
                    to,
                    depart: tick,
                    arrive: tick + leg_ticks(from, to),
                    job: HallJob::Leaving,
                });
            }
        }

        // 5. Pass-through traffic: bees bound for a box above this one climb up
        //    through the frame (entering the bottom edge, leaving the top), and
        //    bees returning from up top descend back through it. Rendered so an
        //    upper box no longer looks like the front door — its foragers are
        //    clearly just transiting the stack.
        if boxes_above > 0 && traffic < HALL_CAP {
            let flow = boxes_above as f32;
            // Upward: laden foragers heading for the supers above.
            if rng.random::<f32>() < 0.08 * forage_factor * light * flow {
                let x = rng.random_range(2..FRAME_COLS - 2) as f32;
                let from = (x, below_y);
                let to = (x, above_y);
                self.hall_bees.push(HallBee {
                    frame: sel,
                    from,
                    to,
                    depart: tick,
                    arrive: tick + leg_ticks(from, to),
                    job: HallJob::Leaving,
                });
            }
            // Downward: bees coming back down from the supers to head out.
            if rng.random::<f32>() < 0.08 * light * flow {
                let x = rng.random_range(2..FRAME_COLS - 2) as f32;
                let from = (x, above_y);
                let to = (x, below_y);
                self.hall_bees.push(HallBee {
                    frame: sel,
                    from,
                    to,
                    depart: tick,
                    arrive: tick + leg_ticks(from, to),
                    job: HallJob::Leaving,
                });
            }
        }

        // 6. Amble the queen. When the box is warm she wanders the brood nest
        //    freely; when it turns cold she is drawn into the cluster, ambling
        //    over the brood core and no longer strolling off to distant frames.
        //    She only sets off on a fresh stroll once her last walk has finished
        //    and she is not busy walking onto a cell to lay, so egg-laying walks
        //    (staged in `stage_work`) always play out uninterrupted.
        let pull = self.cluster_pull();
        let idle = tick >= self.queen_anim.lay_until && tick >= self.queen_anim.arrive;
        if idle && tick.is_multiple_of(3) {
            let qrows = self.frames[self.queen_frame].rows;
            let (cx, cy) = self.queen_cell;
            let mut qx = cx as f32 + rng.random_range(-1.0..=1.0);
            let mut qy = cy as f32 + rng.random_range(-1.0..=1.0);
            if pull > 0.3
                && let Some((bx, by)) = self.brood_centroid(self.queen_frame) {
                    qx += (bx - qx) * 0.5 * pull;
                    qy += (by - qy) * 0.5 * pull;
                }
            let qx = (qx.round() as i32).clamp(1, FRAME_COLS as i32 - 2);
            let qy = (qy.round() as i32).clamp(1, qrows as i32 - 2);
            // Slide there rather than snapping. Cell centres are at integer
            // (col, row) in comb-point space (see `comb_point`).
            self.walk_queen(self.queen_frame, (qx as f32, qy as f32), tick, 0);
        }
        // Occasionally she strolls to a neighbouring frame, but never crosses a
        // queen excluder. In the cold she instead edges back toward the brood
        // nest and stays put once she is on it. Held off while she is laying.
        if idle && tick.is_multiple_of(60) {
            let hi = self.queen_frame_limit();
            let nf = if pull > 0.3 {
                let target = self
                    .nearest_brood_frame(self.queen_frame)
                    .min(hi.saturating_sub(1));
                let step = (target as i32 - self.queen_frame as i32).signum();
                (self.queen_frame as i32 + step).clamp(0, hi as i32 - 1) as usize
            } else {
                let step: i32 = rng.random_range(-1..=1);
                (self.queen_frame as i32 + step).clamp(0, hi as i32 - 1) as usize
            };
            if nf != self.queen_frame {
                // Just update her logical frame; the next step animates the
                // crawl across (off this face's top edge and in on the new one)
                // so the stroll doesn't read as a teleport.
                self.queen_frame = nf;
            }
        }
    }

    /// Snap the queen's animated position onto her current logical cell/frame
    /// with no walk (used on entry only; frame hops now crawl across instead).
    fn snap_queen(&mut self) {
        let qrows = self.frames[self.queen_frame].rows.max(1);
        let to = (
            (self.queen_cell.0 as f32).min(FRAME_COLS as f32 - 1.0),
            (self.queen_cell.1 as f32).min(qrows as f32 - 1.0),
        );
        self.queen_anim = QueenAnim {
            frame: self.queen_frame,
            from: to,
            to,
            depart: 0,
            arrive: 0,
            lay_until: 0,
            ready: true,
            crossing: false,
        };
    }

    /// Begin animating a change of the queen's logical frame. When she is
    /// leaving the frame currently on screen she first crawls up off its top
    /// edge (the exit leg, completed in `interior_step`); a move that does not
    /// involve the on-screen frame either walks her in from the top edge (if the
    /// destination is on screen) or, being invisible, simply snaps.
    fn begin_frame_change(&mut self, tick: u64) {
        let sel = self.selected_frame;
        if self.queen_anim.frame == sel {
            let cur = self.queen_anim.pos(tick as f32);
            let edge = (cur.0.clamp(0.0, FRAME_COLS as f32 - 1.0), -ENTRANCE_DEPTH);
            self.queen_anim = QueenAnim {
                frame: sel,
                from: cur,
                to: edge,
                depart: tick,
                arrive: tick + leg_ticks(cur, edge),
                lay_until: 0,
                ready: true,
                crossing: true,
            };
        } else if self.queen_frame == sel {
            self.enter_frame_walk(tick);
        } else {
            self.snap_queen();
        }
    }

    /// Drop the queen just above her destination frame's top edge and walk her
    /// down onto her logical cell, so she crawls onto the face rather than
    /// popping into place.
    fn enter_frame_walk(&mut self, tick: u64) {
        let qrows = self.frames[self.queen_frame].rows.max(1);
        let to = (
            (self.queen_cell.0 as f32).min(FRAME_COLS as f32 - 1.0),
            (self.queen_cell.1 as f32).min(qrows as f32 - 1.0),
        );
        let from = (to.0, -ENTRANCE_DEPTH);
        self.queen_anim = QueenAnim {
            frame: self.queen_frame,
            from,
            to,
            depart: tick,
            arrive: tick + leg_ticks(from, to),
            lay_until: 0,
            ready: true,
            crossing: false,
        };
    }

    /// Start the queen walking from where she is now to frame-space cell `to` on
    /// `frame`, arriving after a paced leg; returns the arrival tick. `lay_extra`
    /// keeps her committed (unavailable to the amble) for that many ticks past
    /// arrival, so she settles over a cell she is about to lay in. Crossing to a
    /// different frame face snaps her there first (no sliding across the gap).
    fn walk_queen(&mut self, frame: usize, to: (f32, f32), tick: u64, lay_extra: u64) -> u64 {
        let from = if self.queen_anim.ready && self.queen_anim.frame == frame {
            self.queen_anim.pos(tick as f32)
        } else {
            to
        };
        let arrive = tick + leg_ticks(from, to);
        self.queen_anim = QueenAnim {
            frame,
            from,
            to,
            depart: tick,
            arrive,
            lay_until: if lay_extra > 0 { arrive + lay_extra } else { 0 },
            ready: true,
            crossing: false,
        };
        self.queen_frame = frame;
        self.queen_cell = (to.0 as usize, to.1 as usize);
        arrive
    }

    /// Compare the viewed frame against the last snapshot and, for each cell
    /// that was just built or filled, hold back its new look and send a worker
    /// bee to walk over and loiter on it first. Consumption and brood emergence
    /// update silently. Re-baselines (no animation) when the viewed frame
    /// changes or the snapshot is stale.
    fn stage_work(&mut self, sel: usize, tick: u64, rng: &mut impl Rng) {
        let len = self.frames[sel].cells.len();
        if self.snap_frame != sel || self.snap.len() != len {
            self.snap = self.frames[sel].cells.clone();
            self.snap_frame = sel;
            self.work_spots.clear();
            return;
        }
        let rows = self.frames[sel].rows;
        let mut staged = 0;
        // Reveal tick shared by every egg the queen lays this pass: she walks
        // onto the first (nearest) new egg cell and they all appear as she
        // settles, so brood never pops up on a cell she is not on.
        let mut egg_reveal: Option<u64> = None;
        for i in 0..len {
            let old = self.snap[i];
            let new = self.frames[sel].cells[i];
            if old.category() == new.category() {
                continue;
            }
            let is_new_egg =
                matches!(new, Cell::Egg { .. }) && !matches!(old, Cell::Egg { .. });
            if is_new_egg {
                // The queen herself lays this cell: walk her onto it (once) and
                // hold the egg back until she has arrived and settled there.
                if self.work_spots.iter().all(|w| w.idx != i) {
                    let cell = ((i % FRAME_COLS) as f32, (i / FRAME_COLS) as f32);
                    let reveal_at = match egg_reveal {
                        Some(r) => r,
                        None => {
                            let arrive = self.walk_queen(sel, cell, tick, QUEEN_LAY_LOITER);
                            let r = arrive + QUEEN_LAY_LOITER;
                            egg_reveal = Some(r);
                            r
                        }
                    };
                    self.work_spots.push(WorkSpot {
                        frame: sel,
                        idx: i,
                        display: old,
                        reveal_at,
                    });
                }
                self.snap[i] = new;
                continue;
            }
            if Self::work_worthy(old, new)
                && staged < WORK_MAX_PER_TICK
                && !self.work_spots.iter().any(|w| w.idx == i)
            {
                let to = ((i % FRAME_COLS) as f32 + 0.5, (i / FRAME_COLS) as f32 + 0.5);
                let from = (
                    (to.0 + rng.random_range(-6.0..6.0)).clamp(0.5, FRAME_COLS as f32 - 1.5),
                    (to.1 + rng.random_range(-4.0..4.0)).clamp(0.5, rows as f32 - 1.5),
                );
                let walk = leg_ticks(from, to);
                let reveal_at = tick + walk + WORK_LOITER;
                self.work_spots.push(WorkSpot {
                    frame: sel,
                    idx: i,
                    display: old,
                    reveal_at,
                });
                self.hall_bees.push(HallBee {
                    frame: sel,
                    from,
                    to,
                    depart: tick,
                    arrive: tick + walk,
                    job: HallJob::Working { until: reveal_at },
                });
                staged += 1;
            }
            self.snap[i] = new;
        }
    }

    /// Whether a cell change is one a worker bee visibly works at (building
    /// comb, storing food, ripening, or capping brood) versus a silent change
    /// like consumption or emergence. New eggs are handled separately — the
    /// queen walks onto those herself — so they are not listed here.
    fn work_worthy(old: Cell, new: Cell) -> bool {
        matches!(
            (old, new),
            (Cell::Bare, Cell::Comb)
                | (Cell::Comb, Cell::Honey(_))
                | (Cell::Comb, Cell::Nectar(_))
                | (Cell::Comb, Cell::Pollen(_))
                | (Cell::Nectar(_), Cell::Honey(_))
                | (Cell::Egg { .. }, Cell::Larva { .. })
                | (Cell::Larva { .. }, Cell::Capped { .. })
        )
    }

    /// Clear all interior-view animation state so re-entering the hive starts
    /// from a clean baseline (no change burst, no stale bees).
    pub fn reset_interior_anim(&mut self) {
        self.hall_bees.clear();
        self.work_spots.clear();
        self.snap.clear();
        self.snap_frame = usize::MAX;
        self.queen_anim.ready = false;
    }

    /// How hard the colony is clustering to keep warm, `0.0` (box at or above
    /// the brood ideal) to `1.0` (box at or below [`CLUSTER_COLD`]). Drives the
    /// residents — and, when strong, the queen — to pack onto the brood nest in
    /// the interior view.
    fn cluster_pull(&self) -> f32 {
        ((BROOD_IDEAL - self.hive_temp) / (BROOD_IDEAL - CLUSTER_COLD)).clamp(0.0, 1.0)
    }

    /// Centroid (in cell coordinates) of the brood on frame `fi`, if it holds
    /// any. The clustering bees and queen steer toward this warm core.
    fn brood_centroid(&self, fi: usize) -> Option<(f32, f32)> {
        let rows = self.frames[fi].rows;
        let (mut sx, mut sy, mut n) = (0.0f32, 0.0f32, 0.0f32);
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if self.frames[fi].get(x, y).is_brood() {
                    sx += x as f32 + 0.5;
                    sy += y as f32 + 0.5;
                    n += 1.0;
                }
            }
        }
        (n > 0.0).then(|| (sx / n, sy / n))
    }

    /// The brood frame nearest `fi` (or `fi` itself when it is one), used to
    /// steer a clustering bee or the queen back toward the nest.
    fn nearest_brood_frame(&self, fi: usize) -> usize {
        if is_brood_frame(fi) {
            return fi;
        }
        BROOD_FRAMES
            .iter()
            .copied()
            .filter(|&bf| bf < self.frames.len())
            .min_by_key(|&bf| (bf as i32 - fi as i32).unsigned_abs())
            .unwrap_or(fi)
    }

    /// Send a resting bee off on a short new leg: usually a small step across
    /// the comb, occasionally crawling onto a neighbouring frame.
    fn wander_resident(&self, b: &mut HallBee, tick: u64, rng: &mut impl Rng) {
        let pull = self.cluster_pull();
        let mut cx = b.to.0;
        let mut cy = b.to.1;
        // When the box is cold the colony packs tight: bees rarely leave the
        // brood frames, and any hop is toward the nest rather than a random one.
        if rng.random::<f32>() < 0.06 * (1.0 - pull) {
            let n = self.frames.len() as i32;
            let step: i32 = if rng.random::<bool>() { 1 } else { -1 };
            b.frame = (b.frame as i32 + step).clamp(0, n - 1) as usize;
        } else if pull > 0.3 && !is_brood_frame(b.frame) && rng.random::<f32>() < 0.4 {
            let target = self.nearest_brood_frame(b.frame);
            let step = (target as i32 - b.frame as i32).signum();
            b.frame = (b.frame as i32 + step).max(0) as usize;
        }
        let rows = self.frames[b.frame].rows as f32;
        cx = cx.clamp(0.5, FRAME_COLS as f32 - 1.5);
        cy = cy.clamp(0.5, rows - 1.5);
        let (mut nx, mut ny) = (
            (cx + rng.random_range(-5.0..5.0)).clamp(0.5, FRAME_COLS as f32 - 1.5),
            (cy + rng.random_range(-3.0..3.0)).clamp(0.5, rows - 1.5),
        );
        // Bias the step toward the brood core so the crowd draws in around it.
        if pull > 0.3
            && let Some((bx, by)) = self.brood_centroid(b.frame) {
                nx = (nx + (bx - nx) * 0.5 * pull).clamp(0.5, FRAME_COLS as f32 - 1.5);
                ny = (ny + (by - ny) * 0.5 * pull).clamp(0.5, rows - 1.5);
            }
        b.from = (cx, cy);
        b.to = (nx, ny);
        b.depart = tick;
        b.arrive = tick + leg_ticks(b.from, b.to);
    }

    /// Grow or trim the resting-resident population toward the number of bees
    /// currently at home. Spawns are capped per tick so a full brood box eases
    /// in over a fraction of a second rather than popping into existence.
    fn restock_residents(&mut self, tick: u64, rng: &mut impl Rng) {
        let want = self
            .population()
            .saturating_sub(self.bees_foraging())
            .min(MAX_RESIDENTS);
        let have = self
            .hall_bees
            .iter()
            .filter(|b| b.job == HallJob::Resident)
            .count();
        if have < want {
            for _ in 0..(want - have).min(24) {
                if let Some((frame, (sx, sy))) = self.random_resident_spot(rng) {
                    let rows = self.frames[frame].rows as f32;
                    let from = (sx as f32, sy as f32);
                    let to = (
                        (from.0 + rng.random_range(-3.0..3.0)).clamp(0.5, FRAME_COLS as f32 - 1.5),
                        (from.1 + rng.random_range(-2.0..2.0)).clamp(0.5, rows - 1.5),
                    );
                    self.hall_bees.push(HallBee {
                        frame,
                        from,
                        to,
                        depart: tick,
                        arrive: tick + leg_ticks(from, to),
                        job: HallJob::Resident,
                    });
                }
            }
        } else if have > want {
            let mut excess = have - want;
            let mut i = 0;
            while i < self.hall_bees.len() && excess > 0 {
                if self.hall_bees[i].job == HallJob::Resident {
                    self.hall_bees.swap_remove(i);
                    excess -= 1;
                } else {
                    i += 1;
                }
            }
        }
    }

    /// Pick a frame + cell for a new resting bee, weighting frames by how much
    /// comb they have drawn (and the brood extra) so bees cluster on the nest
    /// and only the odd one wanders an empty super.
    fn random_resident_spot(&self, rng: &mut impl Rng) -> Option<(usize, (usize, usize))> {
        let pull = self.cluster_pull();
        let weights: Vec<f32> = (0..self.frames.len())
            .map(|fi| {
                let drawn = self.frames[fi].count(|c| !c.is_bare()) as f32;
                // Cold packs the crowd onto the brood: brood frames gain weight
                // while the empty supers lose almost all appeal.
                let brood = if is_brood_frame(fi) {
                    drawn * (1.5 + pull * 8.0)
                } else {
                    0.0
                };
                drawn * (1.0 - 0.85 * pull) + brood + 0.5
            })
            .collect();
        let total: f32 = weights.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let mut pick = rng.random::<f32>() * total;
        let mut frame = self.frames.len() - 1;
        for (fi, w) in weights.iter().enumerate() {
            if pick < *w {
                frame = fi;
                break;
            }
            pick -= *w;
        }
        let rows = self.frames[frame].rows;
        // When clustering, sit right on or beside the brood so the nest is
        // visibly blanketed by bees.
        if pull > 0.3
            && let Some((bx, by)) = self.brood_centroid(frame) {
                let spread = 4.0 - 2.5 * pull;
                for _ in 0..8 {
                    let x = (bx + rng.random_range(-spread..spread))
                        .round()
                        .clamp(0.0, FRAME_COLS as f32 - 1.0) as usize;
                    let y = (by + rng.random_range(-spread..spread))
                        .round()
                        .clamp(0.0, rows as f32 - 1.0) as usize;
                    if !self.frames[frame].get(x, y).is_bare() {
                        return Some((frame, (x, y)));
                    }
                }
            }
        for _ in 0..8 {
            let x = rng.random_range(0..FRAME_COLS);
            let y = rng.random_range(0..rows);
            if !self.frames[frame].get(x, y).is_bare() {
                return Some((frame, (x, y)));
            }
        }
        Some((
            frame,
            (rng.random_range(0..FRAME_COLS), rng.random_range(0..rows)),
        ))
    }
}
