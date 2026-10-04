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

        // Make sure the queen's animated walk is live before anything else: on
        // a fresh entry (or if a frame she was planned on has been removed)
        // snap her onto her logical cell. Otherwise she always walks — even to
        // another frame face, which she reaches by rounding the frame's edge
        // (see `plan_queen`) rather than jumping there.
        if !self.queen_anim.ready
            || self.queen_anim.legs.iter().any(|l| l.frame >= self.frames.len())
        {
            self.snap_queen(tick);
        }
        while self.queen_anim.legs.len() > 1 && self.queen_anim.legs[0].until <= tick {
            self.queen_anim.legs.pop_front();
        }

        // 0. Detect freshly built/filled cells on the viewed frame and dispatch
        //    a worker to walk over and loiter on each one before it is revealed,
        //    so building and filling look like real jobs rather than pop into
        //    place. New eggs queue the queen herself to walk onto each in turn.
        self.stage_work(sel, tick, rng);

        // The colony may have moved her logically (laid on a frame face that
        // isn't being viewed, or an excluder pushed her down): walk her there.
        self.sync_queen(tick);

        // 1. Advance bees that finished their current leg; retarget or retire.
        let bees = std::mem::take(&mut self.hall_bees);
        // Each frame's brood core, found once per tick rather than rescanned
        // for every one of the thousands of residents finishing a step.
        let nests = self.brood_centroids();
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
                    self.wander_resident(&mut b, &nests, tick, rng);
                    survivors.push(b);
                }
                HallJob::Working { until } => {
                    if tick >= until {
                        // The cell is finished; melt back into the resting crowd.
                        self.wander_resident(&mut b, &nests, tick, rng);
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
                    self.wander_resident(&mut b, &nests, tick, rng);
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

        // 6. Amble the queen, but only once she has finished everything already
        //    planned, so egg-laying walks always play out uninterrupted.
        if tick >= self.queen_anim.free_at() {
            self.amble_queen(tick, rng);
        }
    }

    /// Place the queen on her logical cell/frame with no walk (used on entry).
    fn snap_queen(&mut self, tick: u64) {
        let qrows = self.frames[self.queen_frame].rows.max(1);
        let at = (
            (self.queen_cell.0 as f32).min(FRAME_COLS as f32 - 1.0),
            (self.queen_cell.1 as f32).min(qrows as f32 - 1.0),
        );
        self.queen_anim.legs.clear();
        self.queen_anim.legs.push_back(QueenLeg {
            frame: self.queen_frame,
            from: at,
            to: at,
            depart: tick,
            arrive: tick,
            until: tick,
        });
        self.queen_anim.ready = true;
    }

    /// If the queen's logical position (moved by the economy laying on a frame
    /// face that isn't being viewed, or by an excluder) differs from where her
    /// planned walk ends, plan a walk there. She first works through any eggs
    /// already queued for her: once the brood nest is packed the economy
    /// scatters eggs over neighbouring faces step by step, and chasing each
    /// switch would have her shuttling off and back onto the viewed face
    /// until she fell hopelessly behind.
    fn sync_queen(&mut self, tick: u64) {
        if tick < self.queen_anim.free_at() {
            return;
        }
        let Some(end) = self.queen_anim.end().copied() else {
            return;
        };
        let at = (end.to.0.round() as usize, end.to.1.round() as usize);
        if end.frame == self.queen_frame && at == self.queen_cell {
            return;
        }
        let rows = self.frames[self.queen_frame].rows;
        self.queen_cell = (
            self.queen_cell.0.min(FRAME_COLS - 1),
            self.queen_cell.1.min(rows.saturating_sub(1)),
        );
        let to = (self.queen_cell.0 as f32, self.queen_cell.1 as f32);
        self.plan_queen(self.queen_frame, to, QUEEN_LAY_LOITER, tick);
    }

    /// Queue the queen to walk from the end of her current plan to cell `to` on
    /// `frame` and stay there `dwell` ticks; returns the tick she arrives. A
    /// different frame face is reached by walking off this one round its
    /// nearest bar and back in on the other (see `frame_crossing`), so she
    /// never jumps.
    fn plan_queen(&mut self, frame: usize, to: (f32, f32), dwell: u64, tick: u64) -> u64 {
        self.plan_queen_paced(frame, to, dwell, tick, 1.0)
    }

    /// `plan_queen` at `pace` times her normal walking speed.
    fn plan_queen_paced(
        &mut self,
        frame: usize,
        to: (f32, f32),
        dwell: u64,
        tick: u64,
        pace: f32,
    ) -> u64 {
        let (f0, p0, mut t) = match self.queen_anim.end() {
            Some(l) => (l.frame, l.to, l.until.max(tick)),
            None => (frame, to, tick),
        };
        let mut start = p0;
        if f0 != frame {
            let (exit, entry) = self.frame_crossing(f0, p0, frame, to);
            let arrive = t + queen_leg_ticks(p0, exit, pace);
            let hops = (frame as i64 - f0 as i64).unsigned_abs().clamp(1, 4);
            let until = arrive + QUEEN_CROSS_TICKS * hops;
            self.queen_anim.legs.push_back(QueenLeg {
                frame: f0,
                from: p0,
                to: exit,
                depart: t,
                arrive,
                until,
            });
            t = until;
            start = entry;
        }
        let arrive = t + queen_leg_ticks(start, to, pace);
        self.queen_anim.legs.push_back(QueenLeg {
            frame,
            from: start,
            to,
            depart: t,
            arrive,
            until: arrive + dwell,
        });
        arrive
    }

    /// Where the queen leaves frame `f0` (walking from `p`) and where she
    /// reappears on frame `f1` (heading for `q`) when changing faces. Within a
    /// box she rounds whichever side, bottom or top bar gives the shortest walk
    /// (the frames hang aligned, so she reappears at the same edge spot); to
    /// climb into the box above she leaves over the top bar and comes up from
    /// the bottom of the frame above, and the reverse going down. Both points
    /// sit just off the comb so the switch happens out of sight.
    fn frame_crossing(
        &self,
        f0: usize,
        p: (f32, f32),
        f1: usize,
        q: (f32, f32),
    ) -> ((f32, f32), (f32, f32)) {
        let off = QUEEN_EDGE_OFF;
        let r0 = self.frames[f0].rows as f32;
        let r1 = self.frames[f1].rows as f32;
        let (b0, b1) = (frame_box(f0), frame_box(f1));
        if b0 != b1 {
            let (exit_y, entry_y, d0, d1) = if b1 > b0 {
                (-off, r1 - 1.0 + off, p.1 + off, r1 - 1.0 + off - q.1)
            } else {
                (r0 - 1.0 + off, -off, r0 - 1.0 + off - p.1, q.1 + off)
            };
            let x = p.0 + (q.0 - p.0) * d0 / (d0 + d1).max(0.01);
            return ((x, exit_y), (x, entry_y));
        }
        // The shortest walk from `p` to `q` that touches an edge line is the
        // straight line from `p` to `q` mirrored across that line. Worked in
        // display-scaled space, where rows count double.
        let (px, py) = (p.0, p.1 * 2.0);
        let (qx, qy) = (q.0, q.1 * 2.0);
        let mut best: Option<(f32, (f32, f32))> = None;
        for lx in [-off, FRAME_COLS as f32 - 1.0 + off] {
            let rx = 2.0 * lx - qx;
            let y = py + (qy - py) * (lx - px) / (rx - px);
            let cost = (rx - px).hypot(qy - py);
            if best.is_none_or(|(c, _)| cost < c) {
                best = Some((cost, (lx, y / 2.0)));
            }
        }
        for ly in [-off * 2.0, (r0 - 1.0 + off) * 2.0] {
            let ry = 2.0 * ly - qy;
            let x = px + (qx - px) * (ly - py) / (ry - py);
            let cost = (qx - px).hypot(ry - py);
            if best.is_none_or(|(c, _)| cost < c) {
                best = Some((cost, (x, ly / 2.0)));
            }
        }
        let pt = best.map_or(p, |(_, pt)| pt);
        (pt, pt)
    }

    /// Send the idle queen on a short stroll: a few cells along a gently
    /// wandering heading over drawn comb, then a pause to inspect cells, like a
    /// real queen patrolling the brood nest. When the box is cold she is drawn
    /// into the cluster over the brood. Now and then (or, when cold, to rejoin
    /// the brood nest) she rounds the frame's edge onto a neighbouring face.
    /// Never crosses a queen excluder.
    fn amble_queen(&mut self, tick: u64, rng: &mut impl Rng) {
        let Some(end) = self.queen_anim.end().copied() else {
            return;
        };
        let pull = self.cluster_pull();
        let hi = self.queen_frame_limit();
        let fi = end.frame.min(hi - 1);

        let hop_to = if pull > 0.3 {
            let nests = self.brood_centroids();
            let target = self.nearest_brood_frame(fi, &nests).min(hi - 1);
            let step = (target as i32 - fi as i32).signum();
            (step != 0 && rng.random::<f32>() < 0.3).then(|| (fi as i32 + step) as usize)
        } else if rng.random::<f32>() < 0.04 {
            let step: i32 = if rng.random::<bool>() { 1 } else { -1 };
            let nf = (fi as i32 + step).clamp(0, hi as i32 - 1) as usize;
            (nf != fi).then_some(nf)
        } else {
            None
        };
        if let Some(nf) = hop_to
            && let Some(cell) = self.nearest_drawn(nf, end.to)
        {
            let pause = rng.random_range(4..=12);
            self.plan_queen(nf, (cell.0 as f32, cell.1 as f32), pause, tick);
            self.queen_frame = nf;
            self.queen_cell = cell;
            return;
        }

        let rows = self.frames[fi].rows;
        let (cx, cy) = end.to;
        let nest = self.brood_centroid(fi);
        let w = if pull > 0.3 { 0.5 * pull } else { 0.08 };
        let mut heading = self.queen_anim.heading + rng.random_range(-0.9..0.9);
        let mut target = None;
        for _ in 0..6 {
            let len = rng.random_range(1.5..4.0);
            let mut tx = cx + heading.cos() * len;
            let mut ty = cy + heading.sin() * len * 0.5;
            if let Some((bx, by)) = nest {
                tx += (bx - tx) * w;
                ty += (by - ty) * w;
            }
            let ix = (tx.round() as i32).clamp(1, FRAME_COLS as i32 - 2) as usize;
            let iy = (ty.round() as i32).clamp(1, rows as i32 - 2) as usize;
            if (ix as f32, iy as f32) != (cx, cy) && !self.frames[fi].get(ix, iy).is_bare() {
                target = Some((ix, iy));
                break;
            }
            // Blocked by the frame's edge or undrawn foundation: turn away.
            heading += std::f32::consts::PI * rng.random_range(0.5..1.5);
        }
        self.queen_anim.heading = heading;
        let (ix, iy) = target.unwrap_or((
            (cx.round() as usize).min(FRAME_COLS - 1),
            (cy.round() as usize).min(rows - 1),
        ));
        let pause = rng.random_range(4..=14);
        self.plan_queen(fi, (ix as f32, iy as f32), pause, tick);
        self.queen_frame = fi;
        self.queen_cell = (ix, iy);
    }

    /// The drawn (non-bare) cell on frame `fi` nearest `near`, if any.
    fn nearest_drawn(&self, fi: usize, near: (f32, f32)) -> Option<(usize, usize)> {
        let rows = self.frames[fi].rows;
        let mut best: Option<((usize, usize), f32)> = None;
        for y in 0..rows {
            for x in 0..FRAME_COLS {
                if !self.frames[fi].get(x, y).is_bare() {
                    let dx = x as f32 - near.0;
                    let dy = (y as f32 - near.1) * 2.0;
                    let d = dx * dx + dy * dy;
                    if best.is_none_or(|(_, bd)| d < bd) {
                        best = Some(((x, y), d));
                    }
                }
            }
        }
        best.map(|(c, _)| c)
    }

    /// Queue the queen to walk onto each freshly-laid egg cell on frame `sel` in
    /// turn — nearest first, then the nearest to that, and so on — holding each
    /// egg back until she has settled on its cell, so eggs appear one by one
    /// beneath her instead of a whole batch popping up at once. Eggs in cells
    /// right beside where she stops are laid from that same spot, one after
    /// another, as a real queen turns to the next cell rather than walking to it.
    /// She strolls unhurried, quickening only as a backlog of eggs builds up.
    fn queue_queen_laying(&mut self, sel: usize, mut eggs: Vec<(usize, Cell)>, tick: u64) {
        let cell_of = |i: usize| ((i % FRAME_COLS) as f32, (i / FRAME_COLS) as f32);
        let start = self.queen_anim.end().map_or((0.0, 0.0), |l| l.to);
        let mut at = start;
        let mut round = Vec::with_capacity(eggs.len());
        while !eggs.is_empty() {
            let dist = |c: (f32, f32)| (c.0 - at.0).powi(2) + ((c.1 - at.1) * 2.0).powi(2);
            let k = (0..eggs.len())
                .min_by(|&a, &b| dist(cell_of(eggs[a].0)).total_cmp(&dist(cell_of(eggs[b].0))))
                .unwrap_or(0);
            let egg = eggs.swap_remove(k);
            at = cell_of(egg.0);
            round.push(egg);
        }

        // Group the round into stops: each egg joins the current stop if its
        // cell touches the one she is standing on.
        let mut stops: Vec<LayStop> = Vec::new();
        for egg in round {
            let c = cell_of(egg.0);
            match stops.last_mut() {
                Some((spot, group))
                    if (c.0 - spot.0).abs() <= 1.0 && (c.1 - spot.1).abs() <= 1.0 =>
                {
                    group.push(egg)
                }
                _ => stops.push((c, vec![egg])),
            }
        }

        // Eggs simply wait for her, so she only quickens gradually as the
        // backlog builds rather than sprinting after every fresh batch.
        let behind = self.queen_anim.free_at().saturating_sub(tick);
        let rush = (behind as f32 / QUEEN_MAX_BACKLOG as f32).min(1.0);
        let pace = 1.0 + (QUEEN_MAX_PACE - 1.0) * rush;
        let dwell = if rush > 0.5 { QUEEN_LAY_LOITER_BUSY } else { QUEEN_LAY_LOITER };

        for (spot, group) in stops {
            let free = self.queen_anim.free_at();
            // Far behind, the eggs show as she finishes her current round.
            let arrive = (free.saturating_sub(tick) <= QUEEN_MAX_BACKLOG).then(|| {
                let stay = dwell * group.len() as u64;
                self.plan_queen_paced(sel, spot, stay, tick, pace)
            });
            for (k, (i, display)) in group.into_iter().enumerate() {
                let reveal_at = arrive.map_or(free, |a| a + dwell * (k as u64 + 1));
                self.work_spots.push(WorkSpot {
                    frame: sel,
                    idx: i,
                    display,
                    reveal_at,
                });
            }
        }
        if self.queen_frame == sel
            && let Some(end) = self.queen_anim.end()
            && end.frame == sel
        {
            self.queen_cell = (end.to.0.round() as usize, end.to.1.round() as usize);
        }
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
        // Eggs laid on this frame since the last look: the queen walks onto
        // each in turn (see `queue_queen_laying`) and each appears beneath her.
        let mut new_eggs: Vec<(usize, Cell)> = Vec::new();
        for i in 0..len {
            let old = self.snap[i];
            let new = self.frames[sel].cells[i];
            if old.category() == new.category() {
                continue;
            }
            let is_new_egg =
                matches!(new, Cell::Egg { .. }) && !matches!(old, Cell::Egg { .. });
            if is_new_egg {
                // She only lays in empty comb, so until she gets there the cell
                // shows empty — whatever was in it (a bee that just emerged,
                // stores eaten) has already gone.
                if self.work_spots.iter().all(|w| w.idx != i) {
                    new_eggs.push((i, Cell::Comb));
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
        if !new_eggs.is_empty() {
            self.queue_queen_laying(sel, new_eggs, tick);
        }
    }

    /// What the interior view shows for cell `(x, y)` of frame `fi`: the held
    /// look of a pending [`WorkSpot`] there, else the cell itself.
    pub fn shown_cell(&self, fi: usize, x: usize, y: usize) -> Cell {
        let idx = y * FRAME_COLS + x;
        self.work_spots
            .iter()
            .find(|w| w.frame == fi && w.idx == idx)
            .map_or_else(|| self.frames[fi].get(x, y), |w| w.display)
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
                | (Cell::Honey(_), Cell::CappedHoney(_))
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

    /// [`Hive::brood_centroid`] for every frame, or none at all when the box is
    /// warm enough that the crowd isn't drawn toward the brood.
    fn brood_centroids(&self) -> Vec<Option<(f32, f32)>> {
        if self.cluster_pull() > 0.3 {
            (0..self.frames.len()).map(|fi| self.brood_centroid(fi)).collect()
        } else {
            Vec::new()
        }
    }

    /// The frame holding brood nearest `fi` (or `fi` itself when it does), per
    /// [`Hive::brood_centroids`], used to steer a clustering bee or the queen back toward the nest.
    fn nearest_brood_frame(&self, fi: usize, nests: &[Option<(f32, f32)>]) -> usize {
        let has_brood = |f: usize| nests.get(f).is_some_and(|n| n.is_some());
        if has_brood(fi) {
            return fi;
        }
        (0..nests.len())
            .filter(|&f| has_brood(f))
            .min_by_key(|&f| (f as i32 - fi as i32).unsigned_abs())
            .unwrap_or(fi)
    }

    /// Send a resting bee off on a short new leg: usually a small step across
    /// the comb, occasionally crawling onto a neighbouring frame.
    fn wander_resident(
        &self,
        b: &mut HallBee,
        nests: &[Option<(f32, f32)>],
        tick: u64,
        rng: &mut impl Rng,
    ) {
        let pull = self.cluster_pull();
        let mut cx = b.to.0;
        let mut cy = b.to.1;
        // When the box is cold the colony packs tight: bees rarely leave the
        // brood frames, and any hop is toward the nest rather than a random one.
        // Within the nest they keep shuffling between brood frames, so the
        // cluster blankets all of it instead of piling onto its outer edge.
        let n = self.frames.len() as i32;
        let has_brood = |f: i32| nests.get(f as usize).is_some_and(|c| c.is_some());
        let step: i32 = if rng.random::<bool>() { 1 } else { -1 };
        if rng.random::<f32>() < 0.06 * (1.0 - pull) {
            b.frame = (b.frame as i32 + step).clamp(0, n - 1) as usize;
        } else if pull > 0.3 && !has_brood(b.frame as i32) {
            if rng.random::<f32>() < 0.4 {
                let target = self.nearest_brood_frame(b.frame, nests);
                let step = (target as i32 - b.frame as i32).signum();
                b.frame = (b.frame as i32 + step).max(0) as usize;
            }
        } else if pull > 0.3 && rng.random::<f32>() < 0.1 && has_brood(b.frame as i32 + step) {
            b.frame = (b.frame as i32 + step) as usize;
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
            && let Some((bx, by)) = nests.get(b.frame).copied().flatten() {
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
            .min(MAX_POP);
        let have = self
            .hall_bees
            .iter()
            .filter(|b| b.job == HallJob::Resident)
            .count();
        if have < want {
            let spots = ResidentSpots::new(self);
            for _ in 0..(want - have).min(RESIDENT_SPAWN_PER_TICK) {
                if let Some((frame, (sx, sy))) = self.random_resident_spot(&spots, rng) {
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
    /// and only the odd one wanders an empty super. `spots` is the frame
    /// weighting, worked out once per restock rather than once per bee.
    fn random_resident_spot(
        &self,
        spots: &ResidentSpots,
        rng: &mut impl Rng,
    ) -> Option<(usize, (usize, usize))> {
        let pull = spots.pull;
        if spots.total <= 0.0 {
            return None;
        }
        let mut pick = rng.random::<f32>() * spots.total;
        let mut frame = self.frames.len() - 1;
        for (fi, w) in spots.weights.iter().enumerate() {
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
            && let Some((bx, by)) = spots.centroids.get(frame).copied().flatten() {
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

/// Where the queen stands to lay, and the eggs (cell index, held-back look)
/// she lays from there in turn.
type LayStop = ((f32, f32), Vec<(usize, Cell)>);

/// How a restock spreads new resting bees over the frames: each frame's
/// weight (drawn comb, with the brood nest favoured as the colony clusters) and,
/// when clustering, its brood centroid.
struct ResidentSpots {
    pull: f32,
    weights: Vec<f32>,
    total: f32,
    centroids: Vec<Option<(f32, f32)>>,
}

impl ResidentSpots {
    fn new(hive: &Hive) -> Self {
        let pull = hive.cluster_pull();
        let weights: Vec<f32> = (0..hive.frames.len())
            .map(|fi| {
                let drawn = hive.frames[fi].count(|c| !c.is_bare()) as f32;
                // Cold packs the crowd onto the brood: frames gain weight for
                // the brood they actually hold, so the cluster spreads over the
                // whole nest, while the empty supers lose almost all appeal.
                let brood = hive.frames[fi].count(|c| c.is_brood()) as f32;
                drawn * (1.0 - 0.85 * pull) + brood * (2.0 + pull * 10.0) + 0.5
            })
            .collect();
        let total = weights.iter().sum();
        let centroids = hive.brood_centroids();
        Self { pull, weights, total, centroids }
    }
}

/// SplitMix64 finaliser: a cheap, well-mixed hash so cosmetic crowd motion can
/// be derived statelessly from a seed and an epoch.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A hash mapped onto `0.0..1.0`.
fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// A drone's walking pace in cell-widths per tick: a lumbering amble, slower
/// than a worker's scurry or the queen's stroll but plainly walking. Each step
/// is walked at this pace at the end of its rhythm; the rest it loafs.
const DRONE_SPEED: f32 = 0.3;
/// Loaf-and-amble rhythm of a drone, in ticks (each drone picks its own length
/// within this range so they never move in step).
const DRONE_PERIOD: (f32, f32) = (70.0, 170.0);
/// Steps a drone takes drifting from one favourite haunt on the comb to the
/// next, so it shuffles a few cells at a time rather than crossing the frame.
const DRONE_ROAM_STEPS: u64 = 6;

impl Hive {
    /// Where loafing drone `i` sits on frame `fi` at fractional time `time`
    /// (whole tick plus renderer sub-tick), or `None` if the frame has no drawn
    /// comb for it to sit on. Drones are pure cosmetics, so this is derived
    /// statelessly from a per-drone seed: each one loafs on a drawn cell for a
    /// spell, then lumbers a few cells to the next, drifting slowly between
    /// haunts. Shared by the GUI and terminal views so both agree.
    pub fn drone_pos(&self, fi: usize, i: usize, time: f32) -> Option<(f32, f32)> {
        let seed = mix(((fi as u64) << 32) ^ (i as u64) ^ 0xD20E_0000);
        let period = DRONE_PERIOD.0 + unit(mix(seed ^ 1)) * (DRONE_PERIOD.1 - DRONE_PERIOD.0);
        let t = time.max(0.0) / period + unit(mix(seed ^ 2)) * DRONE_ROAM_STEPS as f32;
        let k = t.floor() as u64;
        let a = self.drone_spot(fi, seed, k)?;
        let b = self.drone_spot(fi, seed, k + 1)?;
        let d = (b.0 - a.0).hypot((b.1 - a.1) * 2.0);
        // Smoothstep peaks at 1.5x its average, so pace the walk on that.
        let walk = (1.5 * d / DRONE_SPEED).clamp(1.0, period * 0.5);
        let w = ((t.fract() * period - (period - walk)) / walk).clamp(0.0, 1.0);
        let e = w * w * (3.0 - 2.0 * w);
        Some((a.0 + (b.0 - a.0) * e, a.1 + (b.1 - a.1) * e))
    }

    /// The drawn cell drone `seed` loafs on during step `k`: a point drifting
    /// between two hashed haunts, jostled a little, snapped onto drawn comb.
    fn drone_spot(&self, fi: usize, seed: u64, k: u64) -> Option<(f32, f32)> {
        let rows = self.frames[fi].rows as f32;
        let haunt = |j: u64| {
            let h = mix(seed ^ j.wrapping_mul(0xA24B_AED4_963E_E407));
            (
                1.0 + unit(h) * (FRAME_COLS as f32 - 3.0),
                1.0 + unit(mix(h)) * (rows - 3.0).max(0.0),
            )
        };
        let j = k / DRONE_ROAM_STEPS;
        let s = (k % DRONE_ROAM_STEPS) as f32 / DRONE_ROAM_STEPS as f32;
        let (h0, h1) = (haunt(j), haunt(j + 1));
        let jh = mix(seed ^ k.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ 7);
        let near = (
            h0.0 + (h1.0 - h0.0) * s + (unit(jh) - 0.5) * 3.0,
            h0.1 + (h1.1 - h0.1) * s + (unit(mix(jh)) - 0.5) * 1.5,
        );
        self.nearest_drawn(fi, near)
            .map(|(x, y)| (x as f32, y as f32))
    }
}
