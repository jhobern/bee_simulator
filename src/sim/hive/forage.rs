use super::*;
use crate::geometry::Vec2;
use crate::sim::time::{Clock, RainKind, Season};
use crate::sim::world::{Terrain, World};
use rand::{Rng, RngExt};

impl Hive {
    /// every tick so the world keeps living whatever view the player is in.
    ///
    /// `flight_mul` (weather-driven) scales flight speed — a headwind slows
    /// bees down; `scout_mul` scales how far scouts range — fog closes in.
    #[allow(clippy::too_many_arguments)]
    pub fn forage_step(
        &mut self,
        clock: &Clock,
        world: &mut World,
        forage_factor: f32,
        flight_mul: f32,
        scout_mul: f32,
        rain: RainKind,
        rng: &mut impl Rng,
    ) {
        let tick = clock.tick;
        self.now = tick;
        let cfg = *self.settings.get(clock.season());
        let season = clock.season();
        let flight_speed = FLIGHT_SPEED * flight_mul.max(0.1);
        let center: Vec2 = self.pos.into();
        let want_pollen = rng.random::<f32>() < self.effective_pollen_ratio(season);
        // How much daylight is left before dusk; foragers won't set out on a
        // round trip they can't finish before dark.
        let daylight_left = clock.ticks_until_dusk();

        let mut bees = std::mem::take(&mut self.bees);
        let mut discoveries: Vec<(i32, i32)> = Vec::new();
        let mut deposits: Vec<(Resource, u32)> = Vec::new();

        // House-bee unloading capacity: how many returning foragers can be
        // relieved of their load quickly this tick. Beyond that, foragers have
        // to stash their own load and it takes much longer.
        let house_cap = (bees.len() as f32 * cfg.house_frac()).round() as usize;
        let mut unloading_now = bees
            .iter()
            .filter(|b| matches!(b.state, BeeState::Unloading { .. }))
            .count();
        // Water carriers already loitering with water on hand.
        let mut water_have = bees
            .iter()
            .filter(|b| matches!(b.state, BeeState::HoldingWater))
            .count();

        for bee in &mut bees {
            // Heavy rain (or snow/storm): any bee still out in the field — flying
            // to a flower or water, scouting, or gathering — abandons the trip
            // and heads straight home. Bees already homebound, unloading or
            // resting carry on as normal.
            if rain == RainKind::Heavy {
                let outbound = matches!(
                    bee.state,
                    BeeState::Traveling {
                        purpose: Purpose::ToFlower { .. }
                            | Purpose::ToWater { .. }
                            | Purpose::Scout,
                        ..
                    } | BeeState::Gathering { .. }
                );
                if outbound {
                    send_home(bee, center, tick, flight_speed);
                    continue;
                }
            }
            match bee.state {
                BeeState::Traveling {
                    from,
                    to,
                    depart,
                    arrive,
                    purpose,
                } => {
                    let denom = (arrive.saturating_sub(depart)).max(1) as f32;
                    let t = (tick.saturating_sub(depart)) as f32 / denom;
                    // Reveal every tile the bee crosses since last tick, not just
                    // the one under its current position: a near-45\u{b0} leg can
                    // step over both an x- and a y-boundary in a single tick and
                    // would otherwise skip the two corner tiles, leaving holes in
                    // the fog-of-war trail (glaring on the hex map, where such a
                    // diagonal jump spans a two-hex gap).
                    let prev_t = tick.saturating_sub(1).saturating_sub(depart) as f32 / denom;
                    let prev = from.lerp(to, prev_t);
                    bee.pos = from.lerp(to, t);
                    reveal_segment(world, prev, bee.pos, &mut discoveries);
                    if tick >= arrive {
                        bee.pos = to;
                        match purpose {
                            Purpose::ToFlower { tile, kind } => {
                                let ok = world
                                    .get(tile.0, tile.1)
                                    .and_then(|t| t.flowers.as_ref())
                                    .map(|f| match kind {
                                        Resource::Pollen => f.has_pollen(),
                                        _ => f.has_nectar(),
                                    })
                                    .unwrap_or(false);
                                if ok {
                                    bee.state = BeeState::Gathering {
                                        tile,
                                        kind,
                                        ticks_since: 0,
                                    };
                                } else {
                                    send_home(bee, center, tick, flight_speed);
                                }
                            }
                            Purpose::ToWater { tile } => {
                                bee.state = BeeState::Gathering {
                                    tile,
                                    kind: Resource::Water,
                                    ticks_since: 0,
                                };
                            }
                            Purpose::ToHive => {
                                if bee.carry_kind == Resource::Water && bee.carry >= 1.0 {
                                    // Loiter at the hive holding water until the
                                    // colony needs it to cool the nest.
                                    bee.state = BeeState::HoldingWater;
                                    water_have += 1;
                                } else {
                                    if bee.carry >= 1.0 {
                                        deposits.push((bee.carry_kind, bee.carry as u32));
                                    }
                                    bee.carry = 0.0;
                                    let unload = if unloading_now < house_cap {
                                        UNLOAD_FAST
                                    } else {
                                        UNLOAD_SLOW
                                    };
                                    unloading_now += 1;
                                    bee.state = BeeState::Unloading {
                                        until: tick + unload as u64,
                                    };
                                }
                            }
                            Purpose::Scout => {
                                for dy in -3..=3 {
                                    for dx in -3..=3 {
                                        if dx * dx + dy * dy <= 9
                                            && let Some(fk) = world.reveal(
                                                bee.pos.x as i32 + dx,
                                                bee.pos.y as i32 + dy,
                                            ) {
                                                discoveries.push(fk);
                                            }
                                    }
                                }
                                // Having pushed out this far, work the richest
                                // flower it turned up before heading home. A full
                                // load there also dances the distant patch up, so
                                // the colony gets recruited to fresh far forage.
                                // If the frontier was barren, just fly home.
                                let here = (bee.pos.x as i32, bee.pos.y as i32);
                                if let Some((tile, kind)) =
                                    best_flower_near(here, want_pollen, world)
                                {
                                    bee.state = travel(
                                        bee.pos,
                                        tile.into(),
                                        tick,
                                        flight_speed,
                                        Purpose::ToFlower { tile, kind },
                                    );
                                } else {
                                    send_home(bee, center, tick, flight_speed);
                                }
                            }
                        }
                    }
                }
                BeeState::Gathering {
                    tile,
                    kind,
                    ticks_since,
                } => {
                    // Light rain: a foraging bee simply shelters where it is,
                    // sitting out the drizzle on its blossom rather than heading
                    // home, and resumes once it clears. But at dusk it still flies
                    // home rather than roosting on a flower all night. Water
                    // carriers at the river are unbothered and keep working.
                    if rain == RainKind::Light && kind != Resource::Water {
                        if clock.is_day() {
                            continue;
                        }
                        send_home(bee, center, tick, flight_speed);
                        continue;
                    }
                    let mut ts = ticks_since + 1;
                    let mut done = false;
                    let mut hopped = false;
                    if ts >= GATHER_TIME {
                        ts = 0;
                        let took = if kind == Resource::Water {
                            true // a river/lake is an effectively infinite source
                        } else if let Some(f) = world
                            .get_mut(tile.0, tile.1)
                            .and_then(|t| t.flowers.as_mut())
                        {
                            match kind {
                                Resource::Pollen if f.pollen >= 1.0 => {
                                    f.pollen -= 1.0;
                                    true
                                }
                                Resource::Nectar if f.nectar >= 1.0 => {
                                    f.nectar -= 1.0;
                                    true
                                }
                                _ => false,
                            }
                        } else {
                            false
                        };
                        if took {
                            bee.carry += 1.0;
                            bee.carry_kind = kind;
                            if bee.carry >= CARRY_CAPACITY {
                                done = true;
                                // Filled a full load here: this patch is worth
                                // advertising, so returning foragers "dance" it
                                // up and recruit nestmates to it.
                                if kind != Resource::Water {
                                    let ad = self.flower_ads.entry(tile).or_insert(0.0);
                                    *ad = (*ad + WAGGLE_BOOST).min(WAGGLE_MAX);
                                }
                            }
                        } else {
                            done = true;
                            // The blossom ran dry before the crop was full. If
                            // there's a nearby patch still in bloom and enough
                            // daylight to reach it and still get home, hop over
                            // to it rather than heading back half-loaded.
                            if kind != Resource::Water && clock.is_day() {
                                let max_out =
                                    ((daylight_left - GATHER_TIME as f32).max(0.0)) * flight_speed
                                        / 2.0;
                                let next = (max_out >= 2.0)
                                    .then(|| {
                                        self.hop_flower(bee.pos, kind, center, max_out, world, rng)
                                    })
                                    .flatten();
                                if let Some((next, k)) = next {
                                    bee.state = travel(
                                        bee.pos,
                                        next.into(),
                                        tick,
                                        flight_speed,
                                        Purpose::ToFlower { tile: next, kind: k },
                                    );
                                    done = false;
                                    hopped = true;
                                }
                            }
                        }
                    }
                    if hopped {
                        // bee.state already redirected to the next patch
                    } else if done {
                        send_home(bee, center, tick, flight_speed);
                    } else {
                        bee.state = BeeState::Gathering {
                            tile,
                            kind,
                            ticks_since: ts,
                        };
                    }
                }
                BeeState::Unloading { until } | BeeState::InHive { until } => {
                    if tick >= until {
                        bee.state = self.dispatch(
                            bee.pos,
                            tick,
                            season,
                            forage_factor,
                            flight_speed,
                            scout_mul,
                            want_pollen,
                            water_have,
                            daylight_left,
                            world,
                            rng,
                        );
                    }
                }
                BeeState::HoldingWater => {} // waits until cooling needs the water
            }
        }

        self.bees = bees;
        // Water is held by loitering carriers, not stored as a number.
        self.water = self
            .bees
            .iter()
            .filter(|b| matches!(b.state, BeeState::HoldingWater))
            .count() as u32;
        let mut requested = 0u32;
        let mut placed = 0u32;
        for (kind, n) in deposits {
            requested += n;
            placed += self.store(kind, n);
        }
        if placed < requested {
            self.note(MsgLevel::Notice, "Comb full \u{2014} nowhere to store forage");
        }
        for k in discoveries {
            if !self.known_flowers.contains(&k) {
                self.known_flowers.push(k);
            }
        }
        let stale: Vec<(i32, i32)> = self
            .known_flowers
            .iter()
            .copied()
            .filter(|&(x, y)| {
                world
                    .get(x, y)
                    .and_then(|t| t.flowers.as_ref())
                    .map(|f| !f.has_nectar() && !f.has_pollen())
                    .unwrap_or(true)
            })
            .collect();
        if !stale.is_empty() {
            self.known_flowers.retain(|k| !stale.contains(k));
        }
        // Waggle-dance news goes stale: decay every patch's advertising a little
        // each step and forget patches whose recruitment has faded (or that are
        // no longer known/productive).
        if !self.flower_ads.is_empty() {
            self.flower_ads.retain(|k, ad| {
                *ad *= WAGGLE_DECAY;
                *ad > 0.05 && !stale.contains(k)
            });
        }
    }

