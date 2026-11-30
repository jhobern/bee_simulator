//! Wild colonies (ROADMAP §12): feral colonies living in tree hollows, the
//! swarms they throw, and the bait hives the player sets out to catch them.
//!
//! A wild colony is a coarse model, stepped once a game day as bee *counts*
//! rather than as agents with comb. It still eats, lays, swarms and dies by
//! the hive's own constants, and its foragers take nectar and pollen out of
//! the same flower patches the player's bees work, so a feral colony in the
//! next gully is competition.
//!
//! What the player knows is kept apart from the truth: each colony and swarm
//! carries the last sighting, and one that dies or flies off stays on the map
//! as it was last seen until somebody looks again.

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use serde::{Deserialize, Serialize};

use super::drones::DronePool;
use super::hex;
use super::hive::{
    ADULT_POLLEN_PER_BEE_DAY, FEED_PER_BEE_DAY, LAY_SEASON_DRIVE, MAX_EGGS_DAY, SWARM_COOLDOWN,
    SWARM_FOOD_FLOOR, SWARM_LEAVE_FRAC, laying_drive, season_closing,
};
use super::queen::Queen;
use super::scale::{AGENTS_PER_BROOD_CELL, real_days_to_game_days};
use super::tasmania::{Region, region_of};
use super::time::{Clock, Season, TICKS_PER_DAY, Weather};
use super::world::{Terrain, World};

mod incidents;
pub use incidents::{INCIDENT_LIMIT, SwarmHistory, SwarmIncident, SwarmOutcome, SwarmSource};

/// How far a wild colony's foragers range, in hexes (≈2.7 km).
pub const FORAGE_RADIUS: i32 = 16;
/// Ticks between a wild colony's foraging passes.
pub const FORAGE_EVERY: u64 = 100;
/// Nectar one forager brings home in a full day of perfect weather, in store
/// units. Measured against the starting player hive: in a good October flow
/// it takes 2–4 units a day per adult, and about a third of its adults are out
/// foraging, so a forager at full tilt is worth about 3.
pub const NECTAR_PER_FORAGER_DAY: f32 = 3.0;
/// The share of a colony's adults out foraging.
pub const FORAGER_SHARE: f32 = 0.35;
/// Pollen gathered alongside each unit of nectar.
pub const POLLEN_PER_NECTAR: f32 = 0.2;
/// A colony smaller than this many agents has failed.
pub const DIES_BELOW: f32 = 20.0;
/// The most wild colonies one climate region can hold. Hollows big enough are
/// scarce, so a swarm looking for a home in a full region dies.
pub const PER_REGION_CAP: usize = 12;
/// Colonies set down in each region at the start of a game.
pub const SEED_PER_REGION: usize = 3;
/// Extra colonies placed within reach of the starting yard, so the first
/// wild colony is something a new player can find.
pub const SEED_NEAR_START: usize = 3;
/// Starting colonies keep at least this far from the starting yard, in hexes,
/// so their foragers never work the same flowers as its bees.
pub const START_CLEAR: i32 = 45;
/// How far out from the starting yard the nearby colonies go, in hexes.
pub const START_REACH: i32 = 90;
/// How far a swarm will fly to a new home, in hexes (≈3.4 km).
pub const SETTLE_RADIUS: i32 = 20;
/// How far a bait hive draws a swarm from, in hexes (≈2.5 km).
pub const BAIT_PULL_RADIUS: i32 = 15;
/// The chance a swarm that has a bait hive in reach moves into it.
pub const BAIT_TAKE_CHANCE: f32 = 0.6;
/// How long a swarm hangs before it moves on: one to three days.
pub const HANG_DAYS: std::ops::RangeInclusive<u64> = 1..=3;
/// A bait hive left full this long is abandoned to the wild: the colony is a
/// wild one from then on, living in the player's box.
pub const BAIT_GOES_WILD_DAYS: u64 = 6;
/// What a [`Wild::fed`] colony's stores are topped up to each day: enough to
/// swarm on.
const FED_STORES: f32 = 4.0 * SWARM_FOOD_FLOOR as f32;
const FED_POLLEN: f32 = 200.0;
/// The test map's wild colonies: where, how many days since they were last
/// seen, and whether they are dead. See [`Wild::test_fixture`].
pub const TEST_COLONIES: [((i32, i32), u64, bool); 5] = [
    ((16, 30), 0, false),
    ((4, 24), 1, false),
    ((30, 33), 3, false),
    ((34, 22), 6, false),
    ((6, 34), 5, true),
];
/// The test map's hanging swarm.
pub const TEST_SWARM: (i32, i32) = (12, 26);
/// The test map's bait hives, and whether each holds a swarm.
pub const TEST_BAITS: [((i32, i32), bool); 2] = [((11, 30), true), ((24, 25), false)];
/// Days from egg to adult (21 real days).
const BROOD_DAYS: usize = 3;
/// Summer and winter bees' mean lives, in real days, as in the hive.
const SUMMER_LIFE_REAL_DAYS: f32 = 35.0;
const WINTER_LIFE_REAL_DAYS: f32 = 195.0;
/// Honey and pollen a nurse spends raising one cell of brood, per day of its
/// open-larva stage (as the hive's nurse costs) times that stage's length.
const BROOD_HONEY_PER_CELL: f32 = 0.36 * 0.8;
const BROOD_POLLEN_PER_CELL: f32 = 0.54 * 0.8;

/// The last time the player saw a colony or swarm, and what they saw.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sighting {
    pub at: u64,
    /// Bees seen, in agents.
    pub bees: f32,
}

impl Sighting {
    /// Whole days since this sighting, at tick `now`.
    pub fn days_ago(&self, now: u64) -> u64 {
        now.saturating_sub(self.at) / TICKS_PER_DAY
    }

