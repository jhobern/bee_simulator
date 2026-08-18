use super::*;
use crate::geometry::Vec2;
use crate::sim::hex;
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
                                // Standing at the frontier, a scout takes in the
                                // ring of hexes around it — the hex disc that
                                // replaces the old square grid's circle of tiles.
                                let here = hex::hex_at(bee.pos);
                                for (x, y) in hex::disc(here.0, here.1, SCOUT_SIGHT) {
                                    if let Some(fk) = world.reveal(x, y) {
                                        discoveries.push(fk);
                                    }
                                }
                                // Having pushed out this far, work the richest
                                // flower it turned up before heading home. A full
                                // load there also dances the distant patch up, so
                                // the colony gets recruited to fresh far forage.
                                // If the frontier was barren, just fly home.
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
            // Dedicated scout: push the fog outward, but no further than the
            // colony's own scout range (the player's slider, closed in by bad
            // weather through `scout_mul`) and no further than it can fly and
            // still gather a *full* load and get home before dark — so a
            // far-ranging scout isn't caught out after dusk. Unlike an ordinary
            // trip it aims for the frontier rather than circling at a fixed
            // radius. Without the range cap, scouts struck out to the entire
            // remaining daylight — over a hundred tiles on a long summer day,
            // far past the slider's maximum — which read as bees streaming off
            // to the horizon with good forage untouched on the doorstep.
            let daylight_reach = ((daylight_left - CARRY_CAPACITY * GATHER_TIME as f32).max(0.0))
                * flight_speed
                / 2.0;
            let scout_reach = daylight_reach.min(scout_range);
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
        // Pick a reachable patch by a weighted random draw rather than always
        // the closest one: near, well-stocked patches are far more likely, but
        // there is enough spread that foragers fan out across many patches
        // instead of all streaming to the single nearest (a "laser-beam blob").
        // Done as a one-pass weighted reservoir sample so it stays
        // allocation-free even with hundreds of known patches.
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
                    let mut weight = patch_weight(d) * load_share(f, kind);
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
            let Some(f) = world.get(x, y).and_then(|t| t.flowers.as_ref()) else {
                continue;
            };
            let has = match kind {
                Resource::Pollen => f.has_pollen(),
                _ => f.has_nectar(),
            };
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
            let weight = patch_weight(hop) * load_share(f, kind);
            total += weight;
            if rng.random::<f32>() * total < weight {
                chosen = Some(((x, y), kind));
            }
        }
        chosen
    }
}

/// How much of a forager's load the patch can actually fill, as a fraction of
/// [`CARRY_CAPACITY`] (capped at one full load, since a bee can carry no more
/// than that however lavish the blossom).
///
/// This is what stops a colony sending bees past good forage: a tile holding a
/// single unit is a fifth as attractive as one holding a whole load, so a
/// worked-out patch quietly fades out of the draw as it empties and the traffic
/// shifts to whatever still has something in it — rather than every flowering
/// tile counting the same and distance alone deciding.
fn load_share(f: &crate::sim::world::FlowerPatch, kind: Resource) -> f32 {
    let avail = match kind {
        Resource::Pollen => f.pollen,
        _ => f.nectar,
    };
    (avail / CARRY_CAPACITY).clamp(0.0, 1.0)
}

/// How much a patch `d` tiles away is favoured, before richness and dancing are
/// taken into account.
///
/// Two terms, and both are needed. The inverse square is the important one: a
/// colony knows *far* more distant tiles than near ones — the count of patches
/// at a given distance grows with that ring's circumference — so under a plain
/// exponential the crowd of far patches quietly out-votes the doorstep, and
/// bees stream past clover in the home paddock to work the horizon. Falling as
/// `1/d²` cancels that growth and leaves a genuine preference for what's close,
/// which is also how flight cost really scales against a fixed load.
///
/// The exponential then supplies the outer cut-off at the colony's practical
/// range ([`FORAGE_SPREAD`]), so distant forage is a last resort rather than a
/// long tail of the draw.
fn patch_weight(d: f32) -> f32 {
    (-d / FORAGE_SPREAD).exp() / (1.0 + d).powi(2)
}

/// Reveal every hex the world-space segment `a`→`b` passes over, pushing any
/// newly-discovered flowering tiles into `out`. Walking the whole segment each
/// tick — rather than sampling only the hex under the bee's current position
/// — keeps the fog-of-war trail continuous when a fast leg crosses several
/// cells within one tick.
///
/// The traversal is [`hex::line`], the very same geometry the graphical map
/// draws its hexagons with, so the fog now uncovers exactly the cells the
/// player watches the bee fly over. Deterministic: tiles are visited in a fixed
/// order along the segment.
fn reveal_segment(world: &mut World, a: Vec2, b: Vec2, out: &mut Vec<(i32, i32)>) {
    let mut path = Vec::new();
    hex::line(a, b, &mut path);
    for (x, y) in path {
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
    for (x, y) in hex::disc(center.0, center.1, SCOUT_SIGHT) {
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
    fn a_flight_reveals_a_connected_band_of_hexes_without_gaps() {
        let mut world = blank_world(10);
        let mut out = Vec::new();
        // A long slanted leg across the hex grid. Sampling only the hex under
        // the bee each tick would leave holes; the trail must be continuous.
        let a = hex::center(0, 0);
        let b = hex::center(6, 5);
        reveal_segment(&mut world, a, b, &mut out);
        let seen = explored(&world);
        assert!(seen.contains(&(0, 0)) && seen.contains(&(6, 5)));
        // Every cell the flight passes over is revealed...
        for i in 0..=400 {
            let p = a.lerp(b, i as f32 / 400.0);
            let t = hex::hex_at(p);
            assert!(seen.contains(&t), "flight passed over {t:?} but left it fogged");
        }
        // ...and nothing else: the fog only lifts where the bee actually flew.
        for t in &seen {
            let c = hex::center(t.0, t.1);
            let ab = Vec2::new(b.x - a.x, b.y - a.y);
            let len2 = ab.x * ab.x + ab.y * ab.y;
            let along = (((c.x - a.x) * ab.x + (c.y - a.y) * ab.y) / len2).clamp(0.0, 1.0);
            assert!(a.lerp(b, along).dist(c) <= 0.6, "{t:?} was revealed off the flight path");
        }
    }

    #[test]
    fn a_sub_hex_hop_reveals_only_its_own_tile() {
        let mut world = blank_world(4);
        let mut out = Vec::new();
        let c = hex::center(1, 1);
        reveal_segment(&mut world, c, Vec2::new(c.x + 0.1, c.y + 0.1), &mut out);
        assert_eq!(explored(&world), vec![(1, 1)]);
    }

    #[test]
    fn a_flight_down_a_column_reveals_each_hex_in_order() {
        let mut world = blank_world(6);
        let mut out = Vec::new();
        reveal_segment(&mut world, hex::center(2, 0), hex::center(2, 4), &mut out);
        assert_eq!(explored(&world), vec![(2, 0), (2, 1), (2, 2), (2, 3), (2, 4)]);
    }
}
