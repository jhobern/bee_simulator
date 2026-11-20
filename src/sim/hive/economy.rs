use super::*;
use crate::geometry::Vec2;
use crate::sim::stats::DeathCause;
use crate::sim::time::{Clock, Season, TICKS_PER_DAY};
use rand::Rng;

/// How many whole units a `while debt >= 1.0 { … debt -= 1.0 }` loop would
/// spend before the debt ran out.
///
/// Pair it with [`pay_debt`], which settles the debt by the same repeated
/// subtraction rather than one `debt - n`: in `f32` those two differ by an ulp
/// for most values, and the remainder is carried into the next step. Batching
/// the *work* must not quietly change the *arithmetic*.
pub(super) fn debt_units(debt: f32) -> u32 {
    let mut left = debt;
    let mut n = 0;
    while left >= 1.0 {
        left -= 1.0;
        n += 1;
    }
    n
}

/// Settle `n` units of a debt one at a time — see [`debt_units`].
pub(super) fn pay_debt(debt: &mut f32, n: u32) {
    for _ in 0..n {
        *debt -= 1.0;
    }
}

impl Hive {
    /// The colony's internal economy: brood, laying, building, ripening and
    /// feeding. Runs every tick (cheap; heavy work is on a coarse schedule) so
    /// the hive stays alive whether or not the player is watching it. `temp` is
    /// the current outside temperature in °C, driving water use for cooling.
    pub fn economy_step(&mut self, clock: &Clock, temp: f32, rng: &mut impl Rng) {
        let tick = clock.tick;
        self.now = tick;
        // Bees die of old age. Each one is logged to the day's counters
        // (measurement only; see `crate::sim::stats`) before she is dropped, so
        // lifespans can be checked against the literature.
        let day = &mut self.day;
        self.bees.retain(|b| {
            if tick < b.dies {
                true
            } else {
                day.record_death(b.born, tick, DeathCause::OldAge);
                false
            }
        });

        if !tick.is_multiple_of(ECON_INTERVAL) {
            return;
        }

        // Colony behaviour follows the settings the player chose for the season.
        let cfg = *self.settings.get(clock.season());

        // Which half of the year it is, by the sun rather than the calendar:
        // the cue that decides whether a bee emerging now is a summer bee or a
        // winter one, and whether the overwintered bees are back at work.
        let season_closing = season_closing(clock);

        // Advance brood; emerge adults. The brood planes are kept in step as
        // cells change, so this touches only occupied brood cells — on a mostly
        // honey-filled stack that is a small fraction of the comb. Indices are
        // gathered first so a cell promoted into a later stage this pass is not
        // seen twice; `for_each_cell` yields them in the same row-major order
        // the full-comb scan used.
        let mut emerged = 0u32;
        let mut brood: Vec<usize> = Vec::new();
        for fi in 0..self.frames.len() {
            brood.clear();
            self.frames[fi]
                .bits
                .for_each_cell(&BROOD_PLANES, |ci| brood.push(ci));
            for &ci in &brood {
                let cell = self.frames[fi].cells[ci];
                let new = match cell {
                    Cell::Egg { age } => {
                        let a = age + ECON_INTERVAL as u32;
                        if a >= EGG_TICKS {
                            Cell::Larva { age: 0 }
                        } else {
                            Cell::Egg { age: a }
                        }
                    }
                    Cell::Larva { age } => {
                        let a = age + ECON_INTERVAL as u32;
                        if a >= LARVA_TICKS {
                            Cell::Capped { age: 0 }
                        } else {
                            Cell::Larva { age: a }
                        }
                    }
                    Cell::Capped { age } => {
                        let a = age + ECON_INTERVAL as u32;
                        if a >= CAPPED_TICKS {
                            emerged += 1;
                            // The bee walks out and leaves her cocoon glued
                            // inside the cell; that lining is what darkens
                            // brood comb over the seasons.
                            self.frames[fi].add_cocoon(ci);
                            Cell::Comb
                        } else {
                            Cell::Capped { age: a }
                        }
                    }
                    _ => continue,
                };
                self.set_cell(fi, ci, new);
            }
        }
        debug_assert!(
            self.counts_exact(),
            "brood advance left the comb tallies out of step"
        );

        // New adult bees. One sim cell of brood is `AGENTS_PER_BROOD_CELL`
        // agents (1.25), because the comb scale and the bee scale are different
        // abstractions; the fraction is carried between steps rather than
        // rounded away. Whether these are summer bees or winter bees is decided
        // by what they are emerging into: a nest with brood to nurse makes
        // short-lived workers, an empty one makes the long-lived diutinus
        // caste.
        self.day.brood_emerged += emerged;
        let winter_bee = season_closing && self.open_brood_per_bee() < BROOD_WORKING_PER_BEE;
        let center: Vec2 = self.pos.into();
        self.emerge_acc += emerged as f32 * AGENTS_PER_BROOD_CELL;
        let hatching = debt_units(self.emerge_acc);
        pay_debt(&mut self.emerge_acc, hatching);
        for _ in 0..hatching {
            if self.bees.len() >= POP_SAFETY_CAP {
                self.emerge_acc = 0.0;
                self.note(
                    MsgLevel::Notice,
                    "The colony has outgrown what the simulation will hold",
                );
                break;
            }
            self.day.bees_emerged += 1;
            let mut lifespan = birth_lifespan(winter_bee, rng);
            if winter_bee {
                lifespan = (lifespan as f32 * self.queen.winter_life_factor()) as u64;
            }
            self.bees.push(Bee {
                pos: center,
                state: BeeState::InHive { until: tick },
                carry: 0.0,
                carry_kind: Resource::Nectar,
                born: tick,
                dies: tick + lifespan,
                news: None,
                winter: winter_bee,
            });
        }

        let dt_days = ECON_INTERVAL as f32 / TICKS_PER_DAY as f32;
        let pop = self.bees.len() as f32;

        // Once there is brood to nurse again on a lengthening day, the
        // overwintered bees stop being spared: feeding larvae spends the
        // vitellogenin that was keeping them alive, and a bee that has gone
        // back to work is using herself up at a summer bee's rate (Fluri 1982;
        // Amdam & Omholt 2002). What is left of her span is cut to
        // [`WINTER_BEE_SPRING_WEAR`] of itself — once, which is what clearing
        // the flag is for. Cutting what *remains*, rather than clamping every
        // bee to the same date, keeps the cohort's spread: the old colony ebbs
        // away over spring instead of dying on one morning.
        if !season_closing && self.open_brood_per_bee() > BROOD_WORKING_PER_BEE {
            for b in &mut self.bees {
                if b.winter {
                    b.winter = false;
                    let left = b.dies.saturating_sub(tick) as f32;
                    b.dies = tick + (left * WINTER_BEE_SPRING_WEAR) as u64;
                }
            }
        }

        // The pollen the colony has stored lately, decaying toward nothing over
        // `POLLEN_FRESH_DAYS`. This is the "is there a flow on?" half of the
        // laying drive; the comb's standing bee bread is the other half.
        self.pollen_fresh *= (-dt_days * REAL_DAYS_PER_GAME_DAY / POLLEN_FRESH_DAYS).exp();

        // A freshly split colony is queenless: no laying until a new queen
        // starts (or the player buys one), when we clear the flag and note it.
        if self.queenless_until.is_some_and(|until| tick >= until) {
            self.queenless_until = None;
            self.note(MsgLevel::Notice, "A new queen has begun laying");
        }

        // Queen lays eggs (only while the colony is queenright).
        //
        // Her rate is `MAX_EGGS_DAY × D × P × N × F`: the seasonal drive from
        // day length and its trend, the pollen coming in and stored, the nurses
        // available to raise what she lays, and the honey in the comb. Nothing
        // the player sets appears in it — `egg_rate` is kept only so old saves
        // load (G12 removes the setting).
        //
        // A warning for anyone tuning this rate. `lay_eggs` can only use cells
        // the queen can actually reach and that are empty, so an established
        // colony in a full box is limited by its comb, not by anything in the
        // formula above. Measured on a two-year run: through one July the
        // parent colony and a nucleus beside it were handed the *same* rate of
        // 179–474 cells a game-day, and the parent realised 65–171 of it while
        // the nucleus, on fresh drawn comb, realised 251–770 — the smaller
        // colony out-brooding the larger one four to one. Anything that
        // measures brood rate on an established colony in a honey-bound box is
        // measuring the box. Test on bare comb, or on a nucleus, or both.
        //
        // How tight that gets: in the calibration suite's keeper-adds-boxes
        // scenario, which never harvests and stops at four boxes, the hive
        // reads `bare = 0` and `comb = 0` — not one empty cell anywhere —
        // from game-day 40 of the first year onwards, on both sides of the
        // S2 nurse-gate work. In that state the brood nest is a *rotation*:
        // the queen gets only the cells emergence and consumption free up, so
        // a colony that goes properly broodless in midwinter has nothing to
        // restart into. That makes winter honey consumption load-bearing on
        // spring build-up, which is why calibration target T4 is not merely
        // an accounting debt — see the S6 brief.
        let (pollen_ok, food_ok) = self.brood_appetite();
        let drive = laying_drive(clock);
        let laying_season = drive > LAY_SEASON_DRIVE;
        self.pollen_short = laying_season && self.pollen_fill() < POLLEN_SHORT_FILL;
        if self.queenless_until.is_none() {
            let nurses = self.nurse_drive(clock);
            let rate =
                MAX_EGGS_DAY * drive * pollen_ok * nurses * food_ok * self.queen.lay_factor();
            self.lay_debt += rate * dt_days;
            let want = debt_units(self.lay_debt);
            if want > 0 {
                let laid = self.lay_eggs(want);
                pay_debt(&mut self.lay_debt, laid);
                if laid < want {
                    self.lay_debt = 0.0;
                }
            }
        } else {
            self.lay_debt = 0.0;
        }

        // While the queen is laying, house bees keep her nest clear: nectar
        // that overflowed onto the brood frames is carried up to the honey
        // frames as room appears there, before it can ripen in place. Out of
        // season they leave it, backfilling the nest for winter as real
        // colonies do.
        if laying_season {
            self.clear_brood_nectar(((1.0 + pop / 20.0) * dt_days * 10.0) as u32);
        }

        // Seal ripe cells under wax, a job the bees get to shortly after
        // ripening them. Deliberately slower than ripening so there is always a
        // visible band of open gold at the working edge of the stores rather
        // than cells flicking straight to white. Sealing runs before this
        // step's ripening, so a freshly ripened cell always shows open first.
        self.cap_acc += (1.0 + pop / 20.0) * dt_days * 10.0;
        self.cap_acc = self.cap_acc.min(CELL_UNITS * 64.0);
        if self.cap_acc >= CELL_UNITS - 0.5 {
            let spent = self.cap_honey(self.cap_acc);
            self.cap_acc -= spent;
        }

        // Ripen nectar into honey. Only full nectar cells cap, so the budget is
        // carried between steps (a full cell takes several units of budget) and
        // clamped so a long nectar-poor spell can't bank unlimited ripening.
        //
        // The rate is set so a colony's house bees can comfortably keep up with
        // what its foragers bring in. If ripening is the narrower of the two,
        // honey yield stops tracking forage entirely — every colony converges on
        // the same crop while sitting on a huge unripened nectar backlog, and
        // competition for forage (crowded yards, poor sites, bad seasons) stops
        // mattering. Intake is the intended constraint; ripening is not.
        self.ripen_acc += (1.0 + pop / 12.0) * dt_days * 10.0;
        self.ripen_acc = self.ripen_acc.min(CELL_UNITS * 64.0);
        if self.ripen_acc >= CELL_UNITS - 0.5 {
            let spent = self.ripen(self.ripen_acc);
            self.ripen_acc -= spent;
        }

        // Cure packed pollen into bee bread. Like ripening, only a finished
        // cell is worth the work, so the budget is carried between steps; the
        // rate is set so the cells behind the working edge of the pollen band
        // are cured well ahead of the nurses needing them, leaving a rim of
        // raw pollen where the foragers are still filling.
        self.bread_acc += (1.0 + pop / 20.0) * dt_days * 10.0;
        self.bread_acc = self.bread_acc.min(POLLEN_CELL_UNITS * 16.0);
        if self.bread_acc >= POLLEN_CELL_UNITS - 0.5 {
            let spent = self.cure_bee_bread(self.bread_acc);
            self.bread_acc -= spent;
        }

        // Draw new comb from house-bee effort (costs food). The indoor pool
        // only works toward the season's target of empty drawn comb: once that
        // many cells are already empty and waiting, they stop so no honey is
        // wasted on comb the colony doesn't need, and instead spend their time
        // receiving forage. Nor do they draw comb out of the colony's last
        // `BUILD_RESERVE_DAYS` of food. Idle building banks no effort for later.
        let total_cells: f32 = self.frames.iter().map(|f| f.capacity()).sum::<usize>() as f32;
        let target_empty = (cfg.target_empty.clamp(0.0, 1.0) * total_cells) as u32;
        let reserve = (pop * FEED_PER_BEE_DAY * BUILD_RESERVE_DAYS) as u32;
        let want_build =
            self.counts.bare > 0 && self.counts.comb < target_empty && self.counts.food() > reserve;
        if want_build {
            let builders = pop * cfg.house_frac();
            self.build_debt += builders * BUILD_PER_BUILDER_DAY * dt_days;
        } else {
            self.build_debt = 0.0;
        }
        // Feeding the builders never changes which cells are bare, so the
        // build targets stay valid across the whole run.
        let mut plan = BuildPlan::default();
        while self.build_debt >= 1.0 {
            if self.counts.bare == 0
                || self.counts.comb >= target_empty
                || self.counts.food() <= reserve
            {
                self.build_debt = 0.0;
                break;
            }
            if !self.build_one_planned(&mut plan) {
                break;
            }
            self.build_debt -= 1.0;
            self.build_food += FOOD_PER_COMB;
            while self.build_food >= 1.0 {
                if !self.take_food() {
                    self.build_food = 0.0;
                    self.build_debt = 0.0;
                    break;
                }
                self.day.honey_wax += 1.0;
                self.build_food -= 1.0;
            }
        }

        // Feed the adult population. Colder weather burns extra food: the
        // cluster has to metabolise honey to generate heat, so the daily ration
        // rises the further the temperature sits below a comfortable level. A
        // taller hive has more empty airspace to keep warm, so each super above
        // the brood box amplifies the cold-weather heating cost — a shallow
        // super counts only half as much as a full-depth one. A better-
        // insulating floor and lid (the hive's thermal envelope) hold that heat
        // in, so the cluster burns proportionally less honey to stay warm.
        let cold = (COMFORT_TEMP - temp).max(0.0);
        let extra_airspace: f32 = (1..self.boxes())
            .map(|bi| self.box_kind(bi).heat() * self.box_material(bi).insulation())
            .sum();
        let airspace = 1.0 + extra_airspace * BOX_HEAT_PENALTY;
        let envelope = (self.floor.insulation() + self.lid.insulation()) * 0.5;
        let heat_factor = 1.0 + (cold / COLD_FEED_SCALE) * airspace * envelope;
        self.feed_debt += pop * FEED_PER_BEE_DAY * heat_factor * dt_days;
        // In winter the cluster eats from the centre of the nest outward, so a
        // hole opens in the middle of the comb for the queen to lay into come
        // spring; the rest of the year food is drawn nectar-first as usual.
        let winter = clock.season() == Season::Winter;
        // The cluster's ration is the heaviest per-unit draw in the sim, so it
        // is taken a cellful at a time: each search picks exactly the cell the
        // one-unit-at-a-time loop would have picked, and empties it before
        // searching again. The per-unit bookkeeping below is still done one
        // unit at a time, because it is float accumulation and batching it
        // would shift the daily figures by an ulp.
        let want = debt_units(self.feed_debt);
        let mut ate = 0;
        while ate < want {
            let got = if winter {
                self.take_food_centre_units(want - ate)
            } else {
                self.take_food_units(want - ate)
            };
            if got == 0 {
                break;
            }
            ate += got;
        }
        // Split each unit between the bees' own ration and the extra the cold
        // made them burn, in the same proportion the feed factor added it.
        // Measurement only.
        let ration = 1.0 / heat_factor;
        for _ in 0..ate {
            self.day.honey_adults += ration;
            self.day.honey_heating += 1.0 - ration;
        }
        pay_debt(&mut self.feed_debt, ate);
        let mut fed_fully = true;
        if ate < want {
            fed_fully = false;
            // Nothing left in the comb. The demand does not go away: it is
            // carried as a debt against the bees themselves, and paid in
            // bees if fresh stores don't arrive.
            self.note(MsgLevel::Alert, "Starving! Stores empty");
            self.starve_debt += self.feed_debt;
            self.feed_debt = 0.0;
        }
        if self.starve_debt > 0.0 {
            if fed_fully {
                // Fresh stores reached the cluster, so the colony is off the
                // hook — a fed colony stops starving at once.
                self.starve_debt = 0.0;
            } else {
                let per_bee = (FEED_PER_BEE_DAY * STARVE_GRACE_DAYS).max(1e-3);
                let toll = (self.starve_debt / per_bee).floor() as usize;
                if toll > 0 {
                    self.starve_debt -= toll as f32 * per_bee;
                    if self.kill_bees(toll) > 0 {
                        self.note(MsgLevel::Alert, "Bees are starving to death");
                    }
                }
            }
        }

        // Nurse feeding: house bees feed the open larvae a daily ration of
        // pollen (protein) and honey (carbohydrate). This is the colony's main
        // ongoing pollen draw, so a thin pollen flow now genuinely bites. Larvae
        // the nurses can't provision with pollen starve and are pulled out.
        let larvae = self.counts.larvae as f32;
        self.nurse_food_debt += larvae * NURSE_HONEY_PER_LARVA_DAY * dt_days;
        let want = debt_units(self.nurse_food_debt);
        let mut fed = 0;
        while fed < want {
            let got = self.take_food_units(want - fed);
            if got == 0 {
                break;
            }
            fed += got;
        }
        for _ in 0..fed {
            self.day.honey_brood += 1.0;
        }
        pay_debt(&mut self.nurse_food_debt, fed);
        self.nurse_pollen_debt += larvae * NURSE_POLLEN_PER_LARVA_DAY * dt_days;
        let mut pollen_short = false;
        while self.nurse_pollen_debt >= 1.0 {
            if self.take_pollen() {
                self.day.pollen_brood += 1.0;
                self.nurse_pollen_debt -= 1.0;
            } else {
                pollen_short = true;
                break;
            }
        }
        if pollen_short {
            // Whatever ration is still owed with the pollen bins empty becomes
            // starved brood, culled a whole larva at a time.
            self.brood_starve_debt += self.nurse_pollen_debt;
            self.nurse_pollen_debt = 0.0;
            let starved = self.brood_starve_debt.floor() as u32;
            if starved > 0 {
                self.brood_starve_debt -= starved as f32;
                let lost = self.kill_larvae(starved);
                self.day.larvae_starved += lost;
                if lost > 0 {
                    self.note(
                        MsgLevel::Alert,
                        "No pollen \u{2014} nurse bees can't feed the brood",
                    );
                }
            }
        } else {
            self.brood_starve_debt = 0.0;
        }

        // Adult pollen upkeep: the standing population eats a little pollen for
        // its own protein, a small per-bee draw that applies whether or not
        // there is brood. It is non-fatal — if the beebread is gone the adults
        // just go without — so its real job is to give stored pollen a sink and
        // stop it accumulating without bound.
        self.adult_pollen_debt += pop * ADULT_POLLEN_PER_BEE_DAY * dt_days;
        while self.adult_pollen_debt >= 1.0 {
            if self.take_pollen() {
                self.day.pollen_adults += 1.0;
                self.adult_pollen_debt -= 1.0;
            } else {
                self.adult_pollen_debt = 0.0;
                break;
            }
        }

        // --- Internal nest temperature -------------------------------------
        // The hive has thermal inertia. Heat leaks through the walls toward the
        // outside temperature at a rate set by the hive's surface area, so a
        // taller stack swaps heat with the environment faster. The cluster of
        // bees at home warms the nest with body heat when it is cool; on hot
        // days the house bees fan to draw cooler outside air through, and
        // evaporate any water the carriers are holding. Brood health tracks this
        // internal temperature rather than the raw outside reading.
        let ambient = temp;
        let home = self
            .bees
            .iter()
            .filter(|b| {
                matches!(
                    b.state,
                    BeeState::InHive { .. } | BeeState::HoldingWater | BeeState::Unloading { .. }
                )
            })
            .count() as f32;
        let cluster = (home / CLUSTER_FULL).clamp(0.0, 1.0);

        // Wall area grows with stack height (shallow supers count half); more
        // surface means faster heat exchange with the outside. A better-
        // insulating box material shrinks its effective wall area, so a
        // well-clad hive swaps heat with the outside more slowly.
        let stack: f32 = (0..self.boxes())
            .map(|bi| self.box_kind(bi).heat() * self.box_material(bi).insulation())
            .sum();
        let surface = HIVE_SURFACE_BASE + stack;

        // Fanning only helps when the outside air is cooler than the nest.
        let fanning = self.hive_temp > BROOD_IDEAL && ambient < self.hive_temp;
        let vent = if fanning {
            1.0 + HIVE_FAN_BOOST * cluster
        } else {
            1.0
        };
        // The floor and lid form the hive's thermal envelope. On cold days a
        // better-insulated envelope slows the nest's heat loss; the warm-side
        // (fanning/overheating) path is left untouched, so an overheating hive
        // still sheds heat freely.
        let envelope = if ambient < self.hive_temp && !fanning {
            (self.floor.insulation() + self.lid.insulation()) * 0.5
        } else {
            1.0
        };
        let mut delta =
            HIVE_CONDUCT * surface * vent * envelope * (ambient - self.hive_temp) * dt_days;

        // Cluster body heat: warm the nest up toward the brood ideal when cool,
        // limited by how many bees are home to generate the heat.
        if self.hive_temp < BROOD_IDEAL {
            let capacity = HIVE_HEAT_FULL * cluster * dt_days;
            let want = BROOD_IDEAL - (self.hive_temp + delta);
            delta += want.clamp(0.0, capacity);
        }

        // Evaporative cooling: if still too hot, release held water a carrier at
        // a time until the projected temperature is back near the ideal or the
        // reserve is spent.
        let mut excess = (self.hive_temp + delta) - BROOD_IDEAL;
        if excess > 0.0 {
            for bee in &mut self.bees {
                if excess <= 0.0 {
                    break;
                }
                if matches!(bee.state, BeeState::HoldingWater) {
                    bee.carry = 0.0;
                    bee.state = BeeState::InHive { until: tick };
                    delta -= HIVE_WATER_COOL;
                    excess -= HIVE_WATER_COOL;
                }
            }
        }

        self.hive_temp = (self.hive_temp + delta).clamp(-5.0, 55.0);
        self.water = self
            .bees
            .iter()
            .filter(|b| matches!(b.state, BeeState::HoldingWater))
            .count() as u32;

        // Brood-core temperature: even when the box air can't be kept warm, a
        // cluster packed over the brood concentrates its body heat on the core.
        // How close it holds the core to the ideal depends on how many home bees
        // there are per brood cell — a strong colony protects its brood down to
        // a cold box, a depleted one cannot. (It still burns extra honey to do
        // this: see the cold-weather feed factor above.)
        let brood_cells = (self.counts.eggs + self.counts.larvae + self.counts.capped) as f32;
        self.brood_temp = if self.hive_temp >= BROOD_IDEAL {
            self.hive_temp
        } else {
            let cover = home / brood_cells.max(1.0);
            let strength = (cover / BROOD_COVER_FULL).clamp(0.0, 1.0);
            (self.hive_temp + (BROOD_IDEAL - self.hive_temp) * strength).min(BROOD_IDEAL)
        };

        // Measurement only: one sample of the weather and the nest's answer to
        // it per economy step, so the day's row can report the range a colony
        // actually sat through rather than a single instant.
        self.day
            .sample_temps(ambient, self.hive_temp, self.brood_temp);

        // Brood health: developing brood is lost when the core strays out of the
        // safe band — cooked when the whole box overheats, or chilled when the
        // cluster can no longer hold the core warm — the loss growing with how
        // far out of range it sits.
        let excursion = if self.hive_temp > BROOD_MAX {
            self.hive_temp - BROOD_MAX
        } else if self.brood_temp < BROOD_MIN {
            BROOD_MIN - self.brood_temp
        } else {
            0.0
        };
        if excursion > 0.0 {
            self.brood_loss_debt += excursion * BROOD_LOSS_PER_DEG_DAY * dt_days;
            let n = self.brood_loss_debt.floor() as u32;
            if n > 0 {
                self.brood_loss_debt -= n as f32;
                let lost = self.kill_brood(n);
                if self.hive_temp > BROOD_MAX {
                    self.day.brood_overheated += lost;
                } else {
                    self.day.brood_chilled += lost;
                }
                if lost > 0 {
                    self.note(
                        MsgLevel::Alert,
                        if self.hive_temp > BROOD_MAX {
                            "Nest overheating \u{2014} brood dying, fetch water"
                        } else {
                            "Nest too cold \u{2014} brood chilled"
                        },
                    );
                }
            }
        } else {
            self.brood_loss_debt = 0.0;
        }

        // --- Swarming ------------------------------------------------------
        // An overcrowded nest with nearly-full comb and good stores throws a
        // swarm: roughly half the colony leaves with the old queen. A cooldown
        // and the season gate keep it occasional.
        if self.can_swarm(tick, clock.season()) {
            let leaving = (self.bees.len() as f32 * SWARM_LEAVE_FRAC) as usize;
            if leaving > 0 {
                let keep = self.bees.len() - leaving;
                let day = &mut self.day;
                for bee in &self.bees[keep..] {
                    day.record_death(bee.born, tick, DeathCause::Swarmed);
                }
                day.swarms += 1;
                day.swarm_bees += leaving as u32;
                self.bees.truncate(keep);
                self.last_swarm = tick;
                self.swarms_issued += 1;
                // The old queen left with the swarm; the bees that stayed
                // carry on under a daughter from her line.
                self.swarm_out = Some((leaving, self.queen));
                self.queen = self.queen.daughter(tick, self.drones.traits);
                self.note(
                    MsgLevel::Alert,
                    format!(
                        "Swarm issued \u{2014} {} bees left with the queen",
                        crate::units::bee_count(leaving as f32)
                    ),
                );
            }
        }
    }
}