    /// Decide what an idle bee does next, based on the colony's role mix. A bee
    /// takes on a fresh job each trip (cheap: one dice roll, no per-bee role
    /// bookkeeping). Builder and house bees stay inside; their work is handled
    /// in `economy_step` and by the unload capacity respectively.
    #[allow(clippy::too_many_arguments)]
    fn dispatch(
        &self,
        pos: Vec2,
        tick: u64,
        season: Season,
        forage_factor: f32,
        flight_speed: f32,
        scout_mul: f32,
        want_pollen: bool,
        water_have: usize,
        daylight_left: f32,
        world: &World,
        rng: &mut impl Rng,
    ) -> BeeState {
        let s = self.settings.get(season);
        // Poor light or cold weather: stay in and wait it out.
        if rng.random::<f32>() > forage_factor {
            return BeeState::InHive { until: tick + 40 };
        }
        // Furthest a bee can fly out and still make it home (plus a little time
        // to gather) before dusk. Shrinks through the afternoon and on short
        // winter days, so bees naturally stay closer to home late in the day.
        let max_out_dist = ((daylight_left - GATHER_TIME as f32).max(0.0)) * flight_speed / 2.0;
        // Not enough daylight left for even a short trip: wait inside.
        if max_out_dist < 2.0 {
            return BeeState::InHive { until: tick + 40 };
        }
        let g = s.gatherer_frac;
        let sc = s.scout_frac;
        let w = s.water_frac;
        let scout_range = s.scout_range * scout_mul;
        let r = rng.random::<f32>();
        if r < g {
            // Gatherer: go to a known flower in reach, else scout to find one.
            if !self.known_flowers.is_empty()
                && let Some((tile, kind)) =
                    self.choose_flower(pos, want_pollen, max_out_dist, world, rng)
                {
                    return travel(
                        pos,
                        tile.into(),
                        tick,
                        flight_speed,
                        Purpose::ToFlower { tile, kind },
                    );
                }
            let range = scout_range.min(max_out_dist);
            let target = scout_target(self.pos, range, world, rng);
            travel(pos, target.into(), tick, flight_speed, Purpose::Scout)
        } else if r < g + sc {
            // Dedicated scout: push the fog outward as far as it can fly and
            // still gather a load and get home before dark. Unlike an ordinary
            // trip it budgets a *full* load's gathering time, so a far-ranging
            // scout isn't caught out after dusk, and it aims for the frontier
            // rather than circling at a fixed radius.
            let scout_reach = ((daylight_left - CARRY_CAPACITY * GATHER_TIME as f32).max(0.0))
                * flight_speed
                / 2.0;
            if scout_reach < 2.0 {
                BeeState::InHive { until: tick + 40 }
            } else {
                let target = frontier_target(self.pos, scout_reach, world, rng);
                travel(pos, target.into(), tick, flight_speed, Purpose::Scout)
            }
        } else if r < g + sc + w {
            // Water crew: fetch water only if the hive isn't already holding a
            // full reserve of loitering carriers, and the source is in reach.
            if water_have < WATER_RESERVE_CAP
                && let Some(tile) = self.water_source
                    && pos.dist(tile.into()) <= max_out_dist {
                        return travel(
                            pos,
                            tile.into(),
                            tick,
                            flight_speed,
                            Purpose::ToWater { tile },
                        );
                    }
            BeeState::InHive { until: tick + 30 }
        } else {
            // Builder / house bee: works inside the hive.
            BeeState::InHive { until: tick + 45 }
        }
    }

