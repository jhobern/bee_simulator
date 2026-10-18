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
        // Whether this is the tick the view opened on: the hall is empty only
        // after `reset_interior_anim`, which entering a hive does. The crowd is
        // stocked already settled on that tick, and the queen's court has to be
        // too, or the bees nearest her are called up and visibly rush in to
        // close the ring while the player watches.
        let opening = self.hall_bees.is_empty();

        // Make sure the queen's animated walk is live before anything else: on
        // a fresh entry (or if a frame she was planned on has been removed)
        // snap her onto her logical cell. Otherwise she always walks — even to
        // another frame face, which she reaches by rounding the frame's edge
        // (see `plan_queen`) rather than jumping there.
        if !self.queen_anim.ready
            || self
                .queen_anim
                .legs
                .iter()
                .any(|l| l.frame >= self.frames.len())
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
        // Where the resting crowd is already standing, so bees finishing a leg
        // can pick a spot with a little room around it.
        let mut crowd = Crowd::new(&bees);
        // Where the queen is standing this tick, so the bees attending her can
        // keep station on her as she walks.
        let court = self.queen_anim.at(tick as f64);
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
                    //
                    // She does set the load down, though. Keeping it meant she
                    // walked all the way up the frame to a cell, turned round
                    // and carried her nectar back out of the door still wearing
                    // it, which is not a delivery.
                    b.load = None;
                    let rows = self.frames[b.frame].rows as f32;
                    b.walk_to((b.to.0, rows + ENTRANCE_DEPTH), tick, 0);
                    b.job = HallJob::Leaving;
                    survivors.push(b);
                }
                HallJob::Leaving => {} // reached the exit — gone from the view
                HallJob::Resident => {
                    crowd.release(b.frame, b.to);
                    // An attendant holds her place beside the queen until her
                    // turn in the court is up, and then simply walks off into
                    // the crowd as an ordinary bee.
                    let on_duty = b.chore == Chore::Attend
                        && court.is_some_and(|(qf, _)| qf == b.frame)
                        && rng.random::<f32>() >= COURT_TURNOVER;
                    if on_duty {
                        let (_, q) = court.expect("checked just above");
                        let rows = self.frames[b.frame].rows;
                        take_station(&mut b, q, rows, tick, rng, false);
                        crowd.claim(b.frame, b.to);
                    } else {
                        leave_court(&mut b);
                        self.wander_resident(&mut b, &nests, &mut crowd, tick, rng);
                    }
                    survivors.push(b);
                }
                HallJob::Working { until } => {
                    if tick >= until {
                        if b.load.is_some() {
                            // She came in with a load, and the cell she filled
                            // has just appeared under her. Her trip is over:
                            // she turns round and goes back out of the door.
                            let rows = self.frames[b.frame].rows as f32;
                            b.load = None;
                            b.walk_to((b.to.0, rows + ENTRANCE_DEPTH), tick, 0);
                            b.job = HallJob::Leaving;
                        } else {
                            // House work finished; melt back into the crowd.
                            crowd.release(b.frame, b.to);
                            self.wander_resident(&mut b, &nests, &mut crowd, tick, rng);
                            b.job = HallJob::Resident;
                        }
                        survivors.push(b);
                    } else {
                        // Loiter on the cell while the work completes.
                        b.from = b.to;
                        b.depart = tick;
                        b.arrive = until;
                        b.until = until;
                        survivors.push(b);
                    }
                }
                HallJob::Dancing { .. } => {
                    // The dance is over; the recruiter rejoins the milling crowd.
                    self.wander_resident(&mut b, &nests, &mut crowd, tick, rng);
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

        // 2b. Top the queen's court back up from the bees already around her.
        self.hold_court(tick, rng, opening);

        // 2c. Gather an audience round whatever dances are being performed.
        self.watch_dances(sel, tick, rng);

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
        //     Which patch each dancer is advertising is real, though: she
        //     carries the tile, and the dance's angle and length are read off
        //     it (see `Dance`), so two bees working different ground dance
        //     visibly different dances.
        let best_ad = self.flower_ads.values().copied().fold(0.0_f32, f32::max);
        let dancers = self
            .hall_bees
            .iter()
            .filter(|b| matches!(b.job, HallJob::Dancing { .. }))
            .count();
        if has_comb && light > 0.05 && best_ad > WAGGLE_DANCE_MIN && dancers < WAGGLE_DANCERS_MAX {
            let vigor = (best_ad / WAGGLE_MAX).clamp(0.0, 1.0);
            if rng.random::<f32>() < 0.18 * vigor {
                // Somewhere on the lower-central "dance floor". Aiming every
                // dancer at the one point in the middle of it resolved to the
                // same cell every time, so the dancers piled up on top of each
                // other in a heap instead of taking the floor.
                //
                // She needs room for the whole figure-eight, too. The floor
                // sits low on the frame, which is right — dancing happens by
                // the entrance — but a dancer anchored on the bottom row ran
                // her waggle straight off the bottom of the comb, where the
                // views fade a bee out as she leaves the frame. She dimmed
                // away on the run and came back on the return loop, over and
                // over. Keep the anchor far enough in that the dance stays on
                // the wax whichever way the sun points it — both before the
                // snap, so she looks for comb in the right part of the frame,
                // and after it, because a colony whose comb is only a band
                // across the middle of a tall frame would otherwise be snapped
                // straight back out to the edge again.
                let margin = Dance::max_extent();
                let fit = |v: f32, span: f32, m: f32| {
                    let (lo, hi) = (m, span - 1.0 - m);
                    if lo < hi {
                        v.clamp(lo, hi)
                    } else {
                        // A frame too short to hold a whole dance: centre her
                        // and let the edges take what they must.
                        (span - 1.0) * 0.5
                    }
                };
                let fit_both = |(x, y): (f32, f32)| {
                    (
                        fit(x, FRAME_COLS as f32, margin),
                        fit(y, sel_rows, margin * COMB_ROW_ASPECT),
                    )
                };
                let anchor_guess = fit_both((
                    FRAME_COLS as f32 * rng.random_range(DANCE_FLOOR_X.0..DANCE_FLOOR_X.1),
                    sel_rows * rng.random_range(DANCE_FLOOR_Y.0..DANCE_FLOOR_Y.1),
                ));
                if let (Some((cx, cy)), Some(tile)) = (
                    self.nearest_comb(sel, anchor_guess),
                    self.advertised_patch(rng),
                ) {
                    let anchor = fit_both((cx as f32, cy as f32));
                    // A dancer needs room to run her figure-eight, and her
                    // followers need room to stand round her.
                    let crowded = self.hall_bees.iter().any(|b| {
                        b.frame == sel
                            && matches!(b.job, HallJob::Dancing { .. })
                            && (b.to.0 - anchor.0).hypot(b.to.1 - anchor.1) < DANCE_SPACING
                    });
                    if !crowded {
                        let until = tick + rng.random_range(70..=150);
                        self.hall_bees.push(
                            HallBee::new(
                                sel,
                                anchor,
                                anchor,
                                tick,
                                HallJob::Dancing { until, tile },
                            )
                            .holding(until),
                        );
                    }
                }
            }
        }

        // 3. Forager climbing up from the entrance to stash a load on THIS
        //    frame — only if the frame actually has drawn comb to store into.
        if has_comb && traffic < HALL_CAP && rng.random::<f32>() < 0.24 * forage_factor * light {
            // Somewhere on the frame, not its centre. Every courier aiming at
            // the middle meant `nearest_cell` kept returning the same handful
            // of cells, so they all climbed the same column from the entrance
            // in single file and walked through one another doing it.
            let near = (
                rng.random_range(1.0..FRAME_COLS as f32 - 1.0),
                rng.random_range(0.0..sel_rows.max(1.0)),
            );
            let kind = if rng.random::<f32>() < self.effective_pollen_ratio(clock.season()) {
                Resource::Pollen
            } else {
                Resource::Nectar
            };
            // She tops up a cell that already holds her kind of store rather
            // than an empty one. The cells that actually *fill* are filled by
            // the couriers `stage_work` sends up (that is where the stores
            // really change), so a bee sent to empty comb here would set her
            // load down and leave the cell as bare as she found it — which is
            // exactly what it looked like.
            if let Some((cx, cy)) = self.nearest_cell(sel, near, |c| match kind {
                Resource::Pollen => c.is_pollen(),
                _ => c.is_nectar() || matches!(c, Cell::Honey(_)),
            }) {
                let to = (cx as f32, cy as f32);
                let from = (to.0, below_y);
                self.hall_bees.push(
                    HallBee::new(sel, from, to, tick, HallJob::Deliver(kind)).carrying(Some(kind)),
                );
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
                self.hall_bees
                    .push(HallBee::new(sel, from, to, tick, HallJob::Leaving));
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
                self.hall_bees
                    .push(HallBee::new(sel, from, to, tick, HallJob::Leaving));
            }
            // Downward: bees coming back down from the supers to head out.
            if rng.random::<f32>() < 0.08 * light * flow {
                let x = rng.random_range(2..FRAME_COLS - 2) as f32;
                let from = (x, above_y);
                let to = (x, below_y);
                self.hall_bees
                    .push(HallBee::new(sel, from, to, tick, HallJob::Leaving));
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
    ///
    /// Rows are read in order and the first of two equally near cells wins, so
    /// this is a plain row-major search — but a row no cell of which can beat
    /// the best found so far is skipped whole. The vertical term alone is a
    /// lower bound on a row's distance, and the comparison below is strict, so
    /// nothing a skipped row holds could have won.
    pub(super) fn nearest_drawn(&self, fi: usize, near: (f32, f32)) -> Option<(usize, usize)> {
        #[cfg(test)]
        scans::charge_frame_scan();
        let rows = self.frames[fi].rows;
        let mut best: Option<((usize, usize), f32)> = None;
        for y in 0..rows {
            let dy = (y as f32 - near.1) * 2.0;
            let floor = dy * dy;
            if best.is_some_and(|(_, bd)| floor >= bd) {
                continue;
            }
            #[cfg(test)]
            scans::charge_scanned_cells(FRAME_COLS);
            for x in 0..FRAME_COLS {
                if !self.frames[fi].get(x, y).is_bare() {
                    let dx = x as f32 - near.0;
                    let d = dx * dx + floor;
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
            let dist = |c: (f32, f32)| (c.0 - at.0).powi(2) + (c.1 - at.1).powi(2);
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
        let dwell = if rush > 0.5 {
            QUEEN_LAY_LOITER_BUSY
        } else {
            QUEEN_LAY_LOITER
        };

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
            let is_new_egg = matches!(new, Cell::Egg { .. }) && !matches!(old, Cell::Egg { .. });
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
                // A bee standing on a cell stands at that cell's *integer*
                // frame coordinates — the same place the queen is walked to
                // when she lays, and the same place the renderers draw a cell's
                // centre. Staging her half a cell along each axis put her over
                // the cell's corner, which on the honeycomb's staggered even
                // rows is a cell and a half from the one she is filling.
                let to = ((i % FRAME_COLS) as f32, (i / FRAME_COLS) as f32);
                // Food arriving in an empty cell came in through the front
                // door, so the bee who fills it walks up from the entrance with
                // her load visibly on her rather than appearing out of the
                // crowd empty-handed. Everything else — wax drawn, nectar
                // ripened, brood capped — is house work done on the spot.
                let load = match (old, new) {
                    (Cell::Comb, Cell::Pollen(_)) => Some(Resource::Pollen),
                    (Cell::Comb, Cell::Nectar(_)) => Some(Resource::Nectar),
                    _ => None,
                };
                let from = match load {
                    Some(_) => (to.0, rows as f32 + ENTRANCE_DEPTH),
                    None => (
                        (to.0 + rng.random_range(-6.0..6.0)).clamp(0.5, FRAME_COLS as f32 - 1.5),
                        (to.1 + rng.random_range(-4.0..4.0)).clamp(0.5, rows as f32 - 1.5),
                    ),
                };
                let walk = leg_ticks(from, to, 1.0);
                let reveal_at = tick + walk + WORK_LOITER;
                self.work_spots.push(WorkSpot {
                    frame: sel,
                    idx: i,
                    display: old,
                    reveal_at,
                });
                // A courier holds her cell as long as the reveal needs, then
                // turns round and leaves; `interior_step` sends her back out of
                // the door once the `Working` spell is up.
                self.hall_bees.push(
                    HallBee::new(sel, from, to, tick, HallJob::Working { until: reveal_at })
                        .holding(reveal_at)
                        .carrying(load),
                );
                staged += 1;
            }
            self.snap[i] = new;
        }
        if !new_eggs.is_empty() {
            self.queue_queen_laying(sel, new_eggs, tick);
        }
    }

    /// A stamp over the display overrides in force on frame `fi` at `tick`:
    /// everything [`Hive::shown_frame`] would lay over the frame's own cells.
    ///
    /// Paired with [`crate::sim::interior::Frame::generation`], this is the
    /// whole of what the drawn comb is made of, and a renderer caching its mesh
    /// needs both.
    ///
    /// A *counter* would not do here, which is the one thing worth saying about
    /// this. The other derived state in the hive changes only when something
    /// writes to it, so a bump at the write site covers it. A work spot instead
    /// expires on its own: the cell goes back to its real contents the moment
    /// `tick` passes `reveal_at`, with nothing mutated and nothing to bump. So
    /// the stamp is taken from the holds *as they stand at this tick* — which
    /// also covers spots being added, pruned or revealed, and costs one pass
    /// over a list that is at most a few spots long.
    pub fn shown_frame_key(&self, fi: usize, tick: u64) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        for w in self
            .work_spots
            .iter()
            .filter(|w| w.frame == fi && tick < w.reveal_at)
        {
            mix(w.idx as u64);
            // The held *look*, not the spot's identity: two spots holding the
            // same cell at the same contents draw the same comb.
            mix(Self::cell_fingerprint(w.display));
        }
        h
    }

    /// Everything about a cell that the drawing can see, as one number.
    ///
    /// `Cell` carries `f32` amounts and so cannot derive `Hash`; the bit
    /// pattern is used instead, which is exactly right here because two
    /// amounts that are bitwise equal draw identically.
    fn cell_fingerprint(c: Cell) -> u64 {
        let (tag, payload) = match c {
            Cell::Bare => (0u64, 0u64),
            Cell::Comb => (1, 0),
            Cell::Honey(a) => (2, a.to_bits() as u64),
            Cell::CappedHoney(a) => (10, a.to_bits() as u64),
            Cell::Nectar(a) => (3, a.to_bits() as u64),
            Cell::Pollen(a) => (4, a.to_bits() as u64),
            Cell::BeeBread(a) => (5, a.to_bits() as u64),
            Cell::Syrup(a) => (6, a.to_bits() as u64),
            Cell::Egg { age } => (7, age as u64),
            Cell::Larva { age } => (8, age as u64),
            Cell::Capped { age } => (9, age as u64),
        };
        tag << 32 ^ payload
    }

    /// What the interior view shows for cell `(x, y)` of frame `fi` at `tick`:
    /// the held look of a pending [`WorkSpot`] there, else the cell itself.
    ///
    /// The hold expires at the spot's `reveal_at`, which is checked here rather
    /// than relying on [`Hive::interior_step`] having pruned the list. That
    /// pruning only runs while the comb is the open view, so a view that draws
    /// comb without being "inside" the hive — the frame bench, which runs as
    /// an apiary view — would otherwise go on showing a cell's old contents
    /// for as long as it was left open.
    ///
    /// This searches the whole work-spot list, which is the right shape for the
    /// one cell under the pointer. A renderer drawing the frame wants
    /// [`Hive::shown_frame`] instead.
    pub fn shown_cell(&self, fi: usize, x: usize, y: usize, tick: u64) -> Cell {
        #[cfg(test)]
        scans::charge_work_spot_read();
        let idx = y * FRAME_COLS + x;
        self.work_spots
            .iter()
            .find(|w| w.frame == fi && w.idx == idx && tick < w.reveal_at)
            .map_or_else(|| self.frames[fi].get(x, y), |w| w.display)
    }

    /// Frame `fi` as the interior view shows it at `tick`, with the pending
    /// [`WorkSpot`] holds resolved once for the whole frame.
    ///
    /// Both front-ends draw every cell of the open frame, and asking
    /// [`Hive::shown_cell`] for each of them walks the work-spot list again
    /// each time — a frame's worth of cells times every spot in the hive,
    /// every drawn frame, for a handful of held cells. Reading the list once
    /// into the frame's own shape costs a pass over the spots and nothing per
    /// cell. The same first-spot-wins rule applies, so a cell held by two
    /// spots shows what `shown_cell` would have shown.
    pub fn shown_frame(&self, fi: usize, tick: u64) -> ShownFrame<'_> {
        #[cfg(test)]
        scans::charge_work_spot_read();
        let frame = &self.frames[fi];
        let mut held: Vec<Option<Cell>> = Vec::new();
        for w in self
            .work_spots
            .iter()
            .filter(|w| w.frame == fi && tick < w.reveal_at && w.idx < frame.cells.len())
        {
            // Nothing held on this frame is the common case, so the overlay is
            // only allocated once there is something to put in it.
            if held.is_empty() {
                held = vec![None; frame.cells.len()];
            }
            if held[w.idx].is_none() {
                held[w.idx] = Some(w.display);
            }
        }
        ShownFrame { frame, held }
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
                | (Cell::Pollen(_), Cell::BeeBread(_))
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
                    sx += x as f32;
                    sy += y as f32;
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
            (0..self.frames.len())
                .map(|fi| self.brood_centroid(fi))
                .collect()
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

    /// Gather followers round the waggle dancers on this frame.
    ///
    /// A dance is a message, and a message wants a reader. Dancers performing
    /// to an empty floor looked less like bees communicating than like bees
    /// having a funny turn. Followers crowd in behind and beside the dancer
    /// with their antennae on her, which is how the bearing and the distance
    /// actually get across — so they stand close, face her, and hold still.
    ///
    /// Like the queen's court these are ordinary residents, not a separate
    /// cast: a bee joins the audience by walking over to it and leaves by
    /// wandering off when her attention is done.
    fn watch_dances(&mut self, sel: usize, tick: u64, rng: &mut impl Rng) {
        // A dancer's figure-eight is drawn as an offset about the cell she is
        // dancing over, so from the simulation's point of view she holds still
        // and her audience can take a fixed station on her.
        let floors: Vec<(f32, f32)> = self
            .hall_bees
            .iter()
            .filter(|b| b.frame == sel && matches!(b.job, HallJob::Dancing { .. }))
            .map(|b| b.to)
            .collect();

        // A follower with no dance left in front of her goes back to work.
        for b in &mut self.hall_bees {
            if b.chore != Chore::Watch {
                continue;
            }
            let watching = b.frame == sel
                && floors
                    .iter()
                    .any(|f| (b.to.0 - f.0).hypot(b.to.1 - f.1) < WATCH_LEASH);
            if !watching {
                b.chore = Chore::Mill;
            }
        }
        if floors.is_empty() {
            return;
        }

        let rows = self.frames[sel].rows;
        for f in &floors {
            let near_floor = |b: &HallBee| (b.to.0 - f.0).hypot(b.to.1 - f.1) < WATCH_LEASH;
            let have = self
                .hall_bees
                .iter()
                .filter(|b| b.chore == Chore::Watch && b.frame == sel && near_floor(b))
                .count();
            if have >= WATCH_EACH {
                continue;
            }
            // The audience comes out of the crowd already standing about the
            // floor. The queen's own attendants are left where they are.
            let mut near: Vec<(f32, usize)> = self
                .hall_bees
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    b.frame == sel
                        && matches!(b.job, HallJob::Resident)
                        && !matches!(b.chore, Chore::Watch | Chore::Attend)
                })
                .map(|(i, b)| ((b.to.0 - f.0).hypot(b.to.1 - f.1), i))
                .filter(|(d, _)| *d < WATCH_CALL)
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, i) in near.into_iter().take(WATCH_EACH - have) {
                let b = &mut self.hall_bees[i];
                b.chore = Chore::Watch;
                let angle = rng.random_range(0.0..std::f32::consts::TAU);
                let reach = rng.random_range(WATCH_NEAR..WATCH_FAR);
                let to = (
                    (f.0 + angle.cos() * reach).clamp(0.5, FRAME_COLS as f32 - 1.5),
                    (f.1 + angle.sin() * reach).clamp(0.5, (rows as f32 - 1.5).max(0.5)),
                );
                let (lo, hi) = Chore::Watch.dwell();
                b.walk_to(to, tick, rng.random_range(lo..=hi));
                // Antennae on the dancer: she faces the bee she is reading.
                b.heading = (f.1 - b.to.1).atan2(f.0 - b.to.0);
            }
        }
    }

    /// How many bees should be attending the queen. A strong colony keeps a
    /// fuller court than a weak one.
    fn court_size(&self) -> usize {
        let strength = (self.population() as f32 / 2500.0).clamp(0.0, 1.0);
        let want = COURT_MIN as f32 + (COURT_MAX - COURT_MIN) as f32 * strength;
        (want.round() as usize).clamp(COURT_MIN, COURT_MAX)
    }

    /// Make up the queen's court from the residents nearest her.
    ///
    /// The court is not a separate population: every bee in it is an ordinary
    /// hall bee who happens to be holding `Chore::Attend` this minute. That is
    /// the whole point — a bee joins the court by walking the last step over to
    /// the queen and leaves it by wandering off, so no bee ever has to fade in
    /// or out of the view to keep the ring around her full.
    /// `opening` marks the tick the view was entered on, where the court is
    /// placed around her already formed instead of walking in: the crowd it is
    /// drawn from was itself stocked settled, and a queen who has been laying
    /// for weeks is not attended by bees who have only just reached her.
    fn hold_court(&mut self, tick: u64, rng: &mut impl Rng, opening: bool) {
        let Some((qf, q)) = self.queen_anim.at(tick as f64) else {
            return;
        };
        let rows = self.frames[qf].rows;
        // Her court moves with her. An attendant who has been left behind —
        // either because the queen walked on or because she followed her onto
        // another frame — breaks off at once rather than finishing a step to
        // where the queen used to be.
        for b in &mut self.hall_bees {
            if b.chore != Chore::Attend || !matches!(b.job, HallJob::Resident) {
                continue;
            }
            if b.frame != qf {
                leave_court(b);
                continue;
            }
            // It is the *spot she is making for* that goes stale, not where
            // she happens to be: a bee still walking in to join the court has
            // a good target already and must be left to reach it, while a bee
            // standing on a spot the queen has walked away from has not.
            if (b.to.0 - q.0).hypot(b.to.1 - q.1) > COURT_LEASH {
                // She sets off from where she actually is, not from the spot
                // she was walking to, or she would snap forward onto it.
                b.to = b.pos(tick as f64);
                take_station(b, q, rows, tick, rng, false);
            }
        }

        let want = self.court_size();
        let serving = |b: &HallBee| {
            b.chore == Chore::Attend && b.frame == qf && matches!(b.job, HallJob::Resident)
        };
        let have = self.hall_bees.iter().filter(|b| serving(b)).count();
        if have >= want {
            return;
        }
        // Only bees already close by are called up; the court forms out of
        // whoever the queen happens to be walking through.
        let mut near: Vec<(f32, usize)> = self
            .hall_bees
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                b.frame == qf && b.chore != Chore::Attend && matches!(b.job, HallJob::Resident)
            })
            .map(|(i, b)| {
                let (dx, dy) = (b.to.0 - q.0, b.to.1 - q.1);
                (dx * dx + dy * dy, i)
            })
            .filter(|(d, _)| *d < COURT_CALL * COURT_CALL)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, i) in near.into_iter().take(want - have) {
            let b = &mut self.hall_bees[i];
            join_court(b);
            take_station(b, q, rows, tick, rng, opening);
        }
    }

    /// Send a resting bee off on a new leg and give her something to do at the
    /// end of it.
    ///
    /// A house bee is not a particle: she holds a heading and turns off it
    /// rather than picking a fresh random point each time (which is what used
    /// to make the crowd shimmer back and forth), she walks at her own pace,
    /// and — the important part — once she arrives she *stays there* for a
    /// spell doing whatever the cell under her calls for. Most of the crowd is
    /// standing still at any moment, which is what a real comb looks like.
    fn wander_resident(
        &self,
        b: &mut HallBee,
        nests: &[Option<(f32, f32)>],
        crowd: &mut Crowd,
        tick: u64,
        rng: &mut impl Rng,
    ) {
        let pull = self.cluster_pull();
        // A bee settled into a real job stays on her frame; only the millers
        // and the restless wander off to a neighbouring face.
        let settled = !matches!(b.chore, Chore::Mill);
        // Crossing to the next comb means vanishing from the view, so it wants
        // to be rare and it wants a reason. Real bees cross around the ends of
        // the frame, not through the middle of it, so only a bee who has
        // actually walked out to the edge is in a position to go — and even
        // then she usually doesn't. Without both of those the crowd churned
        // between faces and bees popped in and out of existence constantly.
        let at_edge = b.to.0 < 3.0 || b.to.0 > FRAME_COLS as f32 - 4.0;
        let n = self.frames.len() as i32;
        let has_brood = |f: i32| nests.get(f as usize).is_some_and(|c| c.is_some());
        let step: i32 = if rng.random::<bool>() { 1 } else { -1 };
        if !settled && at_edge && rng.random::<f32>() < 0.05 * (1.0 - pull) {
            b.frame = (b.frame as i32 + step).clamp(0, n - 1) as usize;
        } else if pull > 0.3 && !has_brood(b.frame as i32) {
            // Cold: she wants to be on the nest, and that is worth the trip
            // even from the middle of a frame.
            if rng.random::<f32>() < 0.25 {
                let target = self.nearest_brood_frame(b.frame, nests);
                let step = (target as i32 - b.frame as i32).signum();
                b.frame = (b.frame as i32 + step).max(0) as usize;
            }
        } else if pull > 0.3
            && at_edge
            && rng.random::<f32>() < 0.05
            && has_brood(b.frame as i32 + step)
        {
            b.frame = (b.frame as i32 + step) as usize;
        }
        let rows = self.frames[b.frame].rows as f32;
        let hi_x = FRAME_COLS as f32 - 1.5;
        let hi_y = (rows - 1.5).max(0.5);
        let cx = b.to.0.clamp(0.5, hi_x);
        let cy = b.to.1.clamp(0.5, hi_y);

        // She carries on roughly the way she was headed, turning off it a
        // little each leg, so her track curves instead of folding back on
        // itself. Occasionally she thinks better of it and turns right round.
        let (lo, hi) = b.chore.step();
        // She holds a line while she is walking and does her turning at the
        // ends, which is what an insect does. Swinging a wide turn into every
        // leg strung them together into one long meander, and a crowd of bees
        // each tracing her own slow wave is the look this is trying to be rid
        // of. The occasional about-face stays: she does change her mind.
        let turn = if rng.random::<f32>() < 0.12 {
            rng.random_range(2.0..4.3)
        } else {
            rng.random_range(-0.3..0.3)
        };
        let mut heading = b.heading + turn;
        // Of the spots she considers, she takes the emptiest. A hive can be
        // packed tighter than there are cells to stand in, so this is a
        // preference rather than a rule — when every candidate is crowded she
        // still goes somewhere, just to the least bad of them.
        let mut target = (cx, cy);
        let mut best = u32::MAX;
        for _ in 0..6 {
            let len = rng.random_range(lo..hi);
            let mut tx = cx + heading.cos() * len;
            let mut ty = cy + heading.sin() * len;
            // Bias the step toward the brood core so the crowd draws in around it.
            if pull > 0.3
                && let Some((nx, ny)) = nests.get(b.frame).copied().flatten()
            {
                tx += (nx - tx) * 0.5 * pull;
                ty += (ny - ty) * 0.5 * pull;
            }
            if (0.5..=hi_x).contains(&tx) && (0.5..=hi_y).contains(&ty) {
                let press = crowd.press(b.frame, (tx, ty));
                if press < best {
                    best = press;
                    target = (tx, ty);
                }
                if press == 0 {
                    break;
                }
                // Somebody is already there; try a different way out.
                heading += rng.random_range(-2.2..2.2);
                continue;
            }
            // Walked into a frame bar: turn away rather than sliding along it.
            heading += std::f32::consts::PI * rng.random_range(0.5..1.5);
            if best == u32::MAX {
                target = (tx.clamp(0.5, hi_x), ty.clamp(0.5, hi_y));
            }
        }
        // Bees give the queen room: without this the crowd walks straight
        // through her and her court, which makes both look painted on.
        let target = self.clear_of_queen(b.frame, target, tick);
        crowd.claim(b.frame, target);

        // What she finds under her feet decides what she does there, and that
        // in turn decides how long she stays. `walk_to` takes her heading from
        // the leg she actually ends up walking, which is not necessarily the
        // one the search finished on.
        b.chore = self.chore_at(b.frame, target, rng);
        let (d0, d1) = b.chore.dwell();
        b.walk_to(target, tick, rng.random_range(d0..=d1));
    }

    /// Nudge a resident's destination out of the queen's personal space, so the
    /// crowd parts around her and her retinue instead of overrunning them.
    fn clear_of_queen(&self, frame: usize, to: (f32, f32), tick: u64) -> (f32, f32) {
        let Some((qf, (qx, qy))) = self.queen_anim.at(tick as f64) else {
            return to;
        };
        if qf != frame {
            return to;
        }
        let (dx, dy) = (to.0 - qx, to.1 - qy);
        let d = dx.hypot(dy);
        if d >= QUEEN_SPACE {
            return to;
        }
        // Straight on top of her: push her way out along a fixed diagonal
        // rather than dividing by zero.
        let (ux, uy) = if d > 1e-3 {
            (dx / d, dy / d)
        } else {
            (0.707, 0.707)
        };
        let rows = self.frames[frame].rows as f32;
        (
            (qx + ux * QUEEN_SPACE).clamp(0.5, FRAME_COLS as f32 - 1.5),
            (qy + uy * QUEEN_SPACE).clamp(0.5, (rows - 1.5).max(0.5)),
        )
    }

    /// The job a house bee takes up on arriving at `to`, from what is in the
    /// cell she stops on and where on the frame it is. This is what turns an
    /// undifferentiated swarm of dots into nurses over the brood, fanners at
    /// the door, cell-polishers and a festoon on the working edge of the comb.
    fn chore_at(&self, frame: usize, to: (f32, f32), rng: &mut impl Rng) -> Chore {
        let rows = self.frames[frame].rows;
        let x = (to.0.round() as usize).min(FRAME_COLS - 1);
        let y = (to.1.round() as usize).min(rows.saturating_sub(1));
        let cell = self.frames[frame].get(x, y);
        let roll = rng.random::<f32>();
        if cell.is_brood() {
            // Brood has to be fed every few minutes, so most of the bees
            // standing on it are nursing it.
            return if roll < 0.82 {
                Chore::Nurse
            } else {
                Chore::Mill
            };
        }
        // The bottom of the bottom box is the doorway: that is where the
        // ventilating crowd stands, facing in, driving air over the nest.
        if frame_box(frame) == 0 && y + 2 >= rows && roll < 0.35 {
            return Chore::Fan;
        }
        if cell.is_bare() {
            // Bare foundation is only worth standing on at the edge of the
            // comb that is actually being drawn — that is where wax is made.
            let working_edge = (-1i32..=1)
                .flat_map(|dy| (-1i32..=1).map(move |dx| (dx, dy)))
                .any(|(dx, dy)| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    (0..FRAME_COLS as i32).contains(&nx)
                        && (0..rows as i32).contains(&ny)
                        && !self.frames[frame].get(nx as usize, ny as usize).is_bare()
                });
            return if working_edge && roll < 0.6 {
                Chore::Festoon
            } else {
                Chore::Mill
            };
        }
        if cell.is_comb() && roll < 0.45 {
            return Chore::Clean;
        }
        Chore::Mill
    }

    /// Grow or trim the resting-resident population toward the number of bees
    /// currently at home. Spawns are capped per tick so a full brood box eases
    /// in over a fraction of a second rather than popping into existence.
    ///
    /// The cap is lifted when the hall is *empty*, which only happens on the
    /// first tick after [`Self::reset_interior_anim`] — that is, the moment the
    /// player opens the hive. Easing in is right for a colony that is growing;
    /// it is wrong for a view that has just been opened, where the bees are
    /// already in there and the player was simply made to watch them trickle
    /// into existence for several seconds.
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
            // The very first fill stocks the whole hall in this one tick,
            // because that is the player lifting the lid on a colony that has
            // been going for weeks: the crowd should already be on the comb
            // when the view opens, not assemble while she watches. Capping it
            // meant only the first batch settled in place and every later one
            // took the walk-on-from-the-edge path below, so opening a hive
            // showed a sparse comb that then filled from all four sides.
            // Bounded by `want`, which is already clamped to `MAX_POP`.
            //
            // After that the hall is topped up a few bees at a time.
            let cap = if have == 0 {
                want
            } else {
                RESIDENT_CHURN_PER_TICK
            };
            let spots = ResidentSpots::new(self);
            let mut crowd = Crowd::new(&self.hall_bees);
            for _ in 0..(want - have).min(cap) {
                // Try a few spots and take the emptiest, so the crowd that
                // greets you on opening the hive stands shoulder to shoulder
                // rather than several deep in the same cells.
                let mut pick = None;
                let mut best = u32::MAX;
                for _ in 0..4 {
                    let Some((frame, (sx, sy))) = self.random_resident_spot(&spots, rng) else {
                        continue;
                    };
                    let at = (sx as f32, sy as f32);
                    let press = crowd.press(frame, at);
                    if press < best {
                        best = press;
                        pick = Some((frame, at));
                    }
                    if press == 0 {
                        break;
                    }
                }
                if let Some((frame, at)) = pick {
                    // She arrives already settled on her spot, mid-chore, with
                    // a part-run dwell behind her and a heading of her own.
                    //
                    // Opening the hive wipes the hall and refills it in a
                    // single tick, so a bee who started by *walking* somewhere
                    // started walking at the same instant as every other bee in
                    // the colony: the whole crowd slid off together to its
                    // first destination, every time the view was entered. A
                    // hive has been going for weeks before you lift the lid, so
                    // the crowd it shows should already be under way.
                    let chore = self.chore_at(frame, at, rng);
                    let (d0, d1) = chore.dwell();
                    let mut b = HallBee::new(frame, at, at, tick, HallJob::Resident).doing(chore);
                    b.pace = rng.random_range(INTERIOR_PACE.0..INTERIOR_PACE.1);
                    b.heading = rng.random_range(0.0..std::f32::consts::TAU);
                    b.arrive = tick;
                    b.until = tick + rng.random_range(0..=d1.max(d0));
                    // ...except on the frame the player is actually watching,
                    // where a bee settling straight onto her spot is a bee
                    // appearing out of thin air in the middle of the comb. She
                    // starts just off the nearest edge instead and walks on,
                    // coming up out of the renderer's edge fade the way a bee
                    // rounding the bar from the frame's other face does.
                    if have > 0 && frame == self.selected_frame {
                        let on = edge_entry(self.frames[frame].rows, at);
                        b.from = on;
                        b.to = at;
                        b.heading = heading_of(on, at, 0.0);
                        b.depart = tick;
                        b.arrive = tick + leg_ticks(on, at, b.pace);
                        b.until = b.arrive + rng.random_range(d0..=d1.max(d0));
                    }
                    crowd.claim(frame, at);
                    self.hall_bees.push(b);
                }
            }
        } else if have > want {
            // A bee who is no longer in the hall is a bee who has gone out of
            // the door, so she is sent out of it rather than deleted where she
            // stands. She becomes a `Leaving` bee, walks off the bottom edge of
            // her frame and is dropped when she gets there — the same exit
            // every emptied forager already takes, and one the view already
            // fades her out along.
            let mut excess = (have - want).min(RESIDENT_CHURN_PER_TICK);
            let frames = &self.frames;
            for b in self.hall_bees.iter_mut() {
                if excess == 0 {
                    break;
                }
                if b.job != HallJob::Resident {
                    continue;
                }
                // A bee with a post does not down tools and leave: taking the
                // hall's surplus in plain order marched the queen's court out
                // of the door attendant by attendant, and left her walking the
                // comb alone. Her court and a dance's audience are both small
                // and both turn over on their own, so they are simply passed
                // over and picked up once their turn is done.
                if matches!(b.chore, Chore::Attend | Chore::Watch) {
                    continue;
                }
                let rows = frames[b.frame].rows as f32;
                b.to = b.pos(tick as f64);
                b.walk_to((b.to.0, rows + ENTRANCE_DEPTH), tick, 0);
                b.job = HallJob::Leaving;
                excess -= 1;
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
            && let Some((bx, by)) = spots.centroids.get(frame).copied().flatten()
        {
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

/// Which comb cells the resting crowd has already claimed.
///
/// House bees stand shoulder to shoulder, but they do not stand *on* each
/// other, and a view where they do reads as a smear rather than a crowd.
/// Every bee's destination is counted here, so when one picks her next spot
/// she can prefer a patch of comb nobody else is heading for. Keyed by cell,
/// which is as fine as the spacing needs to be and keeps the whole thing a few
/// thousand hash entries rather than a grid per frame.
#[derive(Default)]
struct Crowd {
    at: std::collections::HashMap<(usize, u32), u16>,
}

impl Crowd {
    fn new(bees: &[HallBee]) -> Self {
        let mut c = Self::default();
        for b in bees {
            if matches!(b.job, HallJob::Resident | HallJob::Working { .. }) {
                c.claim(b.frame, b.to);
            }
        }
        c
    }

    fn key(frame: usize, p: (f32, f32)) -> (usize, u32) {
        let x = (p.0.max(0.0) as u32).min(FRAME_COLS as u32 - 1);
        let y = p.1.max(0.0) as u32;
        (frame, y * FRAME_COLS as u32 + x)
    }

    fn claim(&mut self, frame: usize, p: (f32, f32)) {
        *self.at.entry(Self::key(frame, p)).or_default() += 1;
    }

    fn release(&mut self, frame: usize, p: (f32, f32)) {
        if let Some(n) = self.at.get_mut(&Self::key(frame, p)) {
            *n = n.saturating_sub(1);
        }
    }

    /// How crowded `p` is: whoever is standing on the very cell counts most,
    /// but a neighbour right alongside still costs something, so the crowd
    /// spreads out rather than settling into a dense checkerboard.
    fn press(&self, frame: usize, p: (f32, f32)) -> u32 {
        let on = |dx: f32, dy: f32| {
            self.at
                .get(&Self::key(frame, (p.0 + dx, p.1 + dy)))
                .copied()
                .unwrap_or(0) as u32
        };
        on(0.0, 0.0) * 4 + on(1.0, 0.0) + on(-1.0, 0.0) + on(0.0, 1.0) + on(0.0, -1.0)
    }
}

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
        Self {
            pull,
            weights,
            total,
            centroids,
        }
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

/// The stretch of the frame the dance floor occupies, as a fraction of its
/// width and height. Real dancing happens on the lower-central comb, near the
/// entrance where returning foragers land and the unemployed hang about.
const DANCE_FLOOR_X: (f32, f32) = (0.25, 0.75);
const DANCE_FLOOR_Y: (f32, f32) = (0.58, 0.85);
/// How much room two dancers leave each other, in comb columns. A dancer needs
/// space for her run and her followers need space to stand round her; without
/// this they all resolved to the same cell and danced inside one another.
const DANCE_SPACING: f32 = 5.0;
/// How close a follower stands to the dancer she is reading, how far out the
/// ring of them reaches, and how far off a bee can be and still be drawn in.
const WATCH_NEAR: f32 = 0.9;
const WATCH_FAR: f32 = 2.0;
const WATCH_CALL: f32 = 7.0;
/// How far a follower may be from any dance before she stops being a follower.
const WATCH_LEASH: f32 = 2.6;
/// How many bees attend one dance.
const WATCH_EACH: usize = 5;

/// How close an attendant stands to the queen, and how far out the ring
/// reaches, in comb columns.
const COURT_NEAR: f32 = 0.75;
pub(super) const COURT_FAR: f32 = 1.7;
/// How far away a resident can be and still be called up into the court. Bees
/// are only ever recruited from the crowd the queen is already walking through.
const COURT_CALL: f32 = 4.0;
/// How far an attendant may drift from the queen before she breaks off what
/// she is doing and takes a new place. The queen walks while her court stands,
/// so without this the court strings out behind her instead of moving with her.
const COURT_LEASH: f32 = 2.0;
/// The chance, each time an attendant shifts her footing, that she has had
/// enough and goes back to ordinary work.
const COURT_TURNOVER: f32 = 0.06;
/// How much faster an attendant walks than an idle house bee. The queen covers
/// better than twice the ground a worker does, so a court that walked at the
/// crowd's pace could not stay with her at all — it strung out behind her and
/// spent its whole life in transit. Bees in a real retinue do scurry to keep up
/// with her, so this is also what it looks like.
const COURT_PACE: f32 = 2.6;
/// The court a weak colony keeps, and the one a strong colony keeps.
const COURT_MIN: usize = 4;
const COURT_MAX: usize = 11;

/// A drone's walking pace in cell-widths per tick: a lumbering amble, slower
/// than a worker's scurry or the queen's stroll but plainly walking. Each step
/// is walked at this pace at the end of its rhythm; the rest it loafs.
const DRONE_SPEED: f32 = 0.26;
/// Loaf-and-amble rhythm of a drone, in ticks (each drone picks its own length
/// within this range so they never move in step). This used to be several times
/// longer, which — with the walk itself taking only a handful of ticks — left a
/// drone frozen on one cell for half a minute of real time at normal speed. A
/// drone *is* idle, but idle is not the same as still.
const DRONE_PERIOD: (f32, f32) = (26.0, 58.0);
/// Least and most of each period a drone spends actually walking, so a short
/// hop still reads as a walk and a long one never eats the whole loaf. He is
/// still idle for most of it — he is a drone — but idle now means shifting
/// about on his cell rather than being frozen to it.
const DRONE_WALK_FRAC: (f32, f32) = (0.25, 0.6);
/// Steps a drone takes drifting from one favourite haunt on the comb to the
/// next, so it shuffles a few cells at a time rather than crossing the frame.
const DRONE_ROAM_STEPS: u64 = 6;
/// How far (in cells) a loafing drone shifts about as he settles and resettles
/// on his cell. Nothing alive holds perfectly still.
const DRONE_FIDGET: f32 = 0.22;

/// One full turn, in `f64`. Animation phases are wrapped into a single turn at
/// this width before being narrowed to `f32`, because the clock they are
/// derived from counts ticks from the start of the game.
const TAU64: f64 = std::f64::consts::TAU;

impl Hive {
    /// Pick a patch worth dancing, weighted by how hard it is being advertised,
    /// so the richest find draws the most dancers without crowding out the
    /// rest. `None` if nothing currently stands above the dancing threshold.
    fn advertised_patch(&self, rng: &mut impl Rng) -> Option<(i32, i32)> {
        let total: f32 = self
            .flower_ads
            .iter()
            .filter(|(_, ad)| **ad > WAGGLE_DANCE_MIN)
            .map(|(_, ad)| *ad)
            .sum();
        if total <= 0.0 {
            return None;
        }
        let mut pick = rng.random::<f32>() * total;
        for (tile, ad) in self
            .flower_ads
            .iter()
            .filter(|(_, a)| **a > WAGGLE_DANCE_MIN)
        {
            pick -= *ad;
            if pick <= 0.0 {
                return Some(*tile);
            }
        }
        None
    }

    /// The dance a bee is performing, or `None` if she is not dancing. The sun
    /// moves, so this is worked out fresh from the clock each time rather than
    /// frozen when the dance began: a dancer who keeps at it for half an hour
    /// swings her run round to match, exactly as a real one does.
    pub fn dance(&self, bee: &HallBee, clock: &Clock) -> Option<Dance> {
        match bee.job {
            HallJob::Dancing { tile, .. } => Some(Dance::new(self.pos, tile, clock.sun_azimuth())),
            _ => None,
        }
    }

    /// Where loafing drone `i` sits on frame `fi` at fractional time `time`
    /// (whole tick plus renderer sub-tick), or `None` if the frame has no drawn
    /// comb for it to sit on. Drones are pure cosmetics, so this is derived
    /// statelessly from a per-drone seed: each one loafs on a drawn cell for a
    /// spell, then lumbers a few cells to the next, drifting slowly between
    /// haunts. Shared by the GUI and terminal views so both agree.
    pub fn drone_pos(&self, fi: usize, i: usize, time: f64) -> Option<(f32, f32)> {
        self.drone_at(fi, i, time, &mut SpotMemo::default())
    }

    /// Where loafing drone `i` is on frame `fi` at `time` and where he will be
    /// `ahead` ticks later — which is what it takes to draw him, since his
    /// heading and his gait are both read off the ground he is covering.
    ///
    /// Asking [`Hive::drone_pos`] three times (once for the position, twice for
    /// the step ahead) worked the same two loafing spots out three times over,
    /// and each spot is a search of the frame for the drawn cell nearest a
    /// point. Both times are answered here instead, from the two or three spots
    /// they share between them. Either both positions exist or neither does:
    /// they fail only on a frame with no drawn comb at all.
    pub fn drone_motion(&self, fi: usize, i: usize, time: f64, ahead: f64) -> Option<DroneMotion> {
        let mut spots = SpotMemo::default();
        let at = self.drone_at(fi, i, time, &mut spots)?;
        let next = self.drone_at(fi, i, time + ahead, &mut spots)?;
        Some(DroneMotion { at, next, ahead })
    }

    /// The body of [`Hive::drone_pos`], against a memo of the loafing spots so
    /// two times a fraction of a tick apart pay for them once.
    fn drone_at(&self, fi: usize, i: usize, time: f64, spots: &mut SpotMemo) -> Option<(f32, f32)> {
        let seed = mix(((fi as u64) << 32) ^ (i as u64) ^ 0xD20E_0000);
        let period =
            (DRONE_PERIOD.0 + unit(mix(seed ^ 1)) * (DRONE_PERIOD.1 - DRONE_PERIOD.0)) as f64;
        let t = time.max(0.0) / period + unit(mix(seed ^ 2)) as f64 * DRONE_ROAM_STEPS as f64;
        let k = t.floor() as u64;
        let a = spots.get(self, fi, seed, k)?;
        let b = spots.get(self, fi, seed, k + 1)?;
        let d = (b.0 - a.0).hypot((b.1 - a.1) * 2.0) as f64;
        // Smoothstep peaks at 1.5x its average, so pace the walk on that — but
        // never let it shrink to a twitch at the end of a long wait.
        let walk = (1.5 * d / DRONE_SPEED as f64).clamp(
            period * DRONE_WALK_FRAC.0 as f64,
            period * DRONE_WALK_FRAC.1 as f64,
        );
        let w = (((t.fract() * period - (period - walk)) / walk).clamp(0.0, 1.0)) as f32;
        let e = w * w * (3.0 - 2.0 * w);
        // Even parked he shifts his weight about, so he reads as an animal
        // sitting there rather than as a dot stuck to the wax. Two slow
        // incommensurable waves, so the fidget never visibly repeats.
        //
        // Both are folded back into a single turn *before* they are narrowed to
        // `f32`: these are phases of a wave, so only where they sit in the
        // current cycle matters, and an unwrapped tick count at the scale a
        // long-running game reaches has lost the sub-tick detail the fidget is
        // made of by the time it fits in an `f32`.
        let ph = unit(mix(seed ^ 3)) as f64 * std::f64::consts::TAU;
        let wave = |rate: f64, phase: f64| (time * rate + phase).rem_euclid(TAU64) as f32;
        let idle = 1.0 - e * (1.0 - e) * 4.0;
        let f = DRONE_FIDGET * idle;
        Some((
            a.0 + (b.0 - a.0) * e + wave(0.031, ph).sin() * f,
            a.1 + (b.1 - a.1) * e + wave(0.017, ph * 1.7).cos() * f * 0.5,
        ))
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

/// Where a loafing drone is and where he is heading, from
/// [`Hive::drone_motion`]: his place on the comb now and the one he will have
/// `ahead` ticks from now.
#[derive(Clone, Copy, Debug)]
pub struct DroneMotion {
    /// Frame-space (column, row) now.
    pub at: (f32, f32),
    /// Frame-space (column, row) `ahead` ticks later, which is what gives both
    /// his heading and his pace.
    pub next: (f32, f32),
    ahead: f64,
}

impl DroneMotion {
    /// How fast he is lumbering, in cells per tick. A drone spends most of his
    /// day sitting still, so this is usually zero.
    pub fn speed(&self) -> f32 {
        (self.next.0 - self.at.0).hypot(self.next.1 - self.at.1) / self.ahead as f32
    }
}

/// The two or three loafing spots one drone's motion needs, each worked out
/// once. A spot costs a search of the frame (see `Hive::nearest_drawn`), and
/// two times a fraction of a tick apart nearly always want the same ones.
#[derive(Default)]
struct SpotMemo {
    keys: [u64; 4],
    spots: [(f32, f32); 4],
    len: usize,
}

impl SpotMemo {
    fn get(&mut self, hive: &Hive, fi: usize, seed: u64, k: u64) -> Option<(f32, f32)> {
        if let Some(n) = (0..self.len).find(|&n| self.keys[n] == k) {
            return Some(self.spots[n]);
        }
        let spot = hive.drone_spot(fi, seed, k)?;
        if self.len < self.keys.len() {
            self.keys[self.len] = k;
            self.spots[self.len] = spot;
            self.len += 1;
        }
        Some(spot)
    }
}

/// One frame of comb as the interior view should draw it, built by/// [`Hive::shown_frame`]: the frame itself, plus the looks any pending
/// [`WorkSpot`] is still holding over it.
///
/// It borrows the hive, so it lives for one draw and cannot go stale.
pub struct ShownFrame<'a> {
    frame: &'a Frame,
    /// Held look per cell index, or empty when this frame holds nothing back.
    held: Vec<Option<Cell>>,
}

impl ShownFrame<'_> {
    /// What cell `(x, y)` shows: the held look if one is pending there, else
    /// the cell's own contents. Matches [`Hive::shown_cell`] exactly.
    pub fn get(&self, x: usize, y: usize) -> Cell {
        match self.held.get(y * FRAME_COLS + x) {
            Some(Some(c)) => *c,
            _ => self.frame.get(x, y),
        }
    }
}

/// Send an attendant to a fresh place in the ring about the queen, facing her.
///
/// She shuffles rather than strides: the step is short, the dwell is brief, and
/// she re-reads her position every few ticks because the queen she is keeping
/// station on is herself on the move.
/// Put `b` on a station of her own around the queen at `q`.
///
/// With `settle` she is placed on it already, which is what the tick the view
/// opened on needs: the court is a standing ring around a queen who has been
/// laying for weeks, not a huddle that forms as the player arrives. Otherwise
/// she walks there, which is how the ring keeps up with a queen on the move.
fn take_station(
    b: &mut HallBee,
    q: (f32, f32),
    rows: usize,
    tick: u64,
    rng: &mut impl Rng,
    settle: bool,
) {
    let angle = rng.random_range(0.0..std::f32::consts::TAU);
    let reach = rng.random_range(COURT_NEAR..COURT_FAR);
    let to = (
        (q.0 + angle.cos() * reach).clamp(0.5, FRAME_COLS as f32 - 1.5),
        (q.1 + angle.sin() * reach).clamp(0.5, (rows as f32 - 1.5).max(0.5)),
    );
    let (lo, hi) = Chore::Attend.dwell();
    // Drawn once and reused, so settling costs the generator no extra draw and
    // leaves the random stream where the walking case leaves it.
    let dwell = rng.random_range(lo..=hi);
    b.walk_to(to, tick, dwell);
    if settle {
        // Already on station: no leg to walk, and her dwell starts now.
        b.from = to;
        b.depart = tick;
        b.arrive = tick;
        b.until = tick + dwell;
    }
    // An attendant faces the queen she is tending, not the way she last
    // stepped, which is what makes a court read as a court.
    b.heading = (q.1 - b.to.1).atan2(q.0 - b.to.0);
}

/// Take a bee into the queen's court, and give her the legs to keep up with it.
///
/// Joining and leaving are a pair because the court's pace is applied to her
/// own: she keeps whatever individual walking speed she was born with, scaled
/// while she is on duty and restored to the nearest thing when she is done.
fn join_court(b: &mut HallBee) {
    if b.chore != Chore::Attend {
        b.chore = Chore::Attend;
        b.pace *= COURT_PACE;
    }
}

/// Where a bee joining the comb at `at` starts her walk on: just off whichever
/// edge of the frame is nearest her, by [`RESIDENT_EDGE_ON`] cells.
///
/// Coming on at the nearest edge keeps the walk short — a bee landing in the
/// middle of a deep frame would otherwise trudge half its height before she
/// got anywhere — and spreads arrivals around the perimeter instead of filing
/// them all in at one corner.
fn edge_entry(rows: usize, at: (f32, f32)) -> (f32, f32) {
    let (x, y) = at;
    let (last_x, last_y) = (FRAME_COLS as f32 - 1.0, rows as f32 - 1.0);
    let (left, right) = (x, last_x - x);
    let (top, bottom) = (y, last_y - y);
    let nearest = left.min(right).min(top).min(bottom);
    if nearest == left {
        (-RESIDENT_EDGE_ON, y)
    } else if nearest == right {
        (last_x + RESIDENT_EDGE_ON, y)
    } else if nearest == top {
        (x, -RESIDENT_EDGE_ON)
    } else {
        (x, last_y + RESIDENT_EDGE_ON)
    }
}

/// Release a bee from the queen's court back into the crowd, at her own pace.
fn leave_court(b: &mut HallBee) {
    if b.chore == Chore::Attend {
        b.chore = Chore::Mill;
        b.pace /= COURT_PACE;
    }
}

/// Counters for the work the interior view's searches do, for the geometry
/// diagnostic. Only the test build keeps them; the views themselves work out
/// how much searching a frame needs, so counting it anywhere else counts
/// something else.
#[cfg(test)]
pub(crate) mod scans {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static FRAME_SCANS: AtomicUsize = AtomicUsize::new(0);
    static SCANNED_CELLS: AtomicUsize = AtomicUsize::new(0);
    static WORK_SPOT_READS: AtomicUsize = AtomicUsize::new(0);

    pub(crate) fn reset() {
        FRAME_SCANS.store(0, Ordering::Relaxed);
        SCANNED_CELLS.store(0, Ordering::Relaxed);
        WORK_SPOT_READS.store(0, Ordering::Relaxed);
    }

    /// One search of a frame for the drawn cell nearest a point.
    pub(super) fn charge_frame_scan() {
        FRAME_SCANS.fetch_add(1, Ordering::Relaxed);
    }

    /// Cells that search actually looked at, rows it could skip aside.
    pub(super) fn charge_scanned_cells(n: usize) {
        SCANNED_CELLS.fetch_add(n, Ordering::Relaxed);
    }

    /// One walk of the work-spot list.
    pub(super) fn charge_work_spot_read() {
        WORK_SPOT_READS.fetch_add(1, Ordering::Relaxed);
    }

    /// `(frame searches, cells read by them, work-spot list walks)` since
    /// [`reset`].
    pub(crate) fn counts() -> (usize, usize, usize) {
        (
            FRAME_SCANS.load(Ordering::Relaxed),
            SCANNED_CELLS.load(Ordering::Relaxed),
            WORK_SPOT_READS.load(Ordering::Relaxed),
        )
    }
}
