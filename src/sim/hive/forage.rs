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
        self.forage_span(
            clock,
            world,
            forage_factor,
            flight_mul,
            scout_mul,
            rain,
            1,
            rng,
        );
    }

    /// [`forage_step`](Self::forage_step) covering the `dt` ticks up to and
    /// including `clock.tick` in one pass: the fast tier (ROADMAP §3).
    ///
    /// Every bee is still an individual on her own trip, but she is only looked
    /// at once per span. Whatever fell due inside the span — an arrival, a
    /// visit to a blossom, the end of a wait — happens at the tick it was due,
    /// not at the end of the span, and the state that follows is timed from
    /// there, so a trip takes as long as it does at `dt = 1` and the colony
    /// loses no working time to the coarser step. What comes late is only the
    /// *consequence*: a patch is drained, and news of it reaches the colony,
    /// up to `dt - 1` ticks after it would have, and the weather and the dusk
    /// are read once per span. At `dt = 1` this is exactly `forage_step`.
    #[allow(clippy::too_many_arguments)]
    pub fn forage_span(
        &mut self,
        clock: &Clock,
        world: &mut World,
        forage_factor: f32,
        flight_mul: f32,
        scout_mul: f32,
        rain: RainKind,
        dt: u64,
        rng: &mut impl Rng,
    ) {
        let tick = clock.tick;
        let dt = dt.max(1);
        self.foraged_to = tick;
        // When something due at `due` actually happened: inside this span, so
        // never before its first tick nor after `tick`.
        let span_start = (tick + 1).saturating_sub(dt);
        let at = |due: u64| due.clamp(span_start, tick);
        self.now = tick;
        let cfg = *self.settings.get(clock.season());
        let season = clock.season();
        let flight_speed = FLIGHT_SPEED * flight_mul.max(0.1);
        let center: Vec2 = self.pos.into();
        self.seen_around.update(world, self.pos, tick);
        let want_pollen = rng.random::<f32>() < self.effective_pollen_ratio(season);
        // How much daylight is left before dusk; foragers won't set out on a
        // round trip they can't finish before dark.
        let daylight_left = clock.ticks_until_dusk();

        let mut bees = std::mem::take(&mut self.bees);
        // Tiles a bee laid eyes on this tick, with what was on them.
        let mut sightings: Vec<Sighting> = Vec::new();
        let mut deposits: Vec<(Resource, u32, Option<crate::pollen::Source>)> = Vec::new();
        // Scratch for the fog-of-war trail, reused across every bee rather than
        // allocated afresh for each one on each tick.
        let mut trail: Vec<(i32, i32)> = Vec::new();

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
                    let prev_t = tick.saturating_sub(dt).saturating_sub(depart) as f32 / denom;
                    let prev = from.lerp(to, prev_t);
                    bee.pos = from.lerp(to, t);
                    if !self.seen_around.covers(center, prev, bee.pos) {
                        reveal_segment(world, prev, bee.pos, &mut trail);
                    }
                    if tick >= arrive {
                        bee.pos = to;
                        let landed = at(arrive);
                        match purpose {
                            Purpose::ToFlower { tile, kind } => {
                                // The bee is standing on it, so this is the one
                                // moment it learns the truth — including that
                                // the patch it was sent to is already stripped.
                                // Reporting that back is what stops the colony
                                // flogging a finished patch.
                                // Down on the blossom she can see the ground
                                // around her, not just the tile underfoot — so
                                // the fog lifts in a clump rather than a
                                // single-file corridor, and the neighbouring
                                // bloom becomes somewhere she can hop to.
                                for (x, y) in hex::disc(tile.0, tile.1, FORAGER_SIGHT) {
                                    world.reveal(x, y);
                                }
                                let seen = world
                                    .flowers(tile.0, tile.1)
                                    .map(|f| (f.nectar, f.pollen))
                                    .unwrap_or((0.0, 0.0));
                                bee.news = Some(Sighting {
                                    tile,
                                    nectar: seen.0,
                                    pollen: seen.1,
                                });
                                let ok = match kind {
                                    Resource::Pollen => seen.1 >= GATHER_BITE,
                                    _ => seen.0 >= GATHER_BITE,
                                };
                                if ok {
                                    bee.state = BeeState::Gathering {
                                        tile,
                                        kind,
                                        ticks_since: (tick - landed) as u32,
                                    };
                                } else {
                                    send_home(bee, center, landed, flight_speed);
                                }
                            }
                            Purpose::ToWater { tile } => {
                                bee.state = BeeState::Gathering {
                                    tile,
                                    kind: Resource::Water,
                                    ticks_since: (tick - landed) as u32,
                                };
                            }
                            Purpose::ToHive => {
                                // Home at last: whatever she saw out there is
                                // now the colony's to act on.
                                // The patch she has just come off, so a load
                                // of pollen is filed under the flower it was
                                // actually packed from rather than under
                                // whatever happens to be in bloom when it is
                                // looked at.
                                let worked = bee.news.as_ref().map(|n| n.tile);
                                if let Some(news) = bee.news.take() {
                                    sightings.push(news);
                                }
                                if bee.carry_kind == Resource::Water && bee.carry >= GATHER_BITE {
                                    // Loiter at the hive holding water until the
                                    // colony needs it to cool the nest.
                                    bee.state = BeeState::HoldingWater;
                                    water_have += 1;
                                } else {
                                    if bee.carry >= GATHER_BITE {
                                        let from = worked
                                            .and_then(|t| world.flowers(t.0, t.1))
                                            .map(|f| crate::pollen::Source::Flower(f.species));
                                        deposits.push((bee.carry_kind, bee.carry as u32, from));
                                    }
                                    bee.carry = 0.0;
                                    let unload = if unloading_now < house_cap {
                                        UNLOAD_FAST
                                    } else {
                                        UNLOAD_SLOW
                                    };
                                    unloading_now += 1;
                                    bee.state = BeeState::Unloading {
                                        until: landed + unload as u64,
                                    };
                                }
                            }
                            Purpose::Scout => {
                                // Standing at the frontier, a scout takes in the
                                // ring of hexes around it — the hex disc that
                                // replaces the old square grid's circle of tiles.
                                //
                                // It reports every stocked patch it can see, not
                                // just ground nobody has crossed before. Tiles
                                // are only ever *revealed* once, so without this
                                // a colony could never relearn a site it had
                                // worked out and forgotten — scouting would map
                                // the island and then stop teaching the colony
                                // anything.
                                let here = hex::hex_at(bee.pos);
                                let mut best: Option<Sighting> = None;
                                for (x, y) in hex::disc(here.0, here.1, SCOUT_SIGHT) {
                                    world.reveal(x, y);
                                    if let Some(f) = world.flowers(x, y) {
                                        let here = Sighting {
                                            tile: (x, y),
                                            nectar: f.nectar,
                                            pollen: f.pollen,
                                        };
                                        // She dances one site, so it is the best
                                        // of what she found that comes home.
                                        let worth = f.nectar.max(f.pollen);
                                        if best.is_none_or(|b| worth > b.nectar.max(b.pollen)) {
                                            best = Some(here);
                                        }
                                    }
                                }
                                if best.is_some() {
                                    bee.news = best;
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
                                        landed,
                                        flight_speed,
                                        Purpose::ToFlower { tile, kind },
                                    );
                                } else {
                                    send_home(bee, center, landed, flight_speed);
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
                    // At dusk a forager flies home rather than roosting on a
                    // blossom all night. This used to be written only inside
                    // the light-rain arm below, so in clear weather — the usual
                    // case — a bee caught gathering at sunset simply stayed
                    // out, drifting home over the next couple of hours only as
                    // it happened to fill its crop or strip the patch. Water
                    // carriers at the river are unbothered and keep working.
                    if !clock.is_day() && kind != Resource::Water {
                        send_home(bee, center, tick, flight_speed);
                        continue;
                    }
                    // Light rain: a foraging bee simply shelters where it is,
                    // sitting out the drizzle on its blossom rather than heading
                    // home, and resumes once it clears.
                    if rain == RainKind::Light && kind != Resource::Water {
                        continue;
                    }
                    let mut ts = ticks_since + dt as u32;
                    let mut done = false;
                    let mut hopped = false;
                    // The tick the last visit due in this span fell on: the
                    // moment she sets off, if this visit fills her or empties
                    // the blossom.
                    let mut visited = tick;
                    while ts >= GATHER_TIME && !done {
                        ts -= GATHER_TIME;
                        visited = tick - ts as u64;
                        let took = if kind == Resource::Water {
                            true // a river/lake is an effectively infinite source
                        } else if let Some(mut f) = world.forage_mut(tile.0, tile.1) {
                            match kind {
                                Resource::Pollen if f.pollen >= GATHER_BITE => {
                                    f.pollen -= GATHER_BITE;
                                    true
                                }
                                Resource::Nectar if f.nectar >= GATHER_BITE => {
                                    f.nectar -= GATHER_BITE;
                                    true
                                }
                                _ => false,
                            }
                        } else {
                            false
                        };
                        if kind != Resource::Water {
                            let left = world
                                .flowers(tile.0, tile.1)
                                .map(|f| (f.nectar, f.pollen))
                                .unwrap_or((0.0, 0.0));
                            bee.news = Some(Sighting {
                                tile,
                                nectar: left.0,
                                pollen: left.1,
                            });
                        }
                        if took {
                            bee.carry += GATHER_BITE;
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
                                let max_out = ((daylight_left - GATHER_TIME as f32).max(0.0))
                                    * flight_speed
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
                                        visited,
                                        flight_speed,
                                        Purpose::ToFlower {
                                            tile: next,
                                            kind: k,
                                        },
                                    );
                                    hopped = true;
                                }
                            }
                        }
                    }
                    if hopped {
                        // bee.state already redirected to the next patch
                    } else if done {
                        send_home(bee, center, visited, flight_speed);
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
                            at(until),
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
        for (kind, n, from) in deposits {
            requested += n;
            let got = self.store(kind, n, from);
            // Measurement only: what the colony actually got into comb, which
            // is not what the foragers carried home once the comb is full.
            match kind {
                Resource::Pollen => {
                    self.day.pollen_in += got as f32;
                    // Also the laying drive's "is there a flow on?" signal: a
                    // decaying record of pollen actually packed into the comb
                    // (see `Hive::pollen_fresh`).
                    self.pollen_fresh += got as f32;
                }
                _ => self.day.nectar_in += got as f32,
            }
            placed += got;
        }
        if placed < requested && !self.forage_storage_blocked {
            self.note(
                MsgLevel::Notice,
                "Comb full \u{2014} nowhere to store forage",
            );
        }
        if requested > 0 {
            self.forage_storage_blocked = placed < requested;
        }
        for news in sightings {
            match self.known_flowers.iter_mut().find(|m| m.tile == news.tile) {
                Some(m) => {
                    m.nectar = news.nectar;
                    m.pollen = news.pollen;
                    m.seen = tick;
                }
                None => self.known_flowers.push(FlowerMemory {
                    tile: news.tile,
                    nectar: news.nectar,
                    pollen: news.pollen,
                    seen: tick,
                }),
            }
        }
        // Drop only records that can never be forage again — the tile carries
        // no flowers at all. A patch remembered as *empty* is kept on purpose:
        // that memory is exactly what stops the colony sending bees back, and
        // it is only corrected when a scout goes and looks again.
        self.known_flowers
            .retain(|m| world.flowers(m.tile.0, m.tile.1).is_some());
        // Stalest news falls out of mind first once the colony is full up.
        if self.known_flowers.len() > MAX_KNOWN_FLOWERS {
            self.known_flowers
                .sort_unstable_by_key(|m| std::cmp::Reverse(m.seen));
            self.known_flowers.truncate(MAX_KNOWN_FLOWERS);
        }
        // Waggle-dance news goes stale: decay every patch's advertising a little
        // each step and forget patches whose recruitment has faded (or that are
        // no longer known/productive).
        if !self.flower_ads.is_empty() {
            let decay = if dt == 1 {
                WAGGLE_DECAY
            } else {
                WAGGLE_DECAY.powi(dt as i32)
            };
            let known = &self.known_flowers;
            self.flower_ads.retain(|tile, ad| {
                *ad *= decay;
                *ad > 0.05
                    && known
                        .iter()
                        .any(|m| m.tile == *tile && (m.has_nectar() || m.has_pollen()))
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
                && let Some((tile, kind)) = self.choose_flower(pos, want_pollen, max_out_dist, rng)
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
            let daylight_reach =
                ((daylight_left - GATHER_TIME_PER_LOAD).max(0.0)) * flight_speed / 2.0;
            // How far it is worth going depends on how stuck the colony is. With
            // good forage in mind it works the near country and leaves the
            // horizon alone; as its known sites dry up it reaches out toward the
            // player's full allowance. Real colonies do the same — mean foraging
            // distance climbs as the ground around them runs out — and it makes
            // the spread of the fog an honest read on how hard a site is being
            // pushed.
            let need = 1.0 - self.forage_confidence();
            let wanted = scout_range * (SCOUT_NEAR_FRAC + (1.0 - SCOUT_NEAR_FRAC) * need);
            let scout_reach = daylight_reach.min(wanted);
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
                && pos.dist(tile.into()) <= max_out_dist
            {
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

    /// The span a forage step at `tick` has to cover: the ticks since the
    /// foragers were last stepped, at most [`LOD_STEP`]. A hive that has never
    /// been stepped (new, or just loaded) covers the one tick.
    pub fn forage_gap(&self, tick: u64) -> u64 {
        if self.foraged_to == 0 {
            return 1;
        }
        tick.saturating_sub(self.foraged_to).clamp(1, LOD_STEP)
    }

    /// How well the colony believes it is supplied with forage: 0 when it knows
    /// of nowhere worth going, 1 when it has plenty of stocked sites in mind.
    ///
    /// Read off the colony's own picture rather than the live landscape, which
    /// is the honest signal — a colony scouts because it does not *know* where
    /// food is, not because the map says so.
    pub fn forage_confidence(&self) -> f32 {
        let stocked = self
            .known_flowers
            .iter()
            .filter(|m| m.has_nectar() || m.has_pollen())
            .count();
        (stocked as f32 / SITES_FOR_CONFIDENCE).clamp(0.0, 1.0)
    }

    /// Teach the colony about these sites as they stand right now — the record
    /// a bee would bring home having just visited each one.
    ///
    /// In play this knowledge only ever arrives by flying: a forager landing on
    /// a patch, or a scout looking around one. This is for setting up a colony
    /// with a known starting picture.
    pub fn learn_flowers(&mut self, world: &World, tiles: &[(i32, i32)]) {
        let tick = self.now;
        for &tile in tiles {
            let (nectar, pollen) = world
                .flowers(tile.0, tile.1)
                .map(|f| (f.nectar, f.pollen))
                .unwrap_or((0.0, 0.0));
            match self.known_flowers.iter_mut().find(|m| m.tile == tile) {
                Some(m) => {
                    m.nectar = nectar;
                    m.pollen = pollen;
                    m.seen = tick;
                }
                None => self.known_flowers.push(FlowerMemory {
                    tile,
                    nectar,
                    pollen,
                    seen: tick,
                }),
            }
        }
    }

    pub(crate) fn choose_flower(
        &self,
        from: Vec2,
        want_pollen: bool,
        max_dist: f32,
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
        for m in &self.known_flowers {
            let (x, y) = m.tile;
            let kind = if want_pollen && m.has_pollen() {
                Some(Resource::Pollen)
            } else if m.has_nectar() {
                Some(Resource::Nectar)
            } else if m.has_pollen() {
                Some(Resource::Pollen)
            } else {
                None
            };
            if let Some(kind) = kind {
                let d = from.dist(Vec2::from((x, y)));
                if d > max_dist {
                    continue; // too far to get home before dark
                }
                let mut weight = patch_weight(d) * load_share(m, kind);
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
        let here = hex::hex_at(from);
        let mut consider =
            |tile: (i32, i32), avail: f32, chosen: &mut Option<_>, total: &mut f32| {
                if avail < 1.0 {
                    return;
                }
                let p = Vec2::from(tile);
                let hop = from.dist(p);
                if !(0.5..=HOP_RADIUS).contains(&hop) {
                    return; // the just-emptied tile, or too far to be a hop
                }
                if home.dist(p) > max_out_dist {
                    return; // couldn't get home before dusk from there
                }
                let weight = patch_weight(hop) * (avail / CARRY_CAPACITY).clamp(0.0, 1.0);
                *total += weight;
                if rng.random::<f32>() * *total < weight {
                    *chosen = Some((tile, kind));
                }
            };

        // She is standing in the field, so the blossom immediately around her is
        // simply *visible* — she does not need the colony to have told her about
        // it. This is what lets foragers work outward into the body of a flow
        // rather than shuttling up and down the one-tile corridor a scout's
        // flight line happened to cut through it.
        for (x, y) in hex::disc(here.0, here.1, FORAGER_SIGHT) {
            if let Some(f) = world.flowers(x, y) {
                let avail = if kind == Resource::Pollen {
                    f.pollen
                } else {
                    f.nectar
                };
                consider((x, y), avail, &mut chosen, &mut total);
            }
        }
        // Further afield she goes on what the colony knows.
        for m in &self.known_flowers {
            let (dx, dy) = (m.tile.0 - here.0, m.tile.1 - here.1);
            if dx.abs() <= FORAGER_SIGHT && dy.abs() <= FORAGER_SIGHT {
                continue; // already weighed by sight above
            }
            consider(
                m.tile,
                m.of(kind == Resource::Pollen),
                &mut chosen,
                &mut total,
            );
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
fn load_share(m: &FlowerMemory, kind: Resource) -> f32 {
    (m.of(kind == Resource::Pollen) / CARRY_CAPACITY).clamp(0.0, 1.0)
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
fn reveal_segment(world: &mut World, a: Vec2, b: Vec2, path: &mut Vec<(i32, i32)>) {
    path.clear();
    hex::line(a, b, path);
    for &(x, y) in path.iter() {
        world.reveal(x, y);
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
    let mut unexplored = None;
    let mut stocked = None;
    let mut walkable = None;
    for _ in 0..8 {
        // Search the whole reachable disc, not just its outer ring. A bee out
        // looking for food wants forage wherever it is, and good blossom on the
        // doorstep was being flown straight over.
        let Some((x, y)) = sample_around(hive, range * 0.1, range, world, rng) else {
            continue;
        };
        let Some(tile) = world.get(x, y) else {
            continue;
        };
        if tile.terrain == Terrain::Water {
            continue;
        }
        if !world.explored(x, y) {
            unexplored = Some((x, y));
            break;
        }
        if stocked.is_none()
            && world
                .flowers(x, y)
                .is_some_and(|f| f.has_nectar() || f.has_pollen())
        {
            stocked = Some((x, y));
        }
        walkable = Some((x, y));
    }
    // Fresh ground first, then anywhere known to be in blossom, then anywhere
    // at all. Falling straight from "unexplored" to "whatever was sampled last"
    // meant that once the neighbourhood was mapped — which happens within
    // days — a hungry bee's search became a blind stab at open country.
    unexplored.or(stocked).or(walkable).unwrap_or(hive)
}

/// A random point about `hive` between `inner` and `outer` tiles out, sampled
/// uniformly *by area*.
///
/// Drawing the radius uniformly instead piles targets up near the inner edge,
/// because the ground at radius `r` grows with `r`: the outer ring covers far
/// more country than the inner one and has to be picked proportionally more
/// often to be searched evenly.
fn sample_around(
    hive: (i32, i32),
    inner: f32,
    outer: f32,
    world: &World,
    rng: &mut impl Rng,
) -> Option<(i32, i32)> {
    if outer <= 0.0 {
        return None;
    }
    let (lo, hi) = (inner.max(0.0).min(outer), outer);
    let u = rng.random::<f32>();
    let dist = (lo * lo + u * (hi * hi - lo * lo)).sqrt();
    let angle = rng.random_range(0.0..std::f32::consts::TAU);
    let x = ((hive.0 as f32 + angle.cos() * dist).round() as i32).clamp(0, world.w - 1);
    let y = ((hive.1 as f32 + angle.sin() * dist).round() as i32).clamp(0, world.h - 1);
    Some((x, y))
}

/// A frontier-seeking target for dedicated scouts: sample across the reachable
/// disc (biased to its outer half) and keep the *farthest* walkable, unexplored
/// tile, so each trip pushes the explored edge outward instead of circling at a
/// fixed radius. Falls back to the farthest walkable tile, then the hive.
fn frontier_target(hive: (i32, i32), reach: f32, world: &World, rng: &mut impl Rng) -> (i32, i32) {
    let mut best: Option<((i32, i32), i64)> = None; // nearest unexplored
    let mut spread: Option<(i32, i32)> = None; // a walkable sample, any distance
    for _ in 0..24 {
        let Some((x, y)) = sample_around(hive, 1.0, reach, world, rng) else {
            continue;
        };
        let tile = world.get(x, y);
        if !tile.map(|t| t.terrain != Terrain::Water).unwrap_or(false) {
            continue;
        }
        if !world.explored(x, y) {
            let (dx, dy) = ((x - hive.0) as i64, (y - hive.1) as i64);
            let d2 = dx * dx + dy * dy;
            if best.is_none_or(|(_, bd)| d2 < bd) {
                best = Some(((x, y), d2));
            }
        } else if spread.is_none() || rng.random::<f32>() < 0.25 {
            spread = Some((x, y));
        }
    }
    // Take the *nearest* fog, not the farthest. A short trip costs less honey
    // and less of the day, and the ground just past the edge of what the colony
    // knows is the ground it is most likely to actually use — so the fog fills
    // outward in rings from the hive instead of scouts leapfrogging to the rim
    // and leaving a ragged, unusable hole behind them. Reaching further is what
    // `reach` is for, and that already widens as forage runs short.
    //
    // Once the country inside `reach` is mapped there is no frontier left, so
    // fall back to spreading across the disc rather than parking every scout on
    // the same outer ring re-revealing known ground.
    best.map(|(p, _)| p).or(spread).unwrap_or(hive)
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
        let Some(f) = world.flowers(x, y) else {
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

    fn blank_world(n: i32) -> World {
        let mut world = World::flat(n, n, Terrain::Grass, 800.0);
        world.seed = 0;
        world
    }

    fn explored(world: &World) -> Vec<(i32, i32)> {
        let mut v = Vec::new();
        for y in 0..world.h {
            for x in 0..world.w {
                if world.explored(x, y) {
                    v.push((x, y));
                }
            }
        }
        v
    }

    /// A flight the seen disc says it covers really does stay on seen ground:
    /// every hex a reveal would walk is inside the counted rings. Checked by
    /// brute force over many flights, including ones grazing the edge.
    #[test]
    fn a_covered_flight_crosses_only_seen_ground() {
        use crate::sim::hive::SeenAround;
        use rand::SeedableRng;

        let mut world = blank_world(41);
        let hive = (20, 20);
        for (x, y) in hex::disc(hive.0, hive.1, 9) {
            world.reveal(x, y);
        }
        let mut seen = SeenAround::default();
        seen.update(&world, hive, 0);
        assert_eq!(seen.rings, 10, "rings 0 to 9 are all seen");

        let center = hex::center(hive.0, hive.1);
        let mut rng = rand::rngs::StdRng::seed_from_u64(1);
        let mut path = Vec::new();
        let mut covered = 0;
        for _ in 0..20_000 {
            let mut pt = || {
                let a = rng.random::<f32>() * std::f32::consts::TAU;
                let r = rng.random::<f32>() * 10.0;
                Vec2::new(center.x + r * a.cos(), center.y + r * a.sin())
            };
            let (a, b) = (pt(), pt());
            if !seen.covers(center, a, b) {
                continue;
            }
            covered += 1;
            path.clear();
            hex::line(a, b, &mut path);
            for &t in &path {
                assert!(
                    hex::distance(t, hive) < seen.rings,
                    "{a:?}->{b:?} crosses {t:?}, outside the seen disc"
                );
            }
        }
        assert!(covered > 1000, "too few flights covered: {covered}");

        // Fogging a tile over again forgets the disc, which is counted afresh
        // up to the hole: rings 0 to 2 are still all seen.
        world.set_explored(hive.0 + 3, hive.1, false);
        seen.update(&world, hive, 1);
        assert_eq!(seen.rings, 3);

        // So does moving the hive: one hex over, the hole is two rings out.
        seen.update(&world, (hive.0 + 1, hive.1), 2);
        assert_eq!(seen.rings, 2);

        // And loading a save's fog, which may have seen less.
        world.set_fog_bits(&[]);
        seen.update(&world, (hive.0 + 1, hive.1), 3);
        assert_eq!(seen.rings, 0);
    }

    #[test]
    fn a_flight_reveals_a_connected_band_of_hexes_without_gaps() {
        let mut world = blank_world(10);
        // A long slanted leg across the hex grid. Sampling only the hex under
        // the bee each tick would leave holes; the trail must be continuous.
        let a = hex::center(0, 0);
        let b = hex::center(6, 5);
        reveal_segment(&mut world, a, b, &mut Vec::new());
        let seen = explored(&world);
        assert!(seen.contains(&(0, 0)) && seen.contains(&(6, 5)));
        // Every cell the flight passes over is revealed...
        for i in 0..=400 {
            let p = a.lerp(b, i as f32 / 400.0);
            let t = hex::hex_at(p);
            assert!(
                seen.contains(&t),
                "flight passed over {t:?} but left it fogged"
            );
        }
        // ...and nothing else: the fog only lifts where the bee actually flew.
        for t in &seen {
            let c = hex::center(t.0, t.1);
            let ab = Vec2::new(b.x - a.x, b.y - a.y);
            let len2 = ab.x * ab.x + ab.y * ab.y;
            let along = (((c.x - a.x) * ab.x + (c.y - a.y) * ab.y) / len2).clamp(0.0, 1.0);
            assert!(
                a.lerp(b, along).dist(c) <= 0.6,
                "{t:?} was revealed off the flight path"
            );
        }
    }

    #[test]
    fn a_sub_hex_hop_reveals_only_its_own_tile() {
        let mut world = blank_world(4);
        let c = hex::center(1, 1);
        reveal_segment(
            &mut world,
            c,
            Vec2::new(c.x + 0.1, c.y + 0.1),
            &mut Vec::new(),
        );
        assert_eq!(explored(&world), vec![(1, 1)]);
    }

    #[test]
    fn a_flight_down_a_column_reveals_each_hex_in_order() {
        let mut world = blank_world(6);
        reveal_segment(
            &mut world,
            hex::center(2, 0),
            hex::center(2, 4),
            &mut Vec::new(),
        );
        assert_eq!(
            explored(&world),
            vec![(2, 0), (2, 1), (2, 2), (2, 3), (2, 4)]
        );
    }
}