    pub(crate) fn choose_flower(
        &self,
        from: Vec2,
        want_pollen: bool,
        max_dist: f32,
        world: &World,
        rng: &mut impl Rng,
    ) -> Option<((i32, i32), Resource)> {
        // Pick a reachable patch by a distance-weighted random draw rather than
        // always the closest one: nearer patches are far more likely, but there
        // is enough spread that foragers fan out across many patches instead of
        // all streaming to the single nearest (a "laser-beam blob"). Done as a
        // one-pass weighted reservoir sample so it stays allocation-free even
        // with hundreds of known patches.
        let mut chosen: Option<((i32, i32), Resource)> = None;
        let mut total = 0.0f32;
        for &(x, y) in &self.known_flowers {
            if let Some(f) = world.get(x, y).and_then(|t| t.flowers.as_ref()) {
                let kind = if want_pollen && f.has_pollen() {
                    Some(Resource::Pollen)
                } else if f.has_nectar() {
                    Some(Resource::Nectar)
                } else if f.has_pollen() {
                    Some(Resource::Pollen)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    let d = from.dist(Vec2::from((x, y)));
                    if d > max_dist {
                        continue; // too far to get home before dark
                    }
                    let mut weight = (-d / FORAGE_SPREAD).exp();
                    // Waggle-dance recruitment: a patch other foragers have been
                    // dancing up is more likely to be chosen, so a rich find
                    // draws a growing crowd.
                    if let Some(ad) = self.flower_ads.get(&(x, y)) {
                        weight *= 1.0 + WAGGLE_GAIN * ad;
                    }
                    total += weight;
                    if rng.random::<f32>() * total < weight {
                        chosen = Some(((x, y), kind));
                    }
                }
            }
        }
        chosen
    }