    /// "seen today", "seen yesterday", "seen 4 days ago".
    pub fn ago(&self, now: u64) -> String {
        match self.days_ago(now) {
            0 => "seen today".to_string(),
            1 => "seen yesterday".to_string(),
            n => format!("seen {n} days ago"),
        }
    }

    /// The map's short form: "today", "1d ago", "4d ago".
    pub fn ago_short(&self, now: u64) -> String {
        match self.days_ago(now) {
            0 => "today".to_string(),
            n => format!("{n}d ago"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WildColony {
    pub id: u32,
    pub pos: (i32, i32),
    /// Adults, as agent counts: summer bees and long-lived winter bees.
    pub summer: f32,
    pub winter: f32,
    /// Brood by days since laid, youngest first.
    pub brood: [f32; BROOD_DAYS],
    /// Honey and nectar, and pollen, in store units.
    pub stores: f32,
    pub pollen: f32,
    /// How many agents, adults and brood, the hollow has room for.
    pub cavity: f32,
    pub queen: Queen,
    pub last_swarm: u64,
    /// No eggs before this tick: a colony that has swarmed is waiting for its
    /// new queen to mate.
    pub lays_from: u64,
    /// Dead, but still on the player's map as it was last seen.
    pub dead: bool,
    pub seen: Option<Sighting>,
    /// Nectar gathered since the day began.
    #[serde(default)]
    pub income: f32,
    /// The drones its next queen would mate with, refreshed daily.
    #[serde(default)]
    pub drones: DronePool,
}

impl WildColony {
    pub fn bees(&self) -> f32 {
        self.summer + self.winter
    }

    /// Adults and brood together: what fills the hollow.
    pub fn crowd(&self) -> f32 {
        self.bees() + self.brood.iter().sum::<f32>()
    }

    /// A colony that has lived in its hollow for years: full of bees for the
    /// season and with stores to see it through.
    fn established(id: u32, pos: (i32, i32), clock: &Clock, rng: &mut StdRng) -> Self {
        let cavity = rng.random_range(2500.0..5000.0);
        let bees = cavity * rng.random_range(0.4..0.7);
        let winter = season_closing(clock) && laying_drive(clock) < LAY_SEASON_DRIVE;
        WildColony {
            id,
            pos,
            summer: if winter { 0.0 } else { bees },
            winter: if winter { bees } else { 0.0 },
            brood: [0.0; BROOD_DAYS],
            stores: SWARM_FOOD_FLOOR as f32 * rng.random_range(2.0..5.0),
            pollen: 200.0,
            cavity,
            queen: Queen::feral(rng.random(), clock.tick),
            last_swarm: 0,
            lays_from: 0,
            dead: false,
            seen: None,
            income: 0.0,
            drones: DronePool::default(),
        }
    }

    /// The comb a cut-out would tie into frames: one for every 600 agents.
    pub fn comb_frames(&self) -> usize {
        ((self.bees() / 600.0).round() as usize).clamp(2, 6)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Swarm {
    pub id: u32,
    pub pos: (i32, i32),
    pub bees: f32,
    pub queen: Queen,
    /// It moves on (into a bait hive, a hollow, or to its death) at this tick.
    pub leaves: u64,
    /// Thrown by one of the player's own hives.
    pub from_player: bool,
    /// Gone, but still on the map as it was last seen.
    pub gone: bool,
    pub seen: Option<Sighting>,
    /// Owned-colony event identity; exposed only once this swarm is seen.
    #[serde(default)]
    pub source: Option<SwarmSource>,
}

/// A swarm that has moved into a bait hive.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Caught {
    pub bees: f32,
    pub queen: Queen,
    pub at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BaitHive {
    pub id: u32,
    pub pos: (i32, i32),
    pub placed: u64,
    pub caught: Option<Caught>,
    /// Whether it was full when the player last saw it.
    pub seen_full: bool,
}

/// Every wild colony, swarm and bait hive, and the stream of chance they
/// draw from — kept apart from the game's own so the player's colonies roll
/// the same dice whether or not there is anything wild out there.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Wild {
    pub colonies: Vec<WildColony>,
    pub swarms: Vec<Swarm>,
    pub baits: Vec<BaitHive>,
    pub next_id: u32,
    /// Every colony's stores are topped up each day. Set only by
    /// [`Wild::test_fixture`]: the test map's wild country has no flowers, and
    /// a viewer whose colonies starve within the week is not a viewer. The
    /// wild match for [`crate::sim::world::FlowerPatch::forced_bloom`].
    #[serde(default)]
    pub fed: bool,
    #[serde(skip)]
    rng: Option<StdRng>,
    /// Each region's weather, rolled from its climate. Re-rolled on load.
    #[serde(skip)]
    weathers: Vec<Weather>,
    #[serde(default)]
    pub incidents: SwarmHistory,
}

/// A copy for a save: the dice and weather are not part of it.
impl Clone for Wild {
    fn clone(&self) -> Self {
        Wild {
            colonies: self.colonies.clone(),
            swarms: self.swarms.clone(),
            baits: self.baits.clone(),
            next_id: self.next_id,
            fed: self.fed,
            rng: None,
            weathers: Vec::new(),
            incidents: self.incidents.clone(),
        }
    }
}

/// What a day of wild life did that the App should tell the player about.
#[derive(Debug, Default, PartialEq)]
pub struct Events {
    /// A swarm moved into one of the player's bait hives (its id).
    pub baited: Vec<u32>,
}

impl Wild {
    /// A fresh wild population for a new game on `world`, the player's first
    /// yard at `home`.
    pub fn seeded(world: &World, home: (i32, i32), clock: &Clock, seed: u64) -> Self {
        let mut wild = Wild {
            rng: Some(StdRng::seed_from_u64(seed ^ 0x57_11_D0)),
            incidents: SwarmHistory::new_game(clock.tick),
            ..Wild::default()
        };
        let rng = wild.rng.as_mut().unwrap();
        let mut found: Vec<(i32, i32)> = Vec::new();
        let hollow = |p: (i32, i32), found: &[(i32, i32)]| {
            is_hollow(world, p)
                && hex::distance(p, home) >= START_CLEAR
                && found
                    .iter()
                    .all(|&q| hex::distance(p, q) > 2 * FORAGE_RADIUS)
        };
        for _ in 0..4000 {
            if found.len() >= SEED_NEAR_START {
                break;
            }
            let p = (
                home.0 + rng.random_range(-START_REACH..=START_REACH),
                home.1 + rng.random_range(-START_REACH..=START_REACH),
            );
            if hex::distance(p, home) <= START_REACH && hollow(p, &found) {
                found.push(p);
            }
        }
        for region in Region::ALL {
            let mut placed = found
                .iter()
                .filter(|&&p| region_of(p.0, p.1) == region)
                .count();
            for _ in 0..4000 {
                if placed >= SEED_PER_REGION {
                    break;
                }
                let p = (rng.random_range(0..world.w), rng.random_range(0..world.h));
                if region_of(p.0, p.1) == region && hollow(p, &found) {
                    found.push(p);
                    placed += 1;
                }
            }
        }
        for p in found {
            let id = wild.fresh_id();
            let rng = wild.rng.as_mut().unwrap();
            let c = WildColony::established(id, p, clock, rng);
            wild.colonies.push(c);
        }
        wild
    }

    /// The test map's wild country (see `World::test_map`): something of
    /// everything the map draws and the Wild colonies window lists, laid out
    /// round the second yard at [`World::TEST_YARD2`].
    ///
    /// * A colony beside the yard, seen afresh every few minutes, so its label
    ///   reads "today".
    /// * Three beyond the yard's sight, last seen 1, 3 and 6 days ago, so
    ///   their labels age and grey as the game runs.
    /// * A dead colony, still on the map as it was 5 days ago.
    /// * A swarm hanging by the yard that never moves on, so a catch can be
    ///   booked at leisure. Nobody has seen it yet, so the first look raises
    ///   the swarm alert.
    /// * Two bait hives: one by the yard with a swarm in it, one empty.
    ///
    /// The colonies are fed (see [`Wild::fed`]), so they live, crowd and swarm
    /// on a map with nothing in bloom where they are, and they sit beyond
    /// [`FORAGE_RADIUS`] of the showcase so they never rob the home colony's
    /// flowers. The clock has to be at least 6 days in.
    pub fn test_fixture(clock: &Clock, seed: u64) -> Self {
        let mut wild = Wild {
            rng: Some(StdRng::seed_from_u64(seed ^ 0x57_11_D0)),
            fed: true,
            incidents: SwarmHistory::new_game(clock.tick),
            ..Wild::default()
        };
        let now = clock.tick;
        let ago = |days: u64| now.saturating_sub(days * TICKS_PER_DAY);
        for (pos, days, dead) in TEST_COLONIES {
            let id = wild.fresh_id();
            let rng = wild.rng.as_mut().unwrap();
            let mut c = WildColony::established(id, pos, clock, rng);
            c.stores = FED_STORES;
            c.dead = dead;
            c.seen = Some(Sighting {
                at: ago(days),
                bees: c.bees(),
            });
            if dead {
                c.summer = 0.0;
                c.winter = 0.0;
            }
            wild.colonies.push(c);
        }
        let rng = wild.rng.as_mut().unwrap();
        let queen = Queen::feral(rng.random(), ago(20));
        let caught = Queen::feral(rng.random(), ago(20));
        let id = wild.hang(TEST_SWARM, 1800.0, queen, now, false);
        if let Some(s) = wild.swarms.iter_mut().find(|s| s.id == id) {
            s.leaves = u64::MAX;
        }
        for (pos, full) in TEST_BAITS {
            let id = wild.fresh_id();
            wild.baits.push(BaitHive {
                id,
                pos,
                placed: ago(6),
                caught: full.then_some(Caught {
                    bees: 1500.0,
                    queen: caught,
                    at: ago(2),
                }),
                seen_full: false,
            });
        }
        wild
    }

    /// Restart the dice after a load: the stream is not saved.
    pub fn reseed(&mut self, seed: u64) {
        self.rng = Some(StdRng::seed_from_u64(seed ^ 0x57_11_D0));
    }

    pub fn fresh_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn rng(&mut self) -> &mut StdRng {
        self.rng
            .get_or_insert_with(|| StdRng::seed_from_u64(0x57_11_D0))
    }

    pub fn living(&self) -> impl Iterator<Item = &WildColony> {
        self.colonies.iter().filter(|c| !c.dead)
    }

    pub fn hanging(&self) -> impl Iterator<Item = &Swarm> {
        self.swarms.iter().filter(|s| !s.gone)
    }

    /// Hang a swarm on a tree at `pos`.
    pub fn hang(
        &mut self,
        pos: (i32, i32),
        bees: f32,
        queen: Queen,
        now: u64,
        from_player: bool,
    ) -> u32 {
        let id = self.fresh_id();
        let days = self.rng().random_range(HANG_DAYS);
        self.swarms.push(Swarm {
            id,
            pos,
            bees,
            queen,
            leaves: now + days * TICKS_PER_DAY,
            from_player,
            gone: false,
            seen: None,
            source: None,
        });
        id
    }

    /// Run the wild world for one tick.
    pub fn step(&mut self, clock: &Clock, world: &mut World) -> Events {
        let mut events = Events::default();
        let tick = clock.tick;
        if tick.is_multiple_of(FORAGE_EVERY) {
            self.roll_weather(clock);
            self.forage(clock, world);
        }
        if tick.is_multiple_of(TICKS_PER_DAY) {
            self.live_a_day(clock);
        }
        self.move_swarms(tick, world, &mut events);
        self.bait_goes_wild(tick);
        events
    }

    fn roll_weather(&mut self, clock: &Clock) {
        if self.weathers.len() != Region::ALL.len() {
            self.weathers = Region::ALL.iter().map(|_| Weather::new()).collect();
        }
        let mut rng = self
            .rng
            .take()
            .unwrap_or_else(|| StdRng::seed_from_u64(0x57_11_D0));
        for (w, r) in self.weathers.iter_mut().zip(Region::ALL) {
            let climate = r.climate();
            w.update(clock, &climate, climate.elev_m, &mut rng);
        }
        self.rng = Some(rng);
    }

    /// How willing a region's bees are to fly right now, 0..=1: daylight,
    /// warmth and sky, the same three things the player's bees answer to.
    fn flying(&self, clock: &Clock, region: Region) -> f32 {
        let Some(i) = Region::ALL.iter().position(|&r| r == region) else {
            return 0.0;
        };
        let Some(w) = self.weathers.get(i) else {
            return 0.0;
        };
        let daylight = (clock.light() / 0.25).clamp(0.0, 1.0);
        let warmth = ((w.temperature(clock) - 10.0) / 6.0).clamp(0.0, 1.0);
        w.sky.forage_factor() * daylight * warmth
    }

    /// How willing the bees at `pos` are to fly right now, 0..=1.
    pub fn flying_at(&self, clock: &Clock, pos: (i32, i32)) -> f32 {
        self.flying(clock, region_of(pos.0, pos.1))
    }

    /// Each living colony's foragers strip a share of what is in bloom around
    /// it, in proportion to how much each patch holds.
    fn forage(&mut self, clock: &Clock, world: &mut World) {
        let per_pass = FORAGE_EVERY as f32 / TICKS_PER_DAY as f32;
        for i in 0..self.colonies.len() {
            let c = &self.colonies[i];
            if c.dead {
                continue;
            }
            let ff = self.flying(clock, region_of(c.pos.0, c.pos.1));
            if ff <= 0.0 {
                continue;
            }
            let want = c.bees() * FORAGER_SHARE * NECTAR_PER_FORAGER_DAY * ff * per_pass;
            let (got_n, got_p) = drain(world, c.pos, want, want * POLLEN_PER_NECTAR);
            let c = &mut self.colonies[i];
            c.stores += got_n;
            c.income += got_n;
            c.pollen += got_p;
        }
    }

    /// A day in the life of every colony: brood emerges, bees die, the queen
    /// lays, the colony eats, and a crowded one swarms.
    fn live_a_day(&mut self, clock: &Clock) {
        let tick = clock.tick;
        let season = clock.season();
        let drive = laying_drive(clock);
        let winter_caste = season_closing(clock) && drive < LAY_SEASON_DRIVE;
        let summer_die = 1.0 / real_days_to_game_days(SUMMER_LIFE_REAL_DAYS);
        let winter_die = 1.0 / real_days_to_game_days(WINTER_LIFE_REAL_DAYS);
        let mut swarms = Vec::new();
        let fed = self.fed;
        for c in self.colonies.iter_mut().filter(|c| !c.dead) {
            if fed {
                c.stores = c.stores.max(FED_STORES);
                c.pollen = c.pollen.max(FED_POLLEN);
            }
            // Brood: the oldest day's cells emerge as adults.
            let emerging = c.brood[BROOD_DAYS - 1];
            c.brood.rotate_right(1);
            c.brood[0] = 0.0;
            if winter_caste {
                c.winter += emerging;
            } else {
                c.summer += emerging;
            }
            // In spring the winter bees are worked to death like summer ones.
            let winter_rate = if drive >= LAY_SEASON_DRIVE {
                summer_die
            } else {
                winter_die
            };
            c.summer *= 1.0 - summer_die.min(1.0);
            c.winter *= 1.0 - (winter_rate / c.queen.winter_life_factor()).min(1.0);

            // Eating.
            let adults = c.bees();
            c.stores -= adults * FEED_PER_BEE_DAY;
            c.pollen -= adults * ADULT_POLLEN_PER_BEE_DAY;
            if c.stores < 0.0 {
                // Each bee short of a day's food dies.
                let starve = (-c.stores / FEED_PER_BEE_DAY).min(adults);
                let k = 1.0 - starve / adults.max(1.0);
                c.summer *= k;
                c.winter *= k;
                c.stores = 0.0;
            }
            c.pollen = c.pollen.max(0.0);

            // Laying: the season's drive, held back by short food, no
            // pollen, a full hollow or a queen not yet mated.
            if tick >= c.lays_from {
                let food = (c.stores / (adults * FEED_PER_BEE_DAY * 3.0).max(1.0)).min(1.0);
                let pollen = if c.pollen > 1.0 { 1.0 } else { 0.2 };
                let room = (1.0 - c.crowd() / c.cavity).clamp(0.0, 1.0);
                let nurses = (c.bees() / 1500.0).min(1.0);
                let cells = MAX_EGGS_DAY
                    * c.queen.lay_factor()
                    * drive
                    * food
                    * pollen
                    * room.sqrt()
                    * nurses;
                c.stores -= (cells * BROOD_HONEY_PER_CELL).min(c.stores);
                c.pollen -= (cells * BROOD_POLLEN_PER_CELL).min(c.pollen);
                c.brood[0] = cells * AGENTS_PER_BROOD_CELL;
            }

            // Swarming: crowded, stocked, in the season and not too soon.
            let swarm_time = matches!(season, Season::Spring | Season::Summer);
            if swarm_time
                && c.crowd() >= 0.9 * c.cavity
                && c.stores >= 2.0 * SWARM_FOOD_FLOOR as f32
                && tick.saturating_sub(c.last_swarm) >= SWARM_COOLDOWN
            {
                let leaving = c.bees() * SWARM_LEAVE_FRAC;
                let k = 1.0 - SWARM_LEAVE_FRAC;
                c.summer *= k;
                c.winter *= k;
                // The swarm fills its crops before it goes.
                c.stores -= SWARM_FOOD_FLOOR as f32;
                c.last_swarm = tick;
                // The new queen has to emerge and mate: about a week.
                c.lays_from = tick + TICKS_PER_DAY;
                swarms.push((c.pos, leaving, c.queen));
                c.queen = c.queen.daughter(tick + TICKS_PER_DAY, c.drones.traits);
            }

            if c.bees() < DIES_BELOW {
                c.dead = true;
            }
            c.income = 0.0;
        }
        // A dead colony nobody saw is simply gone.
        self.colonies.retain(|c| !c.dead || c.seen.is_some());
        for (pos, bees, queen) in swarms {
            let near = self.near(pos, 1, 3);
            self.hang(near, bees, queen, tick, false);
        }
    }

    /// A random tile `lo..=hi` hexes from `pos`.
    pub(crate) fn near(&mut self, pos: (i32, i32), lo: i32, hi: i32) -> (i32, i32) {
        let r = self.rng().random_range(lo..=hi);
        let ring = hex::ring(pos.0, pos.1, r);
        let i = self.rng().random_range(0..ring.len());
        ring[i]
    }

    /// Swarms whose time is up move on: into a bait hive in reach if they
    /// take to it, else into a free hollow nearby, else they die.
    fn move_swarms(&mut self, tick: u64, world: &World, events: &mut Events) {
        for i in 0..self.swarms.len() {
            let s = &self.swarms[i];
            if s.gone || tick < s.leaves {
                continue;
            }
            let (pos, bees, queen) = (s.pos, s.bees, s.queen);
            self.swarms[i].gone = true;
            let bait = self
                .baits
                .iter()
                .enumerate()
                .filter(|(_, b)| b.caught.is_none())
                .map(|(j, b)| (j, hex::distance(b.pos, pos)))
                .filter(|&(_, d)| d <= BAIT_PULL_RADIUS)
                .min_by_key(|&(_, d)| d)
                .map(|(j, _)| j);
            if let Some(j) = bait
                && self.rng().random::<f32>() < BAIT_TAKE_CHANCE
            {
                self.baits[j].caught = Some(Caught {
                    bees,
                    queen,
                    at: tick,
                });
                events.baited.push(self.baits[j].id);
                continue;
            }
            let region = region_of(pos.0, pos.1);
            let full = self
                .living()
                .filter(|c| region_of(c.pos.0, c.pos.1) == region)
                .count()
                >= PER_REGION_CAP;
            if full {
                continue;
            }
            for _ in 0..12 {
                let home = self.near(pos, 3, SETTLE_RADIUS);
                let taken = self.living().any(|c| c.pos == home)
                    || self.baits.iter().any(|b| b.pos == home);
                if is_hollow(world, home) && !taken {
                    self.settle(home, bees, queen, tick);
                    break;
                }
            }
        }
        self.swarms.retain(|s| !s.gone || s.seen.is_some());
    }

    /// A swarm moves into a hollow at `pos` and starts a colony from nothing.
    fn settle(&mut self, pos: (i32, i32), bees: f32, queen: Queen, tick: u64) {
        let id = self.fresh_id();
        let cavity = self.rng().random_range(2500.0..5000.0);
        self.colonies.push(WildColony {
            id,
            pos,
            summer: bees,
            winter: 0.0,
            brood: [0.0; BROOD_DAYS],
            stores: SWARM_FOOD_FLOOR as f32,
            pollen: 0.0,
            cavity,
            queen,
            last_swarm: tick,
            lays_from: tick,
            dead: false,
            seen: None,
            income: 0.0,
            drones: DronePool::default(),
        });
    }

    /// A bait hive left full too long is abandoned: its colony goes wild.
    fn bait_goes_wild(&mut self, tick: u64) {
        let mut i = 0;
        while i < self.baits.len() {
            match self.baits[i].caught {
                Some(c) if tick >= c.at + BAIT_GOES_WILD_DAYS * TICKS_PER_DAY => {
                    let b = self.baits.remove(i);
                    self.settle(b.pos, c.bees, c.queen, tick);
                }
                _ => i += 1,
            }
        }
    }

    /// The player looks at everything `seeing` says is in view: living
    /// colonies and hanging swarms are written down as they are, and a mark
    /// whose colony or swarm is gone is struck off. Returns the swarms newly
    /// seen.
    pub fn look(&mut self, tick: u64, mut seeing: impl FnMut((i32, i32)) -> bool) -> Vec<u32> {
        self.initialize_incidents(tick);
        let mut new_swarms = Vec::new();
        for c in &mut self.colonies {
            if seeing(c.pos) {
                c.seen = (!c.dead).then_some(Sighting {
                    at: tick,
                    bees: c.bees(),
                });
            }
        }
        self.colonies.retain(|c| !c.dead || c.seen.is_some());
        for s in &mut self.swarms {
            if seeing(s.pos) {
                let fresh = s.seen.is_none();
                if !s.gone && s.seen.is_none() {
                    new_swarms.push(s.id);
                }
                if s.gone {
                    self.incidents.resolve(s.id, SwarmOutcome::Departed, tick);
                } else {
                    self.incidents.observe(
                        s,
                        Sighting {
                            at: tick,
                            bees: s.bees,
                        },
                        Some(tick),
                        fresh,
                    );
                }
                s.seen = (!s.gone).then_some(Sighting {
                    at: tick,
                    bees: s.bees,
                });
            }
        }
        self.swarms.retain(|s| !s.gone || s.seen.is_some());
        for b in &mut self.baits {
            if seeing(b.pos) {
                b.seen_full = b.caught.is_some();
            }
        }
        new_swarms
    }

    /// Import surviving observations once. Earlier discoveries and vanished
    /// incidents from older saves cannot be reconstructed.
    pub fn initialize_incidents(&mut self, tick: u64) {
        self.incidents.import_known(tick, &self.swarms);
    }

    /// Scale every store figure by `ratio`, for a save made on another comb
    /// grid (a store unit is worth fewer grams on a finer one).
    pub fn scale_stores(&mut self, ratio: f32) {
        for c in &mut self.colonies {
            c.stores *= ratio;
            c.pollen *= ratio;
        }
    }
}

/// Fuel for wild-colony trips, dollars per road kilometre (there and back is
/// charged both ways).
pub const FUEL_PER_KM: f32 = 0.3;
/// A bait hive: an old box with a frame of dark comb and a lure.
pub const BAIT_COST: u64 = 60;
/// Ladder, smoker, saw and a patch for the hollow: what a cut-out costs on
/// top of the drive.
pub const CUTOUT_COST: u64 = 120;
/// How likely the queen is to come through a cut-out.
pub const CUTOUT_QUEEN_SURVIVES: f32 = 0.7;
/// The share of a colony's stores a cut-out saves as bulk honey.
pub const CUTOUT_HONEY_SHARE: f32 = 0.5;
/// Days a cut-out colony forages poorly while it gets over the upheaval.
pub const CUTOUT_SETBACK_DAYS: u64 = 2;
/// How far round a spot a day's exploring sees, in hexes (≈1 km).
pub const EXPLORE_RADIUS: i32 = 6;
/// How close to an apiary a colony or swarm is noticed without looking, in
/// hexes.
pub const APIARY_SEES: i32 = 4;
/// How close to a patch the player's foragers are working a colony or swarm
/// is noticed, in hexes.
pub const FORAGERS_SEE: i32 = 2;
/// Ticks between looks round for wild colonies.
pub const LOOK_EVERY: u64 = 100;

/// A wild-colony job: a trip out from a yard to do one thing. Jobs are done
/// one after another, in daylight, by the beekeeper.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobKind {
    /// Shake a hanging swarm (its id) into a box.
    Catch(u32),
    /// Set a bait hive down on this tile.
    PlaceBait((i32, i32)),
    /// Fetch a bait hive (its id), and the swarm in it if there is one.
    CollectBait(u32),
    /// Cut a wild colony (its id) out of its hollow.
    CutOut(u32),
    /// Spend a day looking round this tile.
    Explore((i32, i32)),
}

impl JobKind {
    /// Hours on site, not counting the drive.
    pub fn hours(self) -> f32 {
        match self {
            JobKind::Catch(_) | JobKind::PlaceBait(_) | JobKind::CollectBait(_) => 1.0,
            JobKind::CutOut(_) => 6.0,
            JobKind::Explore(_) => 4.0,
        }
    }

    /// What it costs on top of the fuel.
    pub fn fee(self) -> u64 {
        match self {
            JobKind::PlaceBait(_) => BAIT_COST,
            JobKind::CutOut(_) => CUTOUT_COST,
            _ => 0,
        }
    }

    /// Whether it brings a colony home, and so needs an empty hive and a
    /// free slot in the yard.
    pub fn needs_hive(self) -> bool {
        matches!(
            self,
            JobKind::Catch(_) | JobKind::CollectBait(_) | JobKind::CutOut(_)
        )
    }

    /// The swarm, bait hive or colony it is for, if it is for one.
    pub fn target(self) -> Option<u32> {
        match self {
            JobKind::Catch(id) | JobKind::CollectBait(id) | JobKind::CutOut(id) => Some(id),
            JobKind::PlaceBait(_) | JobKind::Explore(_) => None,
        }
    }

    pub fn verb(self) -> &'static str {
        match self {
            JobKind::Catch(_) => "Catch swarm",
            JobKind::PlaceBait(_) => "Place bait hive",
            JobKind::CollectBait(_) => "Collect bait hive",
            JobKind::CutOut(_) => "Cut out colony",
            JobKind::Explore(_) => "Explore",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: u32,
    pub kind: JobKind,
    /// The yard the trip sets out from and brings a colony back to.
    pub base: usize,
    /// Where the job is.
    pub at: (i32, i32),
    pub starts: u64,
    pub ends: u64,
    /// Money paid when it was booked, refunded if it is cancelled first.
    pub paid: u64,
    /// The box, lid and floor tiers taken out of the yard's stores for the
    /// colony it brings home.
    pub kit: Option<(usize, usize, usize)>,
}

/// Fuel for the round trip from `base` to `at`, in dollars.
pub fn fuel(base: (i32, i32), at: (i32, i32)) -> u64 {
    (super::migration::road_km(base, at) * 2.0 * FUEL_PER_KM).round() as u64
}

/// Ticks of work a job is: the drive there and back, and the time on site.
pub fn work_ticks(kind: JobKind, base: (i32, i32), at: (i32, i32)) -> u64 {
    let drive_h = super::migration::road_km(base, at) * 2.0 / super::migration::DRIVE_KMH;
    let hours = drive_h + kind.hours();
    (hours * TICKS_PER_DAY as f32 / 24.0).ceil() as u64
}

/// When `work` ticks begun no earlier than `from` start and end, working only
/// in daylight: a job that runs into dusk picks up again at sunrise.
pub fn daylight_span(from: u64, work: u64) -> (u64, u64) {
    let mut c = Clock { tick: from };
    if !c.is_day() {
        c.tick = c.next_sunrise();
    }
    let start = c.tick;
    let mut left = work;
    loop {
        let dusk = c.next_dusk();
        let light = dusk - c.tick;
        if left <= light {
            return (start, c.tick + left);
        }
        left -= light;
        c.tick = dusk;
        c.tick = c.next_sunrise();
    }
}

/// Whether `p` is somewhere a swarm can make a home: a hollow tree, a wall
/// cavity in town, a crevice in a rocky hill.
pub fn is_hollow(world: &World, p: (i32, i32)) -> bool {
    world
        .get(p.0, p.1)
        .is_some_and(|t| matches!(t.terrain, Terrain::Forest | Terrain::Town | Terrain::Hill))
}

/// Whether a bait hive can stand at `p`: any dry ground.
pub fn bait_ground(world: &World, p: (i32, i32)) -> bool {
    world
        .get(p.0, p.1)
        .is_some_and(|t| t.terrain != Terrain::Water)
}

/// Take up to `nectar` and `pollen` from the patches within
/// [`FORAGE_RADIUS`] of `pos`, from each in proportion to what it holds.
/// Returns what was actually taken.
pub fn drain(world: &mut World, pos: (i32, i32), nectar: f32, pollen: f32) -> (f32, f32) {
    let tiles = world.flora_near(pos, FORAGE_RADIUS);
    let (mut have_n, mut have_p) = (0.0, 0.0);
    for &(x, y) in &tiles {
        if let Some(f) = world.flowers(x, y) {
            have_n += f.nectar;
            have_p += f.pollen;
        }
    }
    // Never strip the country bare in one pass: the patches are shared.
    let take_n = nectar.min(have_n * 0.5);
    let take_p = pollen.min(have_p * 0.5);
    if take_n <= 0.0 && take_p <= 0.0 {
        return (0.0, 0.0);
    }
    let (kn, kp) = (
        if have_n > 0.0 { take_n / have_n } else { 0.0 },
        if have_p > 0.0 { take_p / have_p } else { 0.0 },
    );
    let (mut got_n, mut got_p) = (0.0, 0.0);
    for (x, y) in tiles {
        let has = world
            .flowers(x, y)
            .is_some_and(|f| f.nectar > 0.0 || f.pollen > 0.0);
        if !has {
            continue;
        }
        if let Some(mut f) = world.forage_mut(x, y) {
            let n = f.nectar * kn;
            let p = f.pollen * kp;
            f.nectar -= n;
            f.pollen -= p;
            got_n += n;
            got_p += p;
        }
    }
    (got_n, got_p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colony(bees: f32) -> WildColony {
        WildColony {
            id: 1,
            pos: (0, 0),
            summer: bees,
            winter: 0.0,
            brood: [0.0; BROOD_DAYS],
            stores: 10_000.0,
            pollen: 1000.0,
            cavity: 4000.0,
            queen: Queen::default(),
            last_swarm: 0,
            lays_from: 0,
            dead: false,
            seen: None,
            income: 0.0,
            drones: DronePool::default(),
        }
    }

    fn test_world() -> World {
        World::generate(48, 48, 1, &mut StdRng::seed_from_u64(1))
    }

    fn spring_noon() -> Clock {
        // Mid-October, noon.
        Clock {
            tick: 5 * TICKS_PER_DAY + TICKS_PER_DAY / 2 + 1,
        }
    }

    #[test]
    fn a_crowded_colony_swarms_in_spring_and_its_swarm_hangs_nearby() {
        let mut wild = Wild::default();
        let mut c = colony(2600.0);
        c.brood = [700.0; BROOD_DAYS];
        let queen = c.queen;
        wild.colonies.push(c);
        let mut clock = spring_noon();
        clock.tick = clock.tick - clock.tick % TICKS_PER_DAY;
        assert_eq!(clock.season(), Season::Spring);
        wild.live_a_day(&clock);
        assert_eq!(wild.swarms.len(), 1, "a full hollow in spring swarms");
        let s = &wild.swarms[0];
        assert_eq!(s.queen, queen, "the old queen leaves with the swarm");
        assert_eq!(
            wild.colonies[0].queen,
            queen.daughter(clock.tick + TICKS_PER_DAY, wild.colonies[0].drones.traits),
            "a daughter, mated with the local drones"
        );
        let d = hex::distance(s.pos, (0, 0));
        assert!((1..=3).contains(&d), "the swarm hangs close by, at {d}");
        assert!(s.bees > 1000.0);
        assert!(wild.colonies[0].bees() < 1500.0);
    }

    #[test]
    fn a_colony_with_room_does_not_swarm() {
        let mut wild = Wild::default();
        wild.colonies.push(colony(1500.0));
        let mut clock = spring_noon();
        clock.tick -= clock.tick % TICKS_PER_DAY;
        wild.live_a_day(&clock);
        assert!(wild.swarms.is_empty());
    }

    #[test]
    fn a_colony_with_nothing_to_eat_starves() {
        let mut wild = Wild::default();
        let mut c = colony(1000.0);
        c.stores = 0.0;
        wild.colonies.push(c);
        let mut clock = spring_noon();
        clock.tick -= clock.tick % TICKS_PER_DAY;
        wild.live_a_day(&clock);
        assert!(
            wild.colonies.is_empty(),
            "an unseen colony that starved is gone"
        );
    }

    #[test]
    fn a_fed_colony_with_nothing_put_by_does_not_starve() {
        let mut wild = Wild {
            fed: true,
            ..Wild::default()
        };
        let mut c = colony(1000.0);
        c.stores = 0.0;
        wild.colonies.push(c);
        let mut clock = spring_noon();
        clock.tick -= clock.tick % TICKS_PER_DAY;
        wild.live_a_day(&clock);
        assert!(wild.living().next().is_some_and(|c| c.stores > 0.0));
    }

    #[test]
    fn a_dead_colony_that_was_seen_stays_marked_until_looked_at_again() {
        let mut wild = Wild::default();
        let mut c = colony(1000.0);
        c.stores = 0.0;
        wild.colonies.push(c);
        wild.look(5, |_| true);
        let mut clock = spring_noon();
        clock.tick -= clock.tick % TICKS_PER_DAY;
        wild.live_a_day(&clock);
        assert_eq!(wild.colonies.len(), 1);
        assert!(wild.colonies[0].dead);
        assert_eq!(wild.colonies[0].seen.map(|s| s.at), Some(5));
        wild.look(9, |p| p != (0, 0));
        assert_eq!(wild.colonies.len(), 1, "not looked at, still marked");
        wild.look(9, |_| true);
        assert!(wild.colonies.is_empty(), "looked at, struck off");
    }

    #[test]
    fn a_colony_through_the_seasons_neither_explodes_nor_vanishes() {
        // A year with plenty of food in the hollow: the colony should grow to
        // its cavity in spring and shrink, not die, over winter.
        let mut wild = Wild::default();
        wild.colonies.push(colony(2000.0));
        let mut low = f32::MAX;
        let mut high = 0.0f32;
        for day in 1..=crate::sim::DAYS_PER_YEAR {
            let c = &mut wild.colonies[0];
            c.stores = c.stores.max(5000.0);
            c.pollen = c.pollen.max(500.0);
            let clock = Clock {
                tick: day * TICKS_PER_DAY,
            };
            wild.live_a_day(&clock);
            wild.swarms.clear();
            low = low.min(wild.colonies[0].bees());
            high = high.max(wild.colonies[0].crowd());
        }
        assert!(high <= 4000.0 * 1.05, "the hollow caps it: {high}");
        assert!(
            high > 0.85 * 4000.0,
            "it fills its hollow in the flow: {high}"
        );
        assert!(low > 300.0, "it lives through winter: {low}");
    }

    #[test]
    fn a_swarm_moves_into_a_bait_hive_in_reach_or_goes_elsewhere() {
        let mut hits = 0;
        for seed in 0..40 {
            let mut wild = Wild::default();
            wild.reseed(seed);
            wild.baits.push(BaitHive {
                id: 7,
                pos: (5, 0),
                placed: 0,
                caught: None,
                seen_full: false,
            });
            wild.hang((0, 0), 1000.0, Queen::default(), 0, false);
            let leaves = wild.swarms[0].leaves;
            let world = test_world();
            let mut ev = Events::default();
            wild.move_swarms(leaves, &world, &mut ev);
            assert!(wild.swarms.is_empty());
            if wild.baits[0].caught.is_some() {
                assert_eq!(ev.baited, vec![7]);
                hits += 1;
            }
        }
        assert!((15..=33).contains(&hits), "about 60% take: {hits}/40");
    }

    #[test]
    fn a_swarm_far_from_any_bait_ignores_it() {
        let mut wild = Wild::default();
        wild.baits.push(BaitHive {
            id: 7,
            pos: (BAIT_PULL_RADIUS + 1, 0),
            placed: 0,
            caught: None,
            seen_full: false,
        });
        for _ in 0..20 {
            wild.hang((0, 0), 1000.0, Queen::default(), 0, false);
        }
        let world = test_world();
        wild.move_swarms(10 * TICKS_PER_DAY, &world, &mut Events::default());
        assert!(wild.baits[0].caught.is_none());
    }

    #[test]
    fn work_that_runs_past_dusk_carries_on_at_sunrise() {
        let noon = Clock {
            tick: 5 * TICKS_PER_DAY + TICKS_PER_DAY / 2,
        };
        let dusk = noon.next_dusk();
        let (start, end) = daylight_span(noon.tick, 100);
        assert_eq!((start, end), (noon.tick, noon.tick + 100));
        let (start, end) = daylight_span(dusk - 10, 50);
        assert_eq!(start, dusk - 10);
        let dawn = Clock { tick: dusk }.next_sunrise();
        assert_eq!(end, dawn + 40, "ten ticks before dark, forty after dawn");
        let (start, _) = daylight_span(dusk + 5, 1);
        assert_eq!(start, dawn, "nobody sets out in the dark");
    }

    #[test]
    fn a_full_bait_hive_left_too_long_goes_wild() {
        let mut wild = Wild::default();
        wild.baits.push(BaitHive {
            id: 7,
            pos: (3, 3),
            placed: 0,
            caught: Some(Caught {
                bees: 900.0,
                queen: Queen::default(),
                at: 100,
            }),
            seen_full: false,
        });
        let due = 100 + BAIT_GOES_WILD_DAYS * TICKS_PER_DAY;
        wild.bait_goes_wild(due - 1);
        assert_eq!(wild.baits.len(), 1);
        wild.bait_goes_wild(due);
        assert!(wild.baits.is_empty());
        assert_eq!(wild.colonies.len(), 1);
        assert_eq!(wild.colonies[0].pos, (3, 3));
    }
}