    /// A forager whose blossom just ran dry looks for another patch of the same
    /// forage close by. Only patches within `HOP_RADIUS` of where it stands and
    /// still within `max_out_dist` of home (so it can get back before dark) are
    /// eligible; among those, nearer ones are strongly preferred via the same
    /// distance-weighted reservoir draw as `choose_flower`. Returns `None` if
    /// there's nothing worth hopping to, in which case the bee heads home.
    fn hop_flower(
        &self,
        from: Vec2,
        kind: Resource,
        home: Vec2,
        max_out_dist: f32,
        world: &World,
        rng: &mut impl Rng,
    ) -> Option<((i32, i32), Resource)> {
        let mut chosen: Option<((i32, i32), Resource)> = None;
        let mut total = 0.0f32;
        for &(x, y) in &self.known_flowers {
            let has = world
                .get(x, y)
                .and_then(|t| t.flowers.as_ref())
                .map(|f| match kind {
                    Resource::Pollen => f.has_pollen(),
                    _ => f.has_nectar(),
                })
                .unwrap_or(false);
            if !has {
                continue;
            }
            let p = Vec2::from((x, y));
            let hop = from.dist(p);
            if !(0.5..=HOP_RADIUS).contains(&hop) {
                continue; // the just-emptied tile, or too far to be a hop
            }
            if home.dist(p) > max_out_dist {
                continue; // couldn't get home before dusk from there
            }
            let weight = (-hop / FORAGE_SPREAD).exp();
            total += weight;
            if rng.random::<f32>() * total < weight {
                chosen = Some(((x, y), kind));
            }
        }
        chosen
    }
}

/// Reveal every tile the segment `a`\u{2192}`b` (tile-space, tile `(x, y)` owning
/// `[x, x+1) \u{d7} [y, y+1)`) passes through, pushing any newly-discovered
/// flowering tiles into `out`. Walking the whole segment each tick \u{2014} rather
/// than sampling only the bee's integer position \u{2014} keeps the fog-of-war trail
/// continuous even when a near-45\u{b0} flight crosses an x- and a y-boundary within
/// one tick (which would otherwise jump diagonally and skip the two corner
/// tiles). A standard grid DDA; on an exact corner crossing both corner-adjacent
/// cells are revealed (supercover) so the path never pinches to a point.
/// Deterministic: tiles are visited in a fixed order along the segment.
fn reveal_segment(world: &mut World, a: Vec2, b: Vec2, out: &mut Vec<(i32, i32)>) {
    let mut x = a.x.floor() as i32;
    let mut y = a.y.floor() as i32;
    let xe = b.x.floor() as i32;
    let ye = b.y.floor() as i32;
    if let Some(fk) = world.reveal(x, y) {
        out.push(fk);
    }
    if x == xe && y == ye {
        return;
    }

    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let step_x = if dx >= 0.0 { 1 } else { -1 };
    let step_y = if dy >= 0.0 { 1 } else { -1 };
    // Parametric distance (0..=1 along a\u{2192}b) to the next grid line in each axis,
    // and the increment of one whole cell.
    let dt_x = if dx != 0.0 { 1.0 / dx.abs() } else { f32::INFINITY };
    let dt_y = if dy != 0.0 { 1.0 / dy.abs() } else { f32::INFINITY };
    let next_vx = if dx > 0.0 { (x + 1) as f32 } else { x as f32 };
    let next_vy = if dy > 0.0 { (y + 1) as f32 } else { y as f32 };
    let mut t_x = if dx != 0.0 { (next_vx - a.x) / dx } else { f32::INFINITY };
    let mut t_y = if dy != 0.0 { (next_vy - a.y) / dy } else { f32::INFINITY };

    // A segment can't cross more cells than the Manhattan span of its endpoints.
    let max_steps = (xe - x).abs() + (ye - y).abs() + 2;
    for _ in 0..max_steps {
        if x == xe && y == ye {
            break;
        }
        if (t_x - t_y).abs() < 1e-6 {
            // Exact corner: reveal both corner-adjacent cells before stepping
            // diagonally so the trail stays a connected band, not a dotted line.
            if let Some(fk) = world.reveal(x + step_x, y) {
                out.push(fk);
            }
            if let Some(fk) = world.reveal(x, y + step_y) {
                out.push(fk);
            }
            x += step_x;
            y += step_y;
            t_x += dt_x;
            t_y += dt_y;
        } else if t_x < t_y {
            x += step_x;
            t_x += dt_x;
        } else {
            y += step_y;
            t_y += dt_y;
        }
        if let Some(fk) = world.reveal(x, y) {
            out.push(fk);
        }
    }
}

fn travel(from: Vec2, to: Vec2, tick: u64, speed: f32, purpose: Purpose) -> BeeState {
    let dist = from.dist(to);
    let ticks = ((dist / speed).ceil() as u64).max(1);
    BeeState::Traveling {
        from,
        to,
        depart: tick,
        arrive: tick + ticks,
        purpose,
    }
}

fn send_home(bee: &mut Bee, center: Vec2, tick: u64, speed: f32) {
    bee.state = travel(bee.pos, center, tick, speed, Purpose::ToHive);
}

fn scout_target(hive: (i32, i32), range: f32, world: &World, rng: &mut impl Rng) -> (i32, i32) {
    let mut best = hive;
    for _ in 0..6 {
        let angle = rng.random_range(0.0..std::f32::consts::TAU);
        let dist = rng.random_range(range * 0.5..range);
        let x = ((hive.0 as f32 + angle.cos() * dist).round() as i32).clamp(0, world.w - 1);
        let y = ((hive.1 as f32 + angle.sin() * dist).round() as i32).clamp(0, world.h - 1);
        let tile = world.get(x, y);
        let unexplored = tile.map(|t| !t.explored).unwrap_or(false);
        let walkable = tile.map(|t| t.terrain != Terrain::Water).unwrap_or(false);
        if walkable && unexplored {
            return (x, y);
        }
        if walkable {
            best = (x, y);
        }
    }
    best
}

/// A frontier-seeking target for dedicated scouts: sample across the reachable
/// disc (biased to its outer half) and keep the *farthest* walkable, unexplored
/// tile, so each trip pushes the explored edge outward instead of circling at a
/// fixed radius. Falls back to the farthest walkable tile, then the hive.
fn frontier_target(hive: (i32, i32), reach: f32, world: &World, rng: &mut impl Rng) -> (i32, i32) {
    let mut best: Option<((i32, i32), i64)> = None; // farthest unexplored
    let mut fallback: Option<((i32, i32), i64)> = None; // farthest walkable
    for _ in 0..24 {
        let angle = rng.random_range(0.0..std::f32::consts::TAU);
        let dist = rng.random_range(reach * 0.4..reach);
        let x = ((hive.0 as f32 + angle.cos() * dist).round() as i32).clamp(0, world.w - 1);
        let y = ((hive.1 as f32 + angle.sin() * dist).round() as i32).clamp(0, world.h - 1);
        let tile = world.get(x, y);
        if !tile.map(|t| t.terrain != Terrain::Water).unwrap_or(false) {
            continue;
        }
        let dx = (x - hive.0) as i64;
        let dy = (y - hive.1) as i64;
        let d2 = dx * dx + dy * dy;
        if tile.map(|t| !t.explored).unwrap_or(false) {
            if best.is_none_or(|(_, bd)| d2 > bd) {
                best = Some(((x, y), d2));
            }
        } else if fallback.is_none_or(|(_, bd)| d2 > bd) {
            fallback = Some(((x, y), d2));
        }
    }
    best.or(fallback).map(|(p, _)| p).unwrap_or(hive)
}

/// The richest flowering tile with usable forage within a small disc of
/// `center` (preferring pollen when the colony wants it, else nectar). Used by a
/// scout to work the distant patch it has just discovered before heading home.
fn best_flower_near(
    center: (i32, i32),
    want_pollen: bool,
    world: &World,
) -> Option<((i32, i32), Resource)> {
    let mut best: Option<((i32, i32), Resource, f32)> = None;
    for dy in -3..=3 {
        for dx in -3..=3 {
            if dx * dx + dy * dy > 9 {
                continue;
            }
            let (x, y) = (center.0 + dx, center.1 + dy);
            let Some(f) = world.get(x, y).and_then(|t| t.flowers.as_ref()) else {
                continue;
            };
            let pick = if want_pollen && f.has_pollen() {
                Some((Resource::Pollen, f.pollen))
            } else if f.has_nectar() {
                Some((Resource::Nectar, f.nectar))
            } else if f.has_pollen() {
                Some((Resource::Pollen, f.pollen))
            } else {
                None
            };
            let Some((kind, amt)) = pick else { continue };
            if best.is_none_or(|(_, _, b)| amt > b) {
                best = Some(((x, y), kind, amt));
            }
        }
    }
    best.map(|(p, k, _)| (p, k))
}

#[cfg(test)]
mod reveal_tests {
    use super::*;
    use crate::sim::world::Tile;

    fn blank_world(n: i32) -> World {
        let mut tiles = Vec::with_capacity((n * n) as usize);
        for _ in 0..(n * n) {
            tiles.push(Tile {
                terrain: Terrain::Grass,
                elevation: 0.5,
                explored: false,
                flowers: None,
            });
        }
        World {
            w: n,
            h: n,
            tiles,
            hive_pos: (0, 0),
            seed: 0,
            on_tasmania: false,
            flora_sites: Vec::new(),
            flora_month: None,
        }
    }

    fn explored(world: &World) -> Vec<(i32, i32)> {
        let mut v = Vec::new();
        for y in 0..world.h {
            for x in 0..world.w {
                if world.get(x, y).map(|t| t.explored).unwrap_or(false) {
                    v.push((x, y));
                }
            }
        }
        v
    }

    #[test]
    fn diagonal_flight_reveals_a_connected_band_without_gaps() {
        let mut world = blank_world(8);
        let mut out = Vec::new();
        // A perfect 45\u{b0} leg: sampling only the integer position each tick would
        // jump (0,0)->(1,1)->(2,2)... and skip every corner tile.
        reveal_segment(&mut world, Vec2::new(0.5, 0.5), Vec2::new(4.5, 4.5), &mut out);
        let seen = explored(&world);
        for d in 0..=4 {
            assert!(seen.contains(&(d, d)), "missing diagonal tile ({d},{d})");
        }
        // Each diagonal step has its corner filled, so the band is edge-connected.
        for d in 0..4 {
            assert!(
                seen.contains(&(d + 1, d)) && seen.contains(&(d, d + 1)),
                "diagonal step from ({d},{d}) left an unfilled corner",
            );
        }
    }

    #[test]
    fn a_sub_tile_hop_reveals_only_its_own_tile() {
        let mut world = blank_world(4);
        let mut out = Vec::new();
        reveal_segment(&mut world, Vec2::new(0.5, 0.5), Vec2::new(0.7, 0.6), &mut out);
        assert_eq!(explored(&world), vec![(0, 0)]);
    }

    #[test]
    fn an_axis_aligned_leg_reveals_each_tile_in_order() {
        let mut world = blank_world(6);
        let mut out = Vec::new();
        reveal_segment(&mut world, Vec2::new(0.5, 2.5), Vec2::new(4.5, 2.5), &mut out);
        assert_eq!(explored(&world), vec![(0, 2), (1, 2), (2, 2), (3, 2), (4, 2)]);
    }
}
